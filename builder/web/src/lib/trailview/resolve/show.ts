import { NEAR } from '../frame/camera';
import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import type { Frame } from './resolve';
import { HISTORY_DEPTH, type Targets } from './targets';

/** `Show` in show.wgsl. */
const UNIFORM_BYTES = 192;
/** Pixels of a tile's side, as in show.wgsl. */
const TILE = 32;

interface Resources extends Awaited<ReturnType<typeof showPipelines>> {
    gpu: Gpu;
    uniform: GPUBuffer;
    bilinear: GPUSampler;
    texel: GPUSampler;
    none: GPUBindGroup;
}

/**
 * The view rays of a view projection without its jitter, in the columns of a mat3x3f: that of clip point (x, y) is
 * forward + x right + y up, one metre along the view.
 */
function rays(m: Float32Array): number[] {
    return [0, 1, 3].flatMap(row => {
        const axis = [m[row], m[4 + row], m[8 + row]], share = row === 3 ? 1 : 1 / axis.reduce((sum, v) => sum + v * v, 0);
        return [...axis.map(v => v * share), 0];
    });
}

/** Draws the canvas from the last frame's picture alone, as a moved camera sees it. */
export class Show {
    /** The share of the difference to its neighbours that the canvas adds to a pixel: more than the resolve's, for the pixels that lie between the picture's own. */
    sharpen = 0.7;
    private resources?: Resources;
    private asked?: Gpu;
    /** Per parity of the targets: the picture and its depth, and the depth alone. */
    private groups: { show: GPUBindGroup; nearest: GPUBindGroup }[] = [];
    private tiles?: GPUTexture;
    private version = -1;
    /** The frame whose depth the tiles hold. */
    private tiled?: Frame;

    /** Encodes the picture of the frame `last` as the camera of `frame` sees it; false until the pipelines are there. */
    encode(gpu: Gpu, encoder: GPUCommandEncoder, targets: Targets, canvas: () => GPUTextureView, look: GPUBindGroup, last: Frame, frame: Pick<Frame, 'viewProj' | 'eye'>, timestampWrites?: GPURenderPassTimestampWrites): boolean {
        const r = this.resources;
        if (r?.gpu !== gpu) {
            if (this.asked !== gpu) void this.attach(gpu);
            return false;
        }
        const { device } = gpu;
        if (this.version !== targets.version) {
            this.version = targets.version;
            this.tiled = undefined;
            if (this.tiles) gpu.destroy('targets', this.tiles);
            const size = [Math.ceil(targets.width / TILE), Math.ceil(targets.height / TILE)];
            this.tiles = gpu.texture('targets', { size, format: HISTORY_DEPTH, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING }, 2 * size[0] * size[1]);
            const tiles = this.tiles.createView();
            this.groups = [0, 1].map(p => {
                const depth = targets.historyDepth[1 - p].createView();
                return {
                    show: device.createBindGroup({ layout: r.layout, entries: [
                        { binding: 0, resource: { buffer: r.uniform } }, { binding: 1, resource: tiles }, { binding: 3, resource: targets.history[1 - p].createView() }, { binding: 4, resource: r.bilinear },
                        { binding: 5, resource: r.texel }, { binding: 6, resource: depth },
                    ] }),
                    nearest: device.createBindGroup({ layout: r.depthOnly, entries: [{ binding: 5, resource: r.texel }, { binding: 6, resource: depth }] }),
                };
            });
        }
        const draw = (view: GPUTextureView, pipeline: GPURenderPipeline, groups: GPUBindGroup[], timestampWrites?: GPURenderPassTimestampWrites) => {
            const pass = encoder.beginRenderPass({ colorAttachments: [{ view, loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 1] }], timestampWrites });
            pass.setPipeline(pipeline);
            groups.forEach((group, i) => pass.setBindGroup(i, group));
            pass.draw(3);
            pass.end();
        };
        if (this.tiled !== last) {
            this.tiled = last;
            draw(this.tiles!.createView(), r.nearest, [this.groups[targets.parity].nearest]);
        }
        const data = new Float32Array(UNIFORM_BYTES / 4);
        data.set(last.viewProj, 0);
        data.set([...rays(frame.viewProj), ...rays(last.viewProj)], 16);
        data.set([frame.eye[0] - last.eye[0], frame.eye[1] - last.eye[1], frame.eye[2] - last.eye[2], NEAR, this.sharpen], 40);
        device.queue.writeBuffer(r.uniform, 0, data);
        draw(canvas(), r.show, [this.groups[targets.parity].show, r.none, look], timestampWrites);
        return true;
    }

    private async attach(gpu: Gpu): Promise<void> {
        this.asked = gpu;
        const { device } = gpu, pipelines = await gpu.once(showPipelines);
        this.version = -1;
        this.resources = {
            gpu, ...pipelines, none: device.createBindGroup({ layout: pipelines.empty, entries: [] }),
            uniform: gpu.buffer('uniforms', UNIFORM_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST),
            bilinear: device.createSampler({ magFilter: 'linear', minFilter: 'linear' }),
            texel: device.createSampler(),
        };
    }
}

/** The pipelines of the pass, with the look of shade.wgsl in group 2, and of the tiles of the nearest depth. */
async function showPipelines(gpu: Gpu) {
    const { device } = gpu, visibility = GPUShaderStage.FRAGMENT, float: GPUTextureBindingLayout = { sampleType: 'float' };
    const depth: GPUBindGroupLayoutEntry[] = [{ binding: 5, visibility, sampler: { type: 'non-filtering' } }, { binding: 6, visibility, texture: float }];
    const layout = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility, buffer: { type: 'uniform' } },
        { binding: 1, visibility, texture: float },
        { binding: 3, visibility, texture: float },
        { binding: 4, visibility, sampler: { type: 'filtering' } },
        ...depth,
    ] });
    const depthOnly = device.createBindGroupLayout({ entries: depth }), empty = device.createBindGroupLayout({ entries: [] });
    const module = device.createShaderModule({ label: 'show', code: wgsl('resolve/show.wgsl') });
    const make = (entryPoint: string, format: GPUTextureFormat, bindGroupLayouts: GPUBindGroupLayout[]) => device.createRenderPipelineAsync({
        label: entryPoint, layout: device.createPipelineLayout({ bindGroupLayouts }), vertex: { module, entryPoint: 'show_vertex' }, fragment: { module, entryPoint, targets: [{ format }] },
    });
    const [show, nearest] = await Promise.all([make('show_fragment', gpu.format, [layout, empty, gpu.once(layouts).ground]), make('nearest_fragment', HISTORY_DEPTH, [depthOnly])]);
    return { layout, depthOnly, empty, show, nearest };
}
