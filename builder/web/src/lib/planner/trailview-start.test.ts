import { afterEach, expect, it, vi } from 'vitest';
import { plannerTier } from '../trailview/budget';
import { TrailView } from '../trailview/engine';
import { Gpu } from '../trailview/gpu/device';
import { GroundSource } from '../trailview/stream/ground';
import * as terrain from '../trailview/stream/terrain';
import type { View } from '../trailview/view';
import type { PlannerConfig } from './config';
import * as drop from './trailview-first';
import { startTrailView, trailViewOpen, viewSettled } from './trailview-start';

const canvas = {} as HTMLCanvasElement, config = { layers: {} } as PlannerConfig, view = { lon: 8, lat: 46 } as View;

afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
});

it('uses the phone budget for touch-first or low-memory devices', () => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    vi.stubGlobal('navigator', {});
    expect(plannerTier()).toBe('desktop');
    vi.stubGlobal('navigator', { deviceMemory: 4 });
    expect(plannerTier()).toBe('phone');
    vi.stubGlobal('navigator', { deviceMemory: 8 });
    expect(plannerTier()).toBe('desktop');
    vi.stubGlobal('matchMedia', () => ({ matches: true }));
    expect(plannerTier()).toBe('phone');
});

it('ends eye requests on close while the ground is opening, before attaching a device', async () => {
    const closed = new AbortController();
    const tiles = vi.spyOn(terrain, 'eyeTiles').mockReturnValue({} as terrain.EyeTiles);
    vi.spyOn(GroundSource, 'open').mockImplementation(async () => { closed.abort(); return undefined; });
    await expect(TrailView.start(canvas, {} as Gpu, config, view, 1, { signal: closed.signal })).rejects.toMatchObject({ name: 'AbortError' });
    expect(tiles.mock.calls[0][3].aborted).toBe(true);
});

it('reuses the pending device on immediate reopen and ignores a late first view', async () => {
    vi.stubGlobal('matchMedia', () => ({ matches: true }));
    const gpu = { device: { lost: new Promise(() => {}) } } as Gpu;
    const request = vi.spyOn(Gpu, 'request').mockResolvedValue(gpu);
    vi.spyOn(TrailView, 'prepare').mockResolvedValue();
    const engine = { view } as TrailView;
    const start = vi.spyOn(TrailView, 'start').mockResolvedValue(engine);
    const open = (controller: AbortController, near?: drop.Near) => startTrailView(canvas, config, view, near, controller.signal);
    const first = new AbortController(), second = new AbortController(), last = new AbortController();
    const waiting = open(first);
    first.abort();
    let arrive!: (result: drop.FirstView) => void;
    const firstView = vi.spyOn(drop, 'firstView').mockReturnValue(new Promise(resolve => { arrive = resolve; }));
    const features = vi.fn();
    vi.spyOn(terrain, 'featureTiles').mockReturnValue(features);
    const pending = open(second, {} as drop.Near);
    await expect(waiting).rejects.toMatchObject({ name: 'AbortError' });
    await vi.waitFor(() => expect(start).toHaveBeenCalledOnce());
    expect(firstView.mock.calls[0][4]).toBe(features);
    expect(start.mock.calls[0][5]).toMatchObject({ tier: 'phone', signal: second.signal, features });
    second.abort();
    expect(await open(last)).toBe(engine);
    arrive({ lat: 0, lon: 0, heading: 90 });
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    expect(engine.view).toBe(view);
    expect(request).toHaveBeenCalledOnce();
    expect(trailViewOpen()).toBe(true);
    last.abort();
    expect(trailViewOpen()).toBe(false);
});

it('waits through a long compile, then for a frame with the final ground under the eye', async () => {
    vi.useFakeTimers();
    try {
        const wait = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms));
        const stats = vi.fn(() => ({ drawn: 1 })), eyeReady = vi.fn(() => wait(3000));
        const engine = { passesReady: wait(61_000), stats, eyeReady } as unknown as TrailView;
        const finished = vi.fn();
        const result = viewSettled(engine, new AbortController().signal).then(finished);
        await vi.advanceTimersByTimeAsync(60_000);
        expect(stats).not.toHaveBeenCalled();
        await vi.advanceTimersByTimeAsync(3000);
        expect(eyeReady).toHaveBeenCalledOnce();
        expect(finished).not.toHaveBeenCalled();
        await vi.advanceTimersByTimeAsync(1000);
        await result;
        expect(finished).toHaveBeenCalledWith(true);
    } finally {
        vi.useRealTimers();
    }
});

it('stops waiting for passes on close and reports a failed attach', async () => {
    const engine = { passesReady: new Promise(() => {}) } as TrailView;
    const closed = new AbortController(), result = viewSettled(engine, closed.signal);
    closed.abort();
    expect(await result).toBe(false);
    const failed = { passesReady: Promise.reject(new Error('attach failed')) } as unknown as TrailView;
    await expect(viewSettled(failed, new AbortController().signal)).rejects.toThrow('attach failed');
});

it('still gives up on missing terrain after the passes attach', async () => {
    vi.useFakeTimers();
    try {
        const engine = { passesReady: Promise.resolve(), stats: () => ({ drawn: 0, failed: 0 }) } as unknown as TrailView;
        const result = viewSettled(engine, new AbortController().signal);
        await vi.advanceTimersByTimeAsync(31_000);
        expect(await result).toBe(false);
    } finally {
        vi.useRealTimers();
    }
});
