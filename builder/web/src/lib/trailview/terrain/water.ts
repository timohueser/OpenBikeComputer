import type { Gpu } from '../gpu/device';
import { CLIP_DISTANCES } from '../gpu/include';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { DEPTH, sceneFormat, type Targets } from '../resolve/targets';
import { COARSEST, key, type Node } from './lod';
import type { Stamps } from './stamps';
import { WATER_VERTEX, type WaterMesh } from './water-mesh';

/**
 * The water meshes on the GPU, a fixed pool. A new mesh goes after the others; when one does not fit
 * and the pool holds meshes that the frame does not draw, the pool starts again with the meshes of the
 * frame, finest first.
 */
const VERTEX_BYTES = 4 * 2 ** 20, INDEX_BYTES = 2 * 2 ** 20;
/** The depth bias of water on the drawn surface, per unit of its depth slope. */
const DRAPE_BIAS = 2;
/** The most depth bias of a ribbon, about 0.1 m at 22 m (depth is NEAR / distance): more on a steep triangle shows it through a deck on the ground; less, and the terrain bites it. */
const RIBBON_DRAPE_LIMIT = 2e-5;

/**
 * The kinds of water in the order that they draw. Lakes, the sea and river areas are opaque: they draw
 * before the terrain, so the terrain under them fails the depth test, and the water under a lake stays
 * hidden. Water on the drawn surface takes a depth bias with its slope, so that the terrain's triangles
 * between its vertices stay under it; the ribbons blend after the terrain. The sea takes the colour of
 * the regions about the eye.
 */
const KINDS = ['lakes', 'seas', 'areas', 'ribbons'] as const;
type Kind = (typeof KINDS)[number];
/** The kinds that draw before the terrain. */
export const OPAQUE: readonly Kind[] = ['lakes', 'seas', 'areas'];

/** A mesh, the level of the node that it belongs to, and the drawn nodes that draw it. */
interface Draw { mesh: WaterMesh; level: number; nodes: number[] }

interface Resources {
    device: GPUDevice;
    /** Per kind of water, in the order that they draw. */
    pipelines: Record<Kind, GPURenderPipeline>;
    group: GPUBindGroup;
    /** PROTOTYPE (#4054): group 0 with the last frame's picture, per parity of the targets. */
    layout: GPUBindGroupLayout;
    entries: GPUBindGroupEntry[];
    mirror: GPUBuffer;
    sampler: GPUSampler;
    vertices: GPUBuffer;
    indices: GPUBuffer;
    instances: GPUBuffer;
}

/**
 * The water of the drawn nodes, with water.wgsl: each draws the mesh of the node whose page it draws,
 * or of that node's nearest ancestor whose mesh is known.
 */
export class Water {
    private resources?: Resources;
    private draws: Draw[] = [];
    /** Per mesh in the pool: its first index and its first vertex. */
    private placed = new Map<WaterMesh, { first: number; base: number }>();
    private vertexEnd = 0;
    private indexEnd = 0;
    /** The meshes of the last frame that did not fit in the pool. */
    dropped = 0;
    private drawn = '';
    private mirrorGroups?: { version: number; targets: Targets; groups: GPUBindGroup[] };

    constructor(private readonly stamps: Stamps) {}

    /** `cells`: the cells whose ground plan meshes draw (plan/cells.wgsl), where a ribbon draws nothing. */
    async attach(gpu: Gpu, frame: GPUBuffer, nodes: GPUBuffer, cells: GPUBuffer): Promise<void> {
        this.resources = undefined;
        const { device } = gpu, { pipelines, layout } = await gpu.once(waterPipelines);
        // A node index and a level per instance, at most one instance per node.
        const instances = gpu.buffer('water', nodes.size / 2, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST);
        this.placed.clear();
        this.vertexEnd = this.indexEnd = 0;
        const mirror = gpu.buffer('water', 96, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST), sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear', addressModeU: 'mirror-repeat', addressModeV: 'mirror-repeat' });
        const entries: GPUBindGroupEntry[] = [{ binding: 0, resource: { buffer: frame } }, { binding: 2, resource: { buffer: nodes } }, { binding: 3, resource: { buffer: cells } }, { binding: 4, resource: { buffer: instances } }, { binding: 5, resource: { buffer: mirror } }, { binding: 8, resource: sampler }];
        // Until the engine names the last picture, a texel that no mirror reads: the uniform says that no picture is valid.
        const none = (format: GPUTextureFormat) => device.createTexture({ size: [1, 1], format, usage: GPUTextureUsage.TEXTURE_BINDING }).createView();
        this.mirrorGroups = undefined;
        this.resources = {
            device, pipelines, instances, layout, entries, mirror, sampler,
            group: device.createBindGroup({ layout, entries: [...entries, { binding: 6, resource: none('rgba8unorm') }, { binding: 7, resource: none('r16float') }] }),
            vertices: gpu.buffer('water', VERTEX_BYTES, GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST),
            indices: gpu.buffer('water', INDEX_BYTES, GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST),
        };
    }

    /**
     * The draws of a frame: per mesh, the drawn nodes that draw it. `drawing` has the node of the page
     * that each drawn node draws. True when they differ from the last frame's.
     */
    update(drawing: Node[]): boolean {
        const draws = new Map<string, Draw>();
        drawing.forEach((node, i) => {
            for (let { level, x, y } = node; level >= COARSEST; level--, x >>= 1, y >>= 1) {
                // A resident page outlives its features in the stamp cache: the node asks for them again.
                const known = level === node.level ? this.stamps.get(node) : this.stamps.known({ level, x, y });
                if (!known) continue;
                if (!known.water) return;
                const name = key({ level, x, y }), draw = draws.get(name) ?? { mesh: known.water, level, nodes: [] };
                draws.set(name, draw);
                draw.nodes.push(i);
                return;
            }
        });
        this.draws = [...draws.values()].sort((a, b) => b.level - a.level);
        const drawn = [...draws].map(([name, { nodes }]) => `${name}:${nodes}`).join(' ');
        if (drawn === this.drawn) return false;
        this.drawn = drawn;
        return true;
    }

    /**
     * PROTOTYPE (#4054): the last frame's picture for the mirror image: `data` is the Mirror of water.wgsl. The draw
     * reads the history that the frame does not write.
     */
    mirror(targets: Targets, data: Float32Array<ArrayBuffer>): void {
        const r = this.resources;
        if (!r || !targets.history.length) return;
        r.device.queue.writeBuffer(r.mirror, 0, data);
        if (this.mirrorGroups?.version !== targets.version || this.mirrorGroups.targets !== targets) {
            this.mirrorGroups = { version: targets.version, targets, groups: [0, 1].map(p => r.device.createBindGroup({ layout: r.layout, entries: [
                ...r.entries, { binding: 6, resource: targets.history[1 - p].createView() }, { binding: 7, resource: targets.historyDepth[1 - p].createView() },
            ] })) };
        }
    }

    /** Uploads the meshes that the pool lacks, and the instances of each draw. */
    write(): void {
        const r = this.resources;
        if (!r) return;
        const placeAll = () => {
            for (const { mesh } of this.draws) if (!this.placed.has(mesh)) this.place(r, mesh);
        };
        const missing = () => this.draws.filter(({ mesh }) => !this.placed.has(mesh)).length;
        placeAll();
        // Without a mesh to free, the pool keeps its meshes: starting again would upload them every frame.
        const used = new Set(this.draws.map(({ mesh }) => mesh));
        if (missing() && [...this.placed.keys()].some(mesh => !used.has(mesh))) {
            this.placed.clear();
            this.vertexEnd = this.indexEnd = 0;
            placeAll();
        }
        this.dropped = missing();
        const instances = this.draws.flatMap(({ mesh, level, nodes }) => (this.placed.has(mesh) ? nodes.flatMap(node => [node, level]) : []));
        if (instances.length) r.device.queue.writeBuffer(r.instances, 0, new Uint32Array(instances));
    }

    private place(r: Resources, mesh: WaterMesh): boolean {
        if (this.vertexEnd + mesh.vertices.byteLength > VERTEX_BYTES || this.indexEnd + mesh.indices.byteLength > INDEX_BYTES) return false;
        r.device.queue.writeBuffer(r.vertices, this.vertexEnd, mesh.vertices);
        r.device.queue.writeBuffer(r.indices, this.indexEnd, mesh.indices);
        this.placed.set(mesh, { first: this.indexEnd / 4, base: this.vertexEnd / (WATER_VERTEX * 4) });
        this.vertexEnd += mesh.vertices.byteLength;
        this.indexEnd += mesh.indices.byteLength;
        return true;
    }

    draw(pass: GPURenderPassEncoder, surfaceGroup: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup, kinds: readonly Kind[]): void {
        const r = this.resources;
        if (!r || !this.draws.length) return;
        pass.setBindGroup(0, this.mirrorGroups ? this.mirrorGroups.groups[this.mirrorGroups.targets.parity] : r.group);
        pass.setBindGroup(1, surfaceGroup);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, features);
        pass.setVertexBuffer(0, r.vertices);
        pass.setIndexBuffer(r.indices, 'uint32');
        for (const kind of kinds) {
            pass.setPipeline(r.pipelines[kind]);
            let instance = 0;
            for (const { mesh, nodes } of this.draws) {
                const at = this.placed.get(mesh);
                if (!at) continue;
                const surfaces = mesh.ribbons + mesh.lakes + mesh.seas;
                const [first, count] = ({
                    ribbons: [0, mesh.ribbons], lakes: [mesh.ribbons, mesh.lakes], seas: [mesh.ribbons + mesh.lakes, mesh.seas], areas: [surfaces, mesh.indices.length - surfaces],
                } as const)[kind];
                if (count) pass.drawIndexed(count, nodes.length, at.first + first, at.base, instance);
                instance += nodes.length;
            }
        }
    }
}

/** The draws of the kinds, and their group 0. */
async function waterPipelines(gpu: Gpu): Promise<{ pipelines: Record<Kind, GPURenderPipeline>; layout: GPUBindGroupLayout }> {
    const { device } = gpu, V = GPUShaderStage.VERTEX, { surface, ground, features } = gpu.once(layouts);
    const layout = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: V | GPUShaderStage.FRAGMENT, buffer: { type: 'uniform' } },
        { binding: 2, visibility: V, buffer: { type: 'read-only-storage' } },
        { binding: 3, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'read-only-storage' } },
        { binding: 4, visibility: V, buffer: { type: 'read-only-storage' } },
        { binding: 5, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'uniform' } },
        { binding: 6, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 7, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'float' } },
        { binding: 8, visibility: GPUShaderStage.FRAGMENT, sampler: {} },
    ] });
    const module = device.createShaderModule({ label: 'water', code: wgsl('terrain/water.wgsl', device.features.has('clip-distances') ? CLIP_DISTANCES : {}).replace('const WATER_FIXED: i32 = -1;', `const WATER_FIXED: i32 = ${Number(new URLSearchParams(globalThis.location?.search ?? '').get('waterfixed') ?? -1)};`) });
    const blend: GPUBlendComponent = { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha' };
    const pipeline = (kind: Kind) => device.createRenderPipelineAsync({
        label: kind, layout: device.createPipelineLayout({ bindGroupLayouts: [layout, surface, ground, features] }),
        vertex: {
            module, entryPoint: 'water_vertex', constants: { SEA_DRAW: kind === 'seas' ? 1 : 0 }, buffers: [{
                arrayStride: WATER_VERTEX * 4, attributes: [
                    { shaderLocation: 0, offset: 0, format: 'sint32x2' }, { shaderLocation: 1, offset: 8, format: 'float32' },
                    { shaderLocation: 2, offset: 12, format: 'float32x2' }, { shaderLocation: 3, offset: 20, format: 'float32' },
                ],
            }],
        },
        fragment: { module, entryPoint: kind === 'ribbons' ? 'ribbon_fragment' : 'water_fragment', constants: { SEA_DRAW: kind === 'seas' ? 1 : 0, BED_DRAW: kind === 'lakes' || kind === 'seas' ? 1 : 0 }, targets: [{ format: sceneFormat(gpu), ...(kind === 'ribbons' ? { blend: { color: blend, alpha: blend } } : {}) }] },
        primitive: { topology: 'triangle-list' },
        depthStencil: { format: DEPTH, depthWriteEnabled: kind !== 'ribbons', depthCompare: kind === 'ribbons' ? 'greater-equal' : 'greater', depthBiasSlopeScale: kind === 'lakes' || kind === 'seas' ? 0 : DRAPE_BIAS, depthBiasClamp: kind === 'ribbons' ? RIBBON_DRAPE_LIMIT : 0 },
    });
    return { pipelines: Object.fromEntries(await Promise.all(KINDS.map(async kind => [kind, await pipeline(kind)]))) as Record<Kind, GPURenderPipeline>, layout };
}
