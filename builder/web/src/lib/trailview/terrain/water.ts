import { NEAR } from '../frame/camera';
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
/** `Mirror` in water.wgsl. */
const MIRROR_BYTES = 96;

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

/** The last frame that drew, for the mirror image of the land: its view projection without its jitter, and the eye minus its eye in metres. */
export interface LastPicture { viewProj: ArrayLike<number>; moved: [number, number, number] }

/** A mesh, the level of the node that it belongs to, and the drawn nodes that draw it. */
interface Draw { mesh: WaterMesh; level: number; nodes: number[] }

interface Resources {
    device: GPUDevice;
    /** Per kind of water, in the order that they draw. */
    pipelines: Record<Kind, GPURenderPipeline>;
    layout: GPUBindGroupLayout;
    /** The entries of group 0 but the last frame's picture and its depth. */
    entries: GPUBindGroupEntry[];
    mirror: GPUBuffer;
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
    /** Group 0 per parity of the targets, with the picture and the depth that a frame of that parity reads. */
    private groups?: { targets: Targets; version: number; byParity: GPUBindGroup[] };

    constructor(private readonly stamps: Stamps) {}

    /** `cells`: the cells whose ground plan meshes draw (plan/cells.wgsl), where a ribbon draws nothing. */
    async attach(gpu: Gpu, frame: GPUBuffer, nodes: GPUBuffer, cells: GPUBuffer): Promise<void> {
        this.resources = undefined;
        const { device } = gpu, { pipelines, layout } = await gpu.once(waterPipelines);
        // A node index and a level per instance, at most one instance per node.
        const instances = gpu.buffer('water', nodes.size / 2, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST);
        this.placed.clear();
        this.vertexEnd = this.indexEnd = 0;
        this.groups = undefined;
        const mirror = gpu.buffer('water', MIRROR_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
        const sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear', addressModeU: 'mirror-repeat', addressModeV: 'mirror-repeat' });
        this.resources = {
            device, pipelines, instances, layout, mirror,
            entries: [{ binding: 0, resource: { buffer: frame } }, { binding: 2, resource: { buffer: nodes } }, { binding: 3, resource: { buffer: cells } }, { binding: 4, resource: { buffer: instances } }, { binding: 5, resource: { buffer: mirror } }, { binding: 8, resource: sampler }],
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

    /** Before the draws of a frame: the last frame that drew, whose picture is in the targets; none when that picture does not show this view. */
    mirror(targets: Targets, last?: LastPicture): void {
        const r = this.resources;
        if (!r) return;
        const data = new Float32Array(MIRROR_BYTES / 4);
        if (last) {
            data.set(last.viewProj, 0);
            data.set([...last.moved, 1, NEAR], 16);
        }
        r.device.queue.writeBuffer(r.mirror, 0, data);
        if (this.groups?.targets === targets && this.groups.version === targets.version) return;
        this.groups = { targets, version: targets.version, byParity: [0, 1].map(p => r.device.createBindGroup({ layout: r.layout, entries: [
            ...r.entries, { binding: 6, resource: targets.history[1 - p].createView() }, { binding: 7, resource: targets.historyDepth[1 - p].createView() },
        ] })) };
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
        if (!r || !this.groups || !this.draws.length) return;
        pass.setBindGroup(0, this.groups.byParity[this.groups.targets.parity]);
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
        { binding: 7, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'unfilterable-float' } },
        { binding: 8, visibility: GPUShaderStage.FRAGMENT, sampler: {} },
    ] });
    const module = device.createShaderModule({ label: 'water', code: wgsl('terrain/water.wgsl', device.features.has('clip-distances') ? CLIP_DISTANCES : {}) });
    const blend: GPUBlendComponent = { srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha' };
    // Only a lake reads the bed under it: the sea has no shore look.
    const constants = (kind: Kind) => ({ SEA_DRAW: kind === 'seas' ? 1 : 0, BED_DRAW: kind === 'lakes' ? 1 : 0 });
    const pipeline = (kind: Kind) => device.createRenderPipelineAsync({
        label: kind, layout: device.createPipelineLayout({ bindGroupLayouts: [layout, surface, ground, features] }),
        vertex: {
            module, entryPoint: 'water_vertex', constants: constants(kind), buffers: [{
                arrayStride: WATER_VERTEX * 4, attributes: [
                    { shaderLocation: 0, offset: 0, format: 'sint32x2' }, { shaderLocation: 1, offset: 8, format: 'float32' },
                    { shaderLocation: 2, offset: 12, format: 'float32x2' }, { shaderLocation: 3, offset: 20, format: 'float32' },
                ],
            }],
        },
        fragment: { module, entryPoint: kind === 'ribbons' ? 'ribbon_fragment' : 'water_fragment', constants: constants(kind), targets: [{ format: sceneFormat(gpu), ...(kind === 'ribbons' ? { blend: { color: blend, alpha: blend } } : {}) }] },
        primitive: { topology: 'triangle-list' },
        depthStencil: { format: DEPTH, depthWriteEnabled: kind !== 'ribbons', depthCompare: kind === 'ribbons' ? 'greater-equal' : 'greater', depthBiasSlopeScale: kind === 'lakes' || kind === 'seas' ? 0 : DRAPE_BIAS, depthBiasClamp: kind === 'ribbons' ? RIBBON_DRAPE_LIMIT : 0 },
    });
    return { pipelines: Object.fromEntries(await Promise.all(KINDS.map(async kind => [kind, await pipeline(kind)]))) as Record<Kind, GPURenderPipeline>, layout };
}
