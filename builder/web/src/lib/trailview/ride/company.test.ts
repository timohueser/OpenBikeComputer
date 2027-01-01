import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Gpu } from '../gpu/device';
import { Company } from './company';

/** A device whose pipelines compile when the test says so, and the buffers that nobody destroyed. */
function device() {
    const live = new Set<object>();
    let compile!: () => void;
    const pipelines = new Promise(resolve => compile = () => resolve({ layouts: [{}, {}] }));
    const gpu = {
        once: () => pipelines, device: { queue: { writeBuffer() {} }, createBindGroup: () => ({}) },
        buffer: () => { const buffer = {}; live.add(buffer); return buffer; }, destroy: (_: string, buffer: object) => live.delete(buffer),
    };
    return { gpu: gpu as unknown as Gpu, live, compile };
}
const frame = {} as GPUBuffer;

beforeEach(() => void vi.stubGlobal('GPUBufferUsage', { UNIFORM: 64, VERTEX: 32, INDEX: 16, COPY_DST: 8 }));
afterEach(() => void vi.unstubAllGlobals());

it('holds one set of buffers when the engine attaches it twice, and on a new device', async () => {
    const company = new Company(), first = device(), second = device();
    const attached = [company.attach(first.gpu, frame), company.attach(first.gpu, frame)];
    first.compile();
    await Promise.all(attached);
    expect(first.live.size).toBe(5);
    await company.attach(first.gpu, frame);
    expect(first.live.size).toBe(5);
    second.compile();
    await company.attach(second.gpu, frame);
    expect([first.live.size, second.live.size]).toEqual([0, 5]);
    company.detach();
    expect(second.live.size).toBe(0);
});

it('makes nothing when the rider leaves while its pipelines compile', async () => {
    const company = new Company(), { gpu, live, compile } = device(), attached = company.attach(gpu, frame);
    company.detach();
    compile();
    await attached;
    expect(live.size).toBe(0);
});
