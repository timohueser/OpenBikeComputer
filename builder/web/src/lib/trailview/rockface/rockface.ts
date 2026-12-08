import type { Gpu } from '../gpu/device';
import { layouts } from '../gpu/layouts';
import { wgsl } from '../gpu/wgsl';
import { EYE, Instances, type Producer, type Surfaces } from '../instances/instances';
import type { PassTimes } from '../gpu/timing';
import { DEPTH, sceneFormat, type Targets } from '../resolve/targets';
import { BUDGET, EVERY, FACES, faceSettings, facesOn, REACH_BYTE, SIDE } from './settings';

/** Bytes of `Patch` and of `Shape` in patch.wgsl; the patches a frame draws at most; the cells along a patch (N). */
const PATCH_BYTES = 16, SHAPE_BYTES = 16, PATCHES = 8192, N = 8;
/** The bytes of `Args` in place.wgsl before the workgroups of shape_of. */
const SHAPED_BYTE = 20;

/** The format of the picture that the shape step draws into (face_fragment of draw.wgsl) and its bytes per pixel. */
const SHAPED: GPUTextureFormat = 'rgba32uint', SHAPED_BYTES = 16;

interface Resources {
    blocks: GPUComputePipeline; blocksGroup: GPUBindGroup; found: GPUBuffer;
    place: GPUComputePipeline; placeGroup: GPUBindGroup;
    shaping: GPUComputePipeline; shapingGroup: GPUBindGroup;
    mesh: GPURenderPipeline; meshGroup: GPUBindGroup;
    shade: GPURenderPipeline; frame: GPUBindGroupEntry; params: GPUBuffer;
    args: GPUBuffer; indices: GPUBuffer;
    surface: GPUBindGroup; features: GPUBindGroup;
}

/** The rock faces: a fine mesh on steep bare rock that stands out of the face in beds and blocks (draw.wgsl). */
export class RockFaces implements Producer {
    private resources?: Resources;
    private gpu?: Gpu;
    /** The picture of the faces' shape, as large as the frame's targets, and the group that reads it. */
    private shaped?: { texture: GPUTexture; version: number; group: GPUBindGroup };
    private reading = false;
    /** The frames that `encode` saw since the eye last rested: the patches are found anew on every second one. */
    private frames = 0;

    /** The share of the reach that the search uses: under 1 where more patches than BUDGET are in view. */
    private fitted = 1;
    private stale = false;

    /**
     * Reads the count of the last search, and fits the reach to the budget: a view full of rock draws a coarser mesh,
     * as rock farther off does. The reach changes by a small step at a time, and rests while the count lies a little
     * under the budget.
     */
    private fit(r: Resources, { device }: Gpu): void {
        if (this.reading) return;
        this.reading = true;
        const buffer = device.createBuffer({ size: 4, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
        const encoder = device.createCommandEncoder();
        encoder.copyBufferToBuffer(r.args, 4, buffer, 0, 4);
        device.queue.submit([encoder.finish()]);
        void buffer.mapAsync(GPUMapMode.READ).then(() => {
            const over = new Uint32Array(buffer.getMappedRange())[0] / BUDGET;
            buffer.destroy();
            // Another attach began anew.
            if (r !== this.resources) return;
            this.reading = false;
            // The count after a change of the reach is still the old reach's.
            if (this.stale) {
                this.stale = false;
                return;
            }
            if (!(over > 1 || (over < 0.8 && this.fitted < 1))) return;
            this.fitted = Math.min(1, Math.max(0.3, this.fitted * Math.min(1.4, Math.max(0.6, (0.9 / Math.max(over, 0.01)) ** 0.7))));
            this.stale = true;
            device.queue.writeBuffer(r.params, REACH_BYTE, new Float32Array([FACES.reach * this.fitted]));
        }, () => {
            // A lost device ends the read: the next attach begins anew.
        });
    }

    /** The eye rests: the next `encode` searches, so a depth of the same view hides its patches, as it hides the instances. */
    rest(): void {
        this.frames = 0;
    }

    constructor(private readonly instances: Instances) {
        if (facesOn()) instances.produce(this);
    }

    async attach(gpu: Gpu, { surface, features }: Surfaces): Promise<void> {
        this.resources = undefined;
        this.frames = 0;
        this.fitted = 1;
        this.reading = this.stale = false;
        this.gpu = gpu;
        if (!facesOn()) return;
        const { device } = gpu, params = faceSettings(gpu);
        // After the patches, every block of every size's grid at most (blocks_of of place.wgsl).
        const patches = gpu.buffer('rock face patches', (PATCHES + (SIDE / 8 + 1) ** 2 * FACES.sizes) * PATCH_BYTES, GPUBufferUsage.STORAGE);
        const shapes = gpu.buffer('rock face shapes', PATCHES * (N + 1) ** 2 * SHAPE_BYTES, GPUBufferUsage.STORAGE);
        const args = gpu.buffer('rock face draw', SHAPED_BYTE + 12, GPUBufferUsage.STORAGE | GPUBufferUsage.INDIRECT | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC);
        const index: number[] = [];
        for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
            // The diagonals turn from one cell to the next: no direction shows in the mesh.
            const a = y * (N + 1) + x, b = a + 1, c = a + N + 1, d = c + 1;
            index.push(...((x + y) & 1 ? [a, c, d, a, d, b] : [a, c, b, b, c, d]));
        }
        const indices = gpu.buffer('rock face indices', index.length * 2, GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST);
        device.queue.writeBuffer(indices, 0, new Uint16Array(index));
        const [blocks, place, shaping, mesh, shade] = await Promise.all([gpu.once(blocksPipeline), gpu.once(placePipeline), gpu.once(shapePipeline), gpu.once(meshPipeline), gpu.once(shadePipeline)]);
        const found = gpu.buffer('rock face blocks', 12, GPUBufferUsage.STORAGE | GPUBufferUsage.INDIRECT | GPUBufferUsage.COPY_DST);
        this.shaped = undefined;
        const [frame] = this.instances.emitResources(EYE);
        this.resources = {
            blocks, found, place, shaping, mesh, shade, frame, params, args, indices, surface, features,
            blocksGroup: device.createBindGroup({ layout: blocks.getBindGroupLayout(0), entries: [
                ...this.instances.emitResources(EYE), { binding: 9, resource: { buffer: patches } }, { binding: 11, resource: { buffer: found } },
            ] }),
            placeGroup: device.createBindGroup({ layout: place.getBindGroupLayout(0), entries: [
                ...this.instances.emitResources(EYE), { binding: 9, resource: { buffer: patches } }, { binding: 10, resource: { buffer: args } },
            ] }),
            shapingGroup: device.createBindGroup({ layout: shaping.getBindGroupLayout(0), entries: [
                ...this.instances.emitResources(EYE), { binding: 9, resource: { buffer: patches } }, { binding: 12, resource: { buffer: shapes } },
            ] }),
            meshGroup: device.createBindGroup({ layout: mesh.getBindGroupLayout(0), entries: [
                frame, { binding: 9, resource: { buffer: patches } }, { binding: 12, resource: { buffer: shapes } },
            ] }),
        };
    }

    encode(pass: GPUComputePassEncoder, ground: GPUBindGroup, view: number): void {
        const r = this.resources;
        if (!r || !this.gpu || view !== EYE) return;
        // The patches and their vertices keep to the world, so a frame can draw the ones of the frame before it: the
        // search runs on every second frame, and reaches a little past the view's edge for the turn of the eye in between.
        if (this.frames++ % EVERY) return;
        // Before the count begins anew.
        this.fit(r, this.gpu);
        this.gpu.device.queue.writeBuffer(r.args, 0, new Uint32Array([6 * N * N, 0, 0, 0, 0, 0, 1, 1]));
        this.gpu.device.queue.writeBuffer(r.found, 0, new Uint32Array([0, 1, 1]));
        pass.setBindGroup(1, r.surface);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, r.features);
        pass.setBindGroup(0, r.blocksGroup);
        pass.setPipeline(r.blocks);
        const groups = Math.ceil((SIDE / 8 + 1) / 8);
        pass.dispatchWorkgroups(groups, groups, FACES.sizes);
        pass.setBindGroup(0, r.placeGroup);
        pass.setPipeline(r.place);
        pass.dispatchWorkgroupsIndirect(r.found, 0);
        pass.setBindGroup(0, r.shapingGroup);
        pass.setPipeline(r.shaping);
        pass.dispatchWorkgroupsIndirect(r.args, SHAPED_BYTE);
    }

    /**
     * Draws the faces' shape into the frame's depth and into a picture of its own, in a pass before the frame's:
     * the ground that the faces hide fails the depth test. True when it drew: the frame's pass then keeps the depth.
     * After a lost device the faces attach later than the frame draws on the next one: until then they draw nothing.
     */
    shape(gpu: Gpu, encoder: GPUCommandEncoder, targets: Targets, [width, height]: number[], times: PassTimes): boolean {
        const r = this.resources;
        if (!r || gpu !== this.gpu || !targets.scene || !targets.depth) return false;
        if (this.shaped?.version !== targets.version) {
            if (this.shaped) gpu.destroy('rock faces', this.shaped.texture);
            const size = [targets.scene.width, targets.scene.height];
            const texture = gpu.texture('rock faces', { size, format: SHAPED, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.TEXTURE_BINDING }, SHAPED_BYTES * size[0] * size[1]);
            const group = gpu.device.createBindGroup({ layout: r.shade.getBindGroupLayout(0), entries: [r.frame, { binding: 9, resource: texture.createView() }] });
            this.shaped = { texture, version: targets.version, group };
        }
        const pass = encoder.beginRenderPass({
            colorAttachments: [{ view: this.shaped.texture.createView(), loadOp: 'clear', storeOp: 'store', clearValue: [0, 0, 0, 0] }],
            depthStencilAttachment: { view: targets.depth.createView(), depthClearValue: 0, depthLoadOp: 'clear', depthStoreOp: 'store' },
            timestampWrites: times.writes('faces'),
        });
        pass.setViewport(0, 0, width, height, 0, 1);
        pass.setBindGroup(0, r.meshGroup);
        pass.setBindGroup(1, r.surface);
        pass.setIndexBuffer(r.indices, 'uint16');
        pass.setPipeline(r.mesh);
        pass.drawIndexedIndirect(r.args, 0);
        pass.end();
        return true;
    }

    /** Colours the faces that `shape` drew: first in the frame's pass, so all that stands before a face draws over it. */
    draw(pass: GPURenderPassEncoder, ground: GPUBindGroup): void {
        const r = this.resources;
        if (!r || !this.shaped) return;
        pass.setBindGroup(0, this.shaped.group);
        pass.setBindGroup(1, r.surface);
        pass.setBindGroup(2, ground);
        pass.setBindGroup(3, r.features);
        pass.setPipeline(r.shade);
        pass.draw(3);
    }
}

/** A step of the placement (place.wgsl): its entry point with the storage buffers at `bindings` that it reads and writes. */
function placeStep(gpu: Gpu, entryPoint: string, bindings: number[]): Promise<GPUComputePipeline> {
    const { device } = gpu, { surface, ground, features } = gpu.once(layouts), C = GPUShaderStage.COMPUTE;
    const group = device.createBindGroupLayout({ entries: [
        ...Instances.emitEntries(),
        ...bindings.map(binding => ({ binding, visibility: C, buffer: { type: 'storage' as const } })),
    ] });
    const module = device.createShaderModule({ label: 'rock faces place', code: wgsl('rockface/place.wgsl') });
    return device.createComputePipelineAsync({ label: entryPoint, layout: device.createPipelineLayout({ bindGroupLayouts: [group, surface, ground, features] }), compute: { module, entryPoint } });
}

const blocksPipeline = (gpu: Gpu) => placeStep(gpu, 'blocks_of', [9, 11]);
const placePipeline = (gpu: Gpu) => placeStep(gpu, 'faces_of', [9, 10]);
const shapePipeline = (gpu: Gpu) => placeStep(gpu, 'shape_of', [9, 12]);

function meshPipeline(gpu: Gpu): Promise<GPURenderPipeline> {
    const { device } = gpu, { surface } = gpu.once(layouts), V = GPUShaderStage.VERTEX;
    const group = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: V, buffer: { type: 'uniform' } },
        { binding: 9, visibility: V, buffer: { type: 'read-only-storage' } },
        { binding: 12, visibility: V, buffer: { type: 'read-only-storage' } },
    ] });
    const module = device.createShaderModule({ label: 'rock faces draw', code: wgsl('rockface/draw.wgsl') });
    return device.createRenderPipelineAsync({
        label: 'rock faces', layout: device.createPipelineLayout({ bindGroupLayouts: [group, surface] }),
        vertex: { module, entryPoint: 'face_vertex' },
        fragment: { module, entryPoint: 'face_fragment', targets: [{ format: SHAPED }] },
        // The mesh is one sheet that the relief only pushes sideways: a triangle that shows its back is seen from
        // inside the rock.
        primitive: { topology: 'triangle-list', cullMode: 'back' },
        depthStencil: { format: DEPTH, depthWriteEnabled: true, depthCompare: 'greater' },
    });
}

function shadePipeline(gpu: Gpu): Promise<GPURenderPipeline> {
    const { device } = gpu, { surface, ground, features } = gpu.once(layouts), F = GPUShaderStage.FRAGMENT;
    const group = device.createBindGroupLayout({ entries: [
        { binding: 0, visibility: F, buffer: { type: 'uniform' } },
        { binding: 9, visibility: F, texture: { sampleType: 'uint' } },
    ] });
    const module = device.createShaderModule({ label: 'rock faces shade', code: wgsl('rockface/shade.wgsl') });
    return device.createRenderPipelineAsync({
        label: 'rock faces shade', layout: device.createPipelineLayout({ bindGroupLayouts: [group, surface, ground, features] }),
        vertex: { module, entryPoint: 'screen_vertex' },
        // A face holds no road and no way's paint (BAND of look.wgsl), and none of the detail at the feet (DETAIL).
        fragment: { module, entryPoint: 'face_colour', targets: [{ format: sceneFormat(gpu) }], constants: { BAND: 1, DETAIL: 0 } },
        primitive: { topology: 'triangle-list' },
        // The step draws at the far end of the depth, which is 0: it passes only where a face wrote its own.
        depthStencil: { format: DEPTH, depthWriteEnabled: false, depthCompare: 'less' },
    });
}
