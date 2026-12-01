// The ways of a stroke page, drawn from the record lines of its cell's far block (strokes.wgsl) where a lookup
// page looks them up per texel (model.wgsl). Four passes draw each stroke job into its tile of an atlas, which
// both stamp entries (stamp.wgsl) read.
import type { Gpu } from '../gpu/device';
import { wgsl } from '../gpu/wgsl';
import { PAGE } from '../stream/heights';
import { CELL_LEVEL, type Node } from './lod';

/** As records.rs: the words of a line and of a sample, and the shift of a line's leg in its finish word. */
const LINE = 18, SAMPLE = 12, LEG_SHIFT = 24;
/** Instance flags above the sample index: the line's first or last end is a cut, where its way goes on as another leg. */
const CUT_START = 1 << 16, CUT_END = 1 << 17;
/** The bytes of a job's uniform: a dynamic offset steps by 256. */
const UNIFORM = 256;
/** The most tiles of an atlas: `stroke_tiles` of stamp.wgsl holds a far block per tile. */
const MOST_TILES = 16;

/**
 * A far block's strokes: per centre-line segment its line, its first sample with the cut flags, and the ranks of both
 * samples in the overlay's order (the line's key, then the sample's name); the count of ranks; a height of the cell.
 */
export interface CellStrokes { instances: Uint32Array<ArrayBuffer>; count: number; keys: number; base: number }

/** The strokes of a far block (`faces::records::far`): every segment of every record line. */
export function strokesOf(words: Uint32Array): CellStrokes {
    const lines = words[3], lineAt = words[6], sampleAt = words[7], keyAt = words[8];
    const word = (l: number, k: number) => words[lineAt + LINE * l + k];
    const pairs: number[] = [];
    for (let l = 0; l < lines; l++) for (let i = 0; i < word(l, 3); i++) pairs.push(words[keyAt + l] * 2 ** 20 + words[sampleAt + SAMPLE * (word(l, 2) + i) + 4]);
    const rank = new Map([...new Set(pairs)].sort((a, b) => a - b).map((v, i) => [v, i]));
    const out: number[] = [];
    // A line ends square where its way goes on as its next leg (the crate's cut ends).
    const leg = (l: number) => word(l, 1) >>> LEG_SHIFT;
    let at = 0;
    for (let l = 0; l < lines; l++) {
        const first = word(l, 2), n = word(l, 3);
        const cuts = (leg(l) > 0 ? CUT_START : 0) | (l + 1 < lines && word(l + 1, 0) === word(l, 0) && leg(l + 1) === leg(l) + 1 ? CUT_END : 0);
        for (let i = 0; i + 1 < n; i++) {
            const a = sampleAt + SAMPLE * (first + i), b = a + SAMPLE;
            if (words[a] !== words[b] || words[a + 1] !== words[b + 1]) out.push(l, i | cuts, rank.get(pairs[at + i])!, rank.get(pairs[at + i + 1])!);
        }
        at += n;
    }
    const base = pairs.length ? new Float32Array(words.buffer, words.byteOffset + 4 * (sampleAt + 5), 1)[0] : 0;
    return { instances: new Uint32Array(out), count: out.length / 4, keys: Math.max(1, rank.size), base: Number.isFinite(base) ? base : 0 };
}

/** A stamp job that the strokes draw: its tile, its page, the word offset of its cell's far block, and its strokes. */
export interface StrokeJob { tile: number; node: Node; far: number; strokes: CellStrokes }

interface Targets { owner: GPUTexture; frame: GPUTexture; dist: GPUTexture; lower: GPUTexture; upper: GPUTexture; depth: GPUTexture }
export interface StrokePipelines { owner: GPURenderPipeline; dist: GPURenderPipeline; fill: GPURenderPipeline; cut: GPURenderPipeline; layout0: GPUBindGroupLayout; layout1: GPUBindGroupLayout }

/**
 * The atlas of the frame's stroke jobs, a page-sized tile each, and the far block of each tile (`stroke_tiles` of
 * stamp.wgsl). The instances of the frame's jobs share one vertex buffer.
 */
export class Strokes {
    private readonly side: number;
    private targets?: Targets;
    private pipelines?: StrokePipelines;
    private uniform?: GPUBuffer;
    private instances?: GPUBuffer;
    private group0?: GPUBindGroup;
    private group1?: GPUBindGroup;
    /** The far block's word offset per tile, as the stamp reads it. */
    tiles?: GPUBuffer;

    constructor(readonly count: number, private gpu?: Gpu) {
        this.side = Math.sqrt(count);
        if (!Number.isInteger(this.side) || count > MOST_TILES) throw new Error(`The stroke atlas takes a square number of tiles up to ${MOST_TILES}, not ${count}.`);
    }

    /** Takes the targets on a device with its pipelines; `model` is the records texture. Returns the views that the stamp binds. */
    attach(gpu: Gpu, model: GPUTexture, p: StrokePipelines): GPUTextureView[] {
        this.gpu = gpu;
        this.pipelines = p;
        const size = [this.side * PAGE, this.side * PAGE], texels = size[0] * size[1];
        const make = (format: GPUTextureFormat, bytes: number, usage = GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING) => gpu.texture('strokes', { size, format, usage }, bytes * texels);
        const t = this.targets = { owner: make('r32uint', 4), frame: make('rgba32float', 16), dist: make('rgba16float', 8), lower: make('r32float', 4), upper: make('r32float', 4), depth: make('depth32float', 4, GPUTextureUsage.RENDER_ATTACHMENT) };
        this.uniform = gpu.buffer('strokes', UNIFORM * this.count, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
        this.tiles = gpu.buffer('strokes', 4 * MOST_TILES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
        this.instances = undefined;
        this.group0 = gpu.device.createBindGroup({ layout: p.layout0, entries: [{ binding: 0, resource: { buffer: this.uniform, size: UNIFORM } }, { binding: 8, resource: model.createView() }] });
        this.group1 = gpu.device.createBindGroup({ layout: p.layout1, entries: [{ binding: 0, resource: t.lower.createView() }] });
        return [t.owner, t.frame, t.dist, t.lower, t.upper].map(texture => texture.createView());
    }

    /** Encodes the four passes of the frame's stroke jobs, each into its tile, timed as one pass `strokes`. */
    encode(encoder: GPUCommandEncoder, jobs: StrokeJob[], time: (pass: string) => GPURenderPassTimestampWrites | undefined = () => undefined): void {
        const { gpu, targets: t, pipelines: p } = this;
        if (!jobs.length || !gpu || !t || !p) return;
        const data = new ArrayBuffer(UNIFORM * this.count), ints = new Int32Array(data), floats = new Float32Array(data), uints = new Uint32Array(data);
        const tiles = new Uint32Array(MOST_TILES);
        // Each cell's instances once, after the others.
        const firsts = new Map<CellStrokes, number>();
        for (const { strokes } of jobs) if (!firsts.has(strokes)) firsts.set(strokes, [...firsts.keys()].reduce((sum, s) => sum + s.count, 0));
        const total = [...firsts.keys()].reduce((sum, s) => sum + s.count, 0);
        if (!this.instances || this.instances.size < 16 * total) {
            if (this.instances) gpu.destroy('strokes', this.instances);
            this.instances = gpu.buffer('strokes', Math.max(16, 2 ** Math.ceil(Math.log2(16 * total))), GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST);
        }
        for (const [strokes, first] of firsts) if (strokes.count) gpu.device.queue.writeBuffer(this.instances, 16 * first, strokes.instances);
        for (const { tile, node, far, strokes } of jobs) {
            const w = (UNIFORM / 4) * tile, shift = node.level - CELL_LEVEL, upt = 2 ** (26 - node.level);
            // The page's corner in frame units from the cell's origin.
            ints.set([(node.x - ((node.x >> shift) << shift)) * PAGE * upt, (node.y - ((node.y >> shift) << shift)) * PAGE * upt], w);
            floats.set([PAGE * (tile % this.side), PAGE * Math.floor(tile / this.side), upt], w + 2);
            uints[w + 5] = far;
            floats.set([strokes.keys, strokes.base], w + 6);
            tiles[tile] = far;
        }
        gpu.device.queue.writeBuffer(this.uniform!, 0, data);
        gpu.device.queue.writeBuffer(this.tiles!, 0, tiles);
        const draw = (pass: GPURenderPassEncoder, pipeline: GPURenderPipeline, cut = false) => {
            pass.setPipeline(pipeline);
            if (cut) pass.setBindGroup(1, this.group1!);
            pass.setVertexBuffer(0, this.instances!);
            for (const { tile, strokes } of jobs) {
                const x = PAGE * (tile % this.side), y = PAGE * Math.floor(tile / this.side);
                pass.setViewport(x, y, PAGE, PAGE, 0, 1);
                pass.setScissorRect(x, y, PAGE, PAGE);
                pass.setBindGroup(0, this.group0!, [UNIFORM * tile]);
                if (strokes.count) pass.draw(4, strokes.count, 0, firsts.get(strokes));
            }
            pass.end();
        };
        const colour = (texture: GPUTexture, clear: GPUColor): GPURenderPassColorAttachment => ({ view: texture.createView(), loadOp: 'clear', storeOp: 'store', clearValue: clear });
        const depth = (clear: number): GPURenderPassDepthStencilAttachment => ({ view: t.depth.createView(), depthLoadOp: 'clear', depthStoreOp: 'discard', depthClearValue: clear });
        const w = time('strokes');
        const begin = w && { querySet: w.querySet, beginningOfPassWriteIndex: w.beginningOfPassWriteIndex }, end = w && { querySet: w.querySet, endOfPassWriteIndex: w.endOfPassWriteIndex };
        draw(encoder.beginRenderPass({ label: 'strokes owner', colorAttachments: [colour(t.frame, [0, 0, 0, 0]), colour(t.owner, [0xffffffff, 0, 0, 0])], depthStencilAttachment: depth(1), timestampWrites: begin }), p.owner);
        draw(encoder.beginRenderPass({ label: 'strokes distances', colorAttachments: [colour(t.dist, [60000, 60000, 60000, 60000])] }), p.dist);
        draw(encoder.beginRenderPass({ label: 'strokes fill', colorAttachments: [colour(t.lower, [-1e9, 0, 0, 0])], depthStencilAttachment: depth(0) }), p.fill);
        draw(encoder.beginRenderPass({ label: 'strokes cut', colorAttachments: [colour(t.upper, [1e9, 0, 0, 0])], depthStencilAttachment: depth(1), timestampWrites: end }), p.cut, true);
    }
}

/** The pipelines of the four passes, made once per device with the terrain's (`terrainPipelines`). */
export async function strokePipelines(gpu: Gpu): Promise<StrokePipelines> {
    const { device } = gpu, VF = GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT;
    const layout0 = device.createBindGroupLayout({ entries: [{ binding: 0, visibility: VF, buffer: { type: 'uniform', hasDynamicOffset: true } }, { binding: 8, visibility: VF, texture: { sampleType: 'uint' } }] });
    const layout1 = device.createBindGroupLayout({ entries: [{ binding: 0, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: 'unfilterable-float' } }] });
    const module = device.createShaderModule({ label: 'strokes', code: wgsl('terrain/strokes.wgsl') });
    const buffers: GPUVertexBufferLayout[] = [{ arrayStride: 16, stepMode: 'instance', attributes: [{ shaderLocation: 0, format: 'uint32x4', offset: 0 }] }];
    const pipeline = (label: string, pass: number, entryPoint: string, targets: GPUColorTargetState[], depth?: GPUCompareFunction, groups = [layout0]) => device.createRenderPipelineAsync({
        label, layout: device.createPipelineLayout({ bindGroupLayouts: groups }),
        vertex: { module, entryPoint: 'stroke_vertex', buffers, constants: { PASS: pass } },
        fragment: { module, entryPoint, targets },
        primitive: { topology: 'triangle-strip' },
        ...(depth ? { depthStencil: { format: 'depth32float', depthWriteEnabled: true, depthCompare: depth } } : {}),
    });
    const min: GPUBlendComponent = { operation: 'min', srcFactor: 'one', dstFactor: 'one' };
    const [owner, dist, fill, cut] = await Promise.all([
        pipeline('strokes owner', 0, 'owner_fragment', [{ format: 'rgba32float' }, { format: 'r32uint' }], 'less'),
        pipeline('strokes distances', 1, 'distance_fragment', [{ format: 'rgba16float', blend: { color: min, alpha: min } }]),
        pipeline('strokes fill', 2, 'fill_fragment', [{ format: 'r32float' }], 'greater'),
        pipeline('strokes cut', 2, 'cut_fragment', [{ format: 'r32float' }], 'less', [layout0, layout1]),
    ]);
    return { owner, dist, fill, cut, layout0, layout1 };
}
