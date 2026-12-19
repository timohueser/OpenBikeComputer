import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { CASTER_DEPTH, CASTER_PRIMITIVE, NEAR_CASTERS_M } from '../light/shadow';
import { DEPTH, sceneFormat } from '../resolve/targets';
import { metresPerUnit } from '../terrain/bins';
import { key, OWNER, ownerOf, size, type Node } from '../terrain/lod';
import type { Stamps } from '../terrain/stamps';
import { ANCHOR_WORDS, ANCHORED_VERTEX } from './anchored';
import { STRUCTURE_VERTEX, type StructureMesh } from './mesh';
import { FLOOR, type NodeMeshes } from './node';
import { Pool, type Mesh } from './pool';
import { POINT_WORDS } from '../instances/points';

/**
 * The structure meshes and the anchored meshes on the GPU, fixed pools; the anchors of the anchored
 * meshes that a frame draws, and their heights.
 */
const VERTEX_BYTES = 16 * 2 ** 20, INDEX_BYTES = 8 * 2 ** 20, ANCHORED_BYTES = 6 * 2 ** 20, ANCHORED_INDEX_BYTES = 3 * 2 ** 20, ANCHORS = 2 ** 16;
/**
 * A floor reaches this far past the ends of its segments: off a deck or out of a tunnel the ground holds
 * the road's height, and the probe of the ground under the eye, a few frames late, catches up meanwhile.
 */
const REACH_M = 3;
/** An OWNER node is near while a node of this level or finer draws in it: within about 2 km. */
const NEAR_LEVEL = 17;
/** Anchor ends per workgroup of `anchor_heights`. */
const ANCHOR_GROUP = 64;

interface Resources {
    device: GPUDevice;
    pipeline: GPURenderPipeline;
    anchoredPipeline: GPURenderPipeline;
    /** A bridge's faces with the ground plan: gone where its meshes draw the storeys (structures.wgsl), and as casters. */
    bridges: GPURenderPipeline;
    bridgeCaster: GPURenderPipeline;
    /** The pipelines of the structure and the anchored meshes as casters of the shadow map, with the group of the sun's frame. */
    casters: [GPURenderPipeline, GPURenderPipeline];
    sunGroup: GPUBindGroup;
    heightsPipeline: GPUComputePipeline;
    group: GPUBindGroup;
    computeGroup: GPUBindGroup;
    emptyGroup: GPUBindGroup;
    structures: Pool;
    anchored: Pool;
    anchors: GPUBuffer;
    count: GPUBuffer;
}

/**
 * The structures, with structures.wgsl: the meshes of each OWNER node that a drawn node of that level
 * or finer lies in, once; the near meshes too where a drawn node of NEAR_LEVEL lies in it. They draw
 * before the terrain, so the terrain behind them shades nothing.
 */
export class Structures {
    private resources?: Resources;
    private draws: StructureMesh[] = [];
    /** The anchored meshes of the frame, with the first anchor of their node. */
    private hung: { mesh: Mesh; anchor: number }[] = [];
    private anchorWords = new Uint32Array(0);
    /** The models on the surface of the kinds of the drawn nodes, a list per node. */
    points: Uint32Array[] = [];
    /** The meshes of the drawn owners, and whether each is near: the last frame's, to compare. */
    private drawn: { meshes: NodeMeshes; near: boolean }[] = [];
    /** The far structure mesh of each owner node of the frame that has its meshes, by key. */
    private owned = new Map<string, Mesh | null>();
    /** The anchored meshes of the frame whose anchors did not fit. */
    private unanchored = 0;
    /** Whether the anchors of the frame are not on the GPU yet. */
    private fresh = false;

    constructor(private readonly stamps: Stamps) {}

    /** The meshes of the last frame that did not fit in the pools, or whose anchors did not fit. */
    get dropped(): number {
        return (this.resources?.structures.dropped ?? 0) + (this.resources?.anchored.dropped ?? 0) + this.unanchored;
    }

    /**
     * `frames` are the frame uniforms of the eye's view and of the sun's (light/shadow.ts); `portals` the terrain's boxes of the tunnels'
     * portals; `cells` the cells whose ground-plan meshes draw (plan/cells.wgsl).
     */
    async attach(gpu: Gpu, [frame, sunFrame]: GPUBuffer[], portals: GPUBuffer, cells: GPUBuffer): Promise<void> {
        this.resources = undefined;
        const { device } = gpu, { layout, empty, computeLayout, pipelines: [pipeline, anchoredPipeline, heightsPipeline, structureCaster, anchoredCaster, bridges, bridgeCaster] } = await gpu.once(structurePipelines);
        const anchors = gpu.buffer('kinds', ANCHORS * ANCHOR_WORDS * 4, GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST);
        const heights = gpu.buffer('kinds', ANCHORS * 8, GPUBufferUsage.STORAGE);
        const count = gpu.buffer('kinds', 16, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
        const pool = (label: string, vertexBytes: number, indexBytes: number, stride: number) =>
            new Pool(device, gpu.buffer(label, vertexBytes, GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST), gpu.buffer(label, indexBytes, GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST), 4 * stride);
        this.drawn = [];
        this.fresh = true;
        const frameGroup = (frame: GPUBuffer) => device.createBindGroup({ layout, entries: [[0, frame], [1, anchors], [4, heights], [5, portals], [6, cells]].map(([binding, buffer]) => ({ binding: binding as number, resource: { buffer: buffer as GPUBuffer } })) });
        this.resources = {
            device, pipeline, anchoredPipeline, bridges, bridgeCaster, casters: [structureCaster, anchoredCaster], heightsPipeline, anchors, count,
            group: frameGroup(frame), sunGroup: frameGroup(sunFrame),
            emptyGroup: device.createBindGroup({ layout: empty, entries: [] }),
            computeGroup: device.createBindGroup({ layout: computeLayout, entries: [frame, anchors, heights, count].map((buffer, binding) => ({ binding, resource: { buffer } })) }),
            structures: pool('structures', VERTEX_BYTES, INDEX_BYTES, STRUCTURE_VERTEX),
            anchored: pool('kinds', ANCHORED_BYTES, ANCHORED_INDEX_BYTES, ANCHORED_VERTEX),
        };
    }

    /**
     * The meshes of a frame from its drawn nodes, which ask for them, and from the nodes whose structures
     * cast into the near shadow map about the eye (world units, and metres per unit). True when they
     * differ from the last frame's.
     */
    update(drawn: Node[], eye: { x: number; y: number; unit: number }): boolean {
        const owners = new Map<string, { node: Node; near: boolean }>();
        for (const terrain of drawn) {
            if (terrain.level < OWNER) continue;
            const node = ownerOf(terrain), name = key(node);
            owners.set(name, { node, near: owners.get(name)?.near || terrain.level >= NEAR_LEVEL });
        }
        const side = size(OWNER), reach = NEAR_CASTERS_M / eye.unit;
        for (let y = Math.floor((eye.y - reach) / side); y <= Math.floor((eye.y + reach) / side); y++) {
            for (let x = Math.floor((eye.x - reach) / side); x <= Math.floor((eye.x + reach) / side); x++) owners.set(key({ level: OWNER, x, y }), { node: { level: OWNER, x, y }, near: true });
        }
        // Nearest first: the pools and the anchors give room in this order, so where they are full the farthest meshes drop,
        // whatever node the terrain draws first.
        const away = ({ x, y }: Node) => Math.hypot(Math.max(x * side - eye.x, 0, eye.x - (x + 1) * side), Math.max(y * side - eye.y, 0, eye.y - (y + 1) * side));
        const now: { meshes: NodeMeshes; near: boolean }[] = [];
        this.owned = new Map();
        for (const { node, near } of [...owners.values()].sort((a, b) => away(a.node) - away(b.node))) {
            const meshes = this.stamps.get(node)?.meshes;
            if (!meshes) continue;
            now.push({ meshes, near });
            this.owned.set(key(node), meshes.far.structures);
        }
        if (now.length === this.drawn.length && now.every((o, i) => o.meshes === this.drawn[i].meshes && o.near === this.drawn[i].near)) return false;
        this.drawn = now;
        this.fresh = true;
        const words: Uint32Array[] = [];
        let anchor = 0;
        this.draws = [];
        this.hung = [];
        this.points = [];
        this.unanchored = 0;
        for (const { meshes, near } of now) {
            const parts = near ? [meshes.far, meshes.near] : [meshes.far];
            // The models on the surface reach no farther than the near meshes. None stands in a part.
            const off = (meshes.pointsOff ?? 0) * POINT_WORDS;
            if (near && meshes.points && meshes.points.length > off) this.points.push(off ? meshes.points.subarray(0, meshes.points.length - off) : meshes.points);
            for (const { structures } of parts) if (structures) this.draws.push(structures);
            const count = (meshes.anchors?.byteLength ?? 0) / (ANCHOR_WORDS * 4), hung = parts.map(({ anchored }) => anchored).filter(mesh => mesh !== null);
            if (!meshes.anchors) continue;
            if (anchor + count > ANCHORS) {
                this.unanchored += hung.length;
                continue;
            }
            for (const mesh of hung) this.hung.push({ mesh, anchor });
            words.push(new Uint32Array(meshes.anchors));
            anchor += count;
        }
        this.anchorWords = new Uint32Array(anchor * ANCHOR_WORDS);
        let at = 0;
        for (const list of words) {
            this.anchorWords.set(list, at);
            at += list.length;
        }
        return true;
    }

    /**
     * The highest floor of a deck or a tunnel at world point x, y between heights `low` and `high`, where
     * its node's floors are known. With no upper bound, a new walk ignores approach extensions.
     */
    floor(x: number, y: number, low: number, high?: number, ground?: number): number | undefined {
        const side = 2 ** (30 - OWNER), floors = this.stamps.known({ level: OWNER, x: Math.floor(x / side), y: Math.floor(y / side) })?.floors;
        if (!floors) return undefined;
        // A chord under the eye takes priority over an extension of a neighbouring chord.
        // At a crossing, compare heights only within the requested level.
        const unit = metresPerUnit(y);
        let best: number | undefined, nearest = high === undefined ? 0 : REACH_M;
        for (let i = 0; i < floors.length; i += FLOOR) {
            const [ax, ay, bx, by, za, zb, half] = floors.subarray(i, i + FLOOR), dx = bx - ax, dy = by - ay, l2 = dx * dx + dy * dy;
            if (!l2) continue;
            const length = Math.sqrt(l2), t = ((x - ax) * dx + (y - ay) * dy) / l2;
            const past = Math.max(-t, t - 1, 0) * length * unit;
            if (past > nearest) continue;
            const across = Math.abs((x - ax) * dy - (y - ay) * dx) * unit / length;
            if (half <= 0 || across > half) continue;
            // The approach can turn and reverse grade right at the sill. Blend the end height into
            // the probe over the reach, tapering to zero reach at the sides of the opening.
            let z = za + (zb - za) * Math.max(0, Math.min(1, t));
            if (z < low || (high !== undefined && z > high)) continue;
            if (past > 0 && high !== undefined && ground !== undefined && ground >= low && ground <= high && high > low) {
                // A steep approach can enter the height window partway along the reach.
                // Fade the extension out over a vertical step as well as over its length.
                const step = (high - low) / 2;
                const u = Math.min(1, Math.max(past / (REACH_M * (1 - across / half)), Math.abs(ground - z) / step));
                z += (ground - z) * u * u * (3 - 2 * u);
            }
            if (past === nearest && best !== undefined && z <= best) continue;
            best = z;
            nearest = past;
        }
        return best;
    }

    /**
     * Whether the owner node at world point x, y has its far structure mesh in the pool after this frame's `write`: the mesh
     * with its tunnels' bores and portals.
     */
    holds(x: number, y: number): boolean {
        const side = size(OWNER), mesh = this.owned.get(key({ level: OWNER, x: Math.floor(x / side), y: Math.floor(y / side) }));
        return !!mesh && !!this.resources?.structures.at(mesh);
    }

    /** Uploads the meshes that the pools lack, and the anchors of the frame. */
    write(): void {
        const r = this.resources;
        if (!r) return;
        r.structures.write(this.draws);
        r.anchored.write(this.hung.map(({ mesh }) => mesh));
        if (!this.fresh) return;
        this.fresh = false;
        if (this.anchorWords.length) r.device.queue.writeBuffer(r.anchors, 0, this.anchorWords);
        r.device.queue.writeBuffer(r.count, 0, new Uint32Array([this.anchorWords.length / ANCHOR_WORDS, 0, 0, 0]));
    }

    /** Encodes the heights of the frame's anchors on the drawn surface into a compute pass before the draw. */
    encode(pass: GPUComputePassEncoder, surfaceGroup: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources, count = this.anchorWords.length / ANCHOR_WORDS;
        if (!r || !count) return;
        pass.setPipeline(r.heightsPipeline);
        pass.setBindGroup(0, r.computeGroup);
        pass.setBindGroup(1, surfaceGroup);
        pass.setBindGroup(2, r.emptyGroup);
        pass.setBindGroup(3, features);
        pass.dispatchWorkgroups(Math.ceil(2 * count / ANCHOR_GROUP));
    }

    draw(pass: GPURenderPassEncoder, surfaceGroup: GPUBindGroup, ground: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        if (r) this.drawWith(pass, [r.group, surfaceGroup, ground, features], r.pipeline, r.anchoredPipeline, r.bridges);
    }

    /** Draws the meshes into the shadow map (light/shadow.ts) as casters. */
    cast(pass: GPURenderPassEncoder, surfaceGroup: GPUBindGroup, features: GPUBindGroup): void {
        const r = this.resources;
        if (r) this.drawWith(pass, [r.sunGroup, surfaceGroup, r.emptyGroup, features], ...r.casters, r.bridgeCaster);
    }

    private drawWith(pass: GPURenderPassEncoder, groups: GPUBindGroup[], structures: GPURenderPipeline, anchored: GPURenderPipeline, bridges: GPURenderPipeline): void {
        const r = this.resources!;
        if (!this.draws.length && !this.hung.length) return;
        groups.forEach((group, k) => pass.setBindGroup(k, group));
        pass.setVertexBuffer(0, r.structures.vertices);
        pass.setIndexBuffer(r.structures.indices, 'uint32');
        pass.setPipeline(structures);
        for (const mesh of this.draws) {
            const at = r.structures.at(mesh), count = ownCount(mesh);
            if (at && count) pass.drawIndexed(count, 1, at.first, at.base);
        }
        pass.setPipeline(bridges);
        for (const mesh of this.draws) {
            const at = r.structures.at(mesh);
            if (at && mesh.decks) pass.drawIndexed(mesh.decks, 1, at.first + ownCount(mesh), at.base);
        }
        pass.setPipeline(anchored);
        pass.setVertexBuffer(0, r.anchored.vertices);
        pass.setIndexBuffer(r.anchored.indices, 'uint32');
        // The first instance names the first anchor of the mesh's node.
        for (const { mesh, anchor } of this.hung) {
            const at = r.anchored.at(mesh);
            if (at) pass.drawIndexed(mesh.indices.length, 1, at.first, at.base, anchor);
        }
    }
}

/** The first indices of a mesh, which the structures' own pipeline draws: all but a bridge's (`decks`, which draw with a pipeline of their own). */
function ownCount(mesh: StructureMesh): number {
    return mesh.indices.length - (mesh.decks ?? 0);
}

/** The draws of the structures and the anchored meshes, the heights of the anchors, the casters, and their layouts. */
async function structurePipelines(gpu: Gpu) {
    const { device } = gpu, VF = GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, C = GPUShaderStage.COMPUTE, { surface, ground, features } = gpu.once(layouts);
    // The heights are written in the compute's group and read in the draw's.
    const layout = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: VF, buffer: { type: 'uniform' } }, { binding: 1, visibility: GPUShaderStage.VERTEX, buffer: { type: 'read-only-storage' } },
        { binding: 4, visibility: GPUShaderStage.VERTEX, buffer: { type: 'read-only-storage' } }, { binding: 5, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'read-only-storage' } },
        { binding: 6, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'read-only-storage' } },
    ] });
    const empty = device.createBindGroupLayout({ entries: [] }), computeLayout = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: C, buffer: { type: 'uniform' } }, { binding: 1, visibility: C, buffer: { type: 'read-only-storage' } },
        { binding: 2, visibility: C, buffer: { type: 'storage' } }, { binding: 3, visibility: C, buffer: { type: 'uniform' } },
    ] });
    // The cells whose ground-plan meshes draw, at a binding of the structures' group.
    const module = device.createShaderModule({ label: 'structures', code: wgsl('structures/structures.wgsl', { 'plan/cells-buffer.wgsl': 'structures/plan-cells.wgsl' }) });
    const pipelineLayout = device.createPipelineLayout({ bindGroupLayouts: [layout, surface, ground, features] });
    const render = (entryPoint: string, buffers: GPUVertexBufferLayout[], cullMode: GPUCullMode, bridges = false) => device.createRenderPipelineAsync({
        label: `${entryPoint}${bridges ? ' bridges' : ''}`, layout: pipelineLayout, vertex: { module, entryPoint, buffers },
        fragment: { module, entryPoint: 'structure_fragment', targets: [{ format: sceneFormat(gpu) }], constants: { BRIDGES: +bridges } },
        primitive: { topology: 'triangle-list', cullMode },
        depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
    });
    const structureVertices: GPUVertexBufferLayout[] = [{
        arrayStride: STRUCTURE_VERTEX * 4, attributes: [
            { shaderLocation: 0, offset: 0, format: 'sint32x2' }, { shaderLocation: 1, offset: 8, format: 'float32' },
            { shaderLocation: 2, offset: 12, format: 'unorm8x4' }, { shaderLocation: 3, offset: 16, format: 'snorm16x2' },
            { shaderLocation: 4, offset: 20, format: 'float32' }, { shaderLocation: 5, offset: 24, format: 'float32' },
        ],
    }];
    const anchoredVertices: GPUVertexBufferLayout[] = [{
        arrayStride: ANCHORED_VERTEX * 4, attributes: [
            { shaderLocation: 0, offset: 0, format: 'sint16x4' }, { shaderLocation: 1, offset: 8, format: 'uint32' }, { shaderLocation: 2, offset: 12, format: 'unorm8x4' },
        ],
    }];
    // The vertices read no group 2, which holds the shadow map that the casters draw.
    const casterLayout = device.createPipelineLayout({ bindGroupLayouts: [layout, surface, empty, features] });
    const caster = (entryPoint: string, buffers: GPUVertexBufferLayout[]) => device.createRenderPipelineAsync({
        label: `${entryPoint} caster`, layout: casterLayout, vertex: { module, entryPoint, buffers }, primitive: CASTER_PRIMITIVE, depthStencil: CASTER_DEPTH,
    });
    const pipelines = await Promise.all([
        render('structure_vertex', structureVertices, 'back'),
        // Models need no winding: both faces draw.
        render('anchored_vertex', anchoredVertices, 'none'),
        device.createComputePipelineAsync({
            label: 'anchor heights', layout: device.createPipelineLayout({ bindGroupLayouts: [computeLayout, surface, empty, features] }),
            compute: { module, entryPoint: 'anchor_heights' },
        }),
        caster('structure_vertex', structureVertices), caster('anchored_caster', anchoredVertices),
        render('structure_vertex', structureVertices, 'back', true),
        device.createRenderPipelineAsync({
            label: 'structure_vertex bridges caster', layout: casterLayout, vertex: { module, entryPoint: 'structure_vertex', buffers: structureVertices },
            fragment: { module, entryPoint: 'bridge_caster', targets: [] }, primitive: CASTER_PRIMITIVE, depthStencil: CASTER_DEPTH,
        }),
    ]);
    return { layout, empty, computeLayout, pipelines };
}
