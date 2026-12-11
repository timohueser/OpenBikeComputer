import type { Gpu } from '../gpu/device';
import { wgsl } from '../gpu/wgsl';

/** The side in texels of the rock picture, as SIDE of picture-make.wgsl, and its layers: the map plane's, one per habit and the sward's. */
const SIDE = 512, LAYERS = 8;

/**
 * The rock picture (picture-make.wgsl) and its sampler, one per device: the ground's bind group holds them
 * (gpu/layouts.ts). The device makes the picture, so it costs the page no time.
 */
export function rockPicture(gpu: Gpu): { view: GPUTextureView; sampler: GPUSampler } {
    const { device } = gpu, S = SIDE, levels = Math.log2(S) + 1, usage = GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.STORAGE_BINDING;
    const picture = gpu.texture('rock picture', { size: [S, S, LAYERS], mipLevelCount: levels, format: 'rgba8unorm', usage }, LAYERS * 4 * S ** 2 * 4 / 3);
    const surfaces = device.createTexture({ label: 'rock picture surfaces', size: [S, S, LAYERS], format: 'rg32float', usage });
    const module = device.createShaderModule({ label: 'rock picture', code: wgsl('rock/picture-make.wgsl') });
    const pipeline = (entryPoint: string) => device.createComputePipeline({ label: `rock picture ${entryPoint}`, layout: 'auto', compute: { module, entryPoint } });
    const encoder = device.createCommandEncoder({ label: 'rock picture' });
    const run = (step: GPUComputePipeline, entries: GPUBindGroupEntry[], side: number) => {
        const pass = encoder.beginComputePass();
        pass.setPipeline(step);
        pass.setBindGroup(0, device.createBindGroup({ layout: step.getBindGroupLayout(0), entries }));
        pass.dispatchWorkgroups(Math.ceil(side / 8), Math.ceil(side / 8), LAYERS);
        pass.end();
    };
    const level = (l: number) => picture.createView({ dimension: '2d-array', baseMipLevel: l, mipLevelCount: 1 });
    run(pipeline('make_surface'), [{ binding: 0, resource: surfaces.createView() }], S);
    run(pipeline('make_picture'), [{ binding: 1, resource: surfaces.createView() }, { binding: 2, resource: level(0) }], S);
    const halve = pipeline('halve');
    for (let l = 1; l < levels; l++) run(halve, [{ binding: 3, resource: level(l - 1) }, { binding: 4, resource: level(l) }], S >> l);
    device.queue.submit([encoder.finish()]);
    surfaces.destroy();
    const sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear', mipmapFilter: 'linear', addressModeU: 'repeat', addressModeV: 'repeat', maxAnisotropy: 4 });
    return { view: picture.createView({ dimension: '2d-array' }), sampler };
}
