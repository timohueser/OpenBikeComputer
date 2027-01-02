import { afterEach, expect, it, vi } from 'vitest';
import { Gpu } from './device';

afterEach(() => vi.unstubAllGlobals());

function mockDevice(device: object) {
    vi.stubGlobal('navigator', { gpu: { requestAdapter: async () => ({ features: new Set(), requestDevice: async () => device }), getPreferredCanvasFormat: () => 'bgra8unorm' } });
}

it('releases the buffers and textures of a scope only, and its pools drop back', async () => {
    const destroyed: number[] = [];
    let next = 0;
    const make = () => { const id = next++; return { destroy: () => destroyed.push(id) }; };
    mockDevice({ createBuffer: make, createTexture: make, addEventListener: () => {}, lost: new Promise(() => {}) });
    const gpu = (await Gpu.request())!;
    gpu.buffer('uniforms', 64, 0);
    const scope = gpu.scope();
    scope.buffer('uniforms', 256, 0);
    scope.texture('pages', {} as GPUTextureDescriptor, 1024);
    expect(Object.fromEntries(gpu.pools)).toEqual({ uniforms: 320, pages: 1024 });
    scope.release();
    scope.release();
    expect(destroyed).toEqual([1, 2]);
    expect(Object.fromEntries(gpu.pools)).toEqual({ uniforms: 64, pages: 0 });
});

it('reports device loss to live scopes and drops listeners whose owner ended', async () => {
    let lose!: (info: GPUDeviceLostInfo) => void;
    const lost = new Promise<GPUDeviceLostInfo>(resolve => { lose = resolve; });
    mockDevice({ addEventListener: () => {}, lost });
    const gpu = (await Gpu.request())!;
    const ended = new AbortController(), running = new AbortController();
    const onEnded = vi.fn(), onRunning = vi.fn(), onLate = vi.fn();
    gpu.scope().onLost(onEnded, ended.signal);
    gpu.scope().onLost(onRunning, running.signal);
    ended.abort();

    const info: GPUDeviceLostInfo = { __brand: 'GPUDeviceLostInfo', reason: 'unknown', message: 'Device lost' };
    lose(info);
    await lost;
    expect(onRunning).toHaveBeenCalledExactlyOnceWith(info);
    expect(onEnded).not.toHaveBeenCalled();

    gpu.onLost(onLate, running.signal);
    gpu.onLost(onEnded, ended.signal);
    await Promise.resolve();
    expect(onLate).toHaveBeenCalledExactlyOnceWith(info);
    expect(onEnded).not.toHaveBeenCalled();
});

it('asks WebKit for a pipeline once the one before has ended, and gives their number', async () => {
    const asked: string[] = [], ends: ((refused?: Error) => void)[] = [];
    const create = ({ label }: { label: string }) => {
        asked.push(label);
        return new Promise<string>((resolve, reject) => ends.push(refused => refused ? reject(refused) : resolve(label)));
    };
    mockDevice({ createRenderPipelineAsync: create, createComputePipelineAsync: create, addEventListener: () => {}, lost: new Promise(() => {}) });
    const gpu = (await Gpu.request())!, { device } = gpu.scope(), counts: number[] = [], closed = new AbortController();
    gpu.scope().onCompiled(count => counts.push(count), closed.signal);
    const sky = device.createRenderPipelineAsync({ label: 'sky' } as GPURenderPipelineDescriptor);
    const stamp = device.createComputePipelineAsync({ label: 'stamp' } as GPUComputePipelineDescriptor);
    const route = device.createRenderPipelineAsync({ label: 'route' } as GPURenderPipelineDescriptor);
    await vi.waitFor(() => expect(asked).toEqual(['sky']));
    ends[0]!();
    expect(await sky).toBe('sky');
    await vi.waitFor(() => expect(asked).toEqual(['sky', 'stamp']));
    ends[1]!(new Error('refused'));
    await expect(stamp).rejects.toThrow('refused');
    await vi.waitFor(() => expect(asked).toEqual(['sky', 'stamp', 'route']));
    expect(counts).toEqual([0, 1]);
    closed.abort();
    ends[2]!();
    await route;
    expect(counts).toEqual([0, 1]);
});
