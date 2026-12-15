// The entry of the engine's chunk: only `loadTrailView()` imports it.
import { TrailView, type ViewEvents } from '../trailview/engine';
import { BUDGETS, plannerTier } from '../trailview/budget';
import { featureTiles } from '../trailview/stream/terrain';
import { Gpu } from '../trailview/gpu/device';
import { scaleOf } from '../trailview/resolve/targets';
import type { View } from '../trailview/view';
import type { PlannerConfig } from './config';
import { firstView, type Near } from './trailview-first';

export { landmarkNames } from '../trailview/names';
export { coverView } from '../trailview/still-view';

let device: Promise<Gpu | undefined> | undefined;
/**
 * The page's one GPU device. The binoculars ask for it at a press, as a cold device takes over a second and its
 * pipelines more, and later opens use it again. A lost device is asked for again at the next press.
 */
export function requestGpu(): Promise<Gpu | undefined> {
    return device ??= Gpu.request().then(gpu => {
        if (!gpu) return gpu;
        void gpu.device.lost.then(() => { device = undefined; });
        // The first frame's pipelines compile while the rider drags; `start` takes them.
        TrailView.prepare(gpu).catch(() => {});
        return gpu;
    }, (error: unknown) => {
        device = undefined;
        throw error;
    });
}

let windowOpen = false;
const windowListeners = new Set<() => void>();
const setWindowOpen = (open: boolean) => {
    windowOpen = open;
    for (const listener of windowListeners) listener();
};

/** Whether a TrailView window is open: the cover job draws no still then, as two engines would share the GPU. */
export const trailViewOpen = () => windowOpen;

/** Calls `listener` when a TrailView window opens or closes. Returns the function that stops it. */
export function onTrailViewOpen(listener: () => void): () => void {
    windowListeners.add(listener);
    return () => windowListeners.delete(listener);
}

/**
 * The engine on the canvas, or undefined when the browser has no WebGPU adapter. It starts at `view`
 * and, with `near`, moves to the first view of the drop, which loads while the engine compiles. The
 * window is open (`trailViewOpen`) until `closed` aborts. `events` follows compilation and the pointer on the canvas.
 */
export async function startTrailView(canvas: HTMLCanvasElement, config: PlannerConfig, view: View, near: Near | undefined, closed: AbortSignal, events: ViewEvents = {}): Promise<TrailView | undefined> {
    closed.throwIfAborted();
    setWindowOpen(true);
    closed.addEventListener('abort', () => setWindowOpen(false), { once: true });
    const tier = plannerTier(), budget = BUDGETS[tier];
    // The drop and the renderer read the same feature tile. Each gets its own transferable copy.
    const features = near && featureTiles(config, closed, budget.caps.featureBodies);
    // The first view cannot reject: a throw after the start would leave a running engine that no caller holds.
    const first = near && firstView(config, [view.lon, view.lat], near, closed, features).catch((error: unknown) => {
        if (!closed.aborted) console.info('TrailView first view falls back to the drop:', error);
    });
    const gpu = await requestGpu();
    closed.throwIfAborted();
    if (!gpu) return undefined;
    const engine = await TrailView.start(canvas, gpu, config, view, scaleOf(''), { ...events, readDepth: true, tier, signal: closed, features });
    const moved = await first;
    closed.throwIfAborted();
    if (moved) engine.view = { ...engine.view, ...moved };
    return engine;
}

/** The load timeout only counts time after compilation. A terrain frame can precede the roads and houses. */
export async function viewSettled(engine: TrailView, signal: AbortSignal): Promise<boolean> {
    if (signal.aborted) return false;
    const aborted = new Promise<void>(resolve => signal.addEventListener('abort', () => resolve(), { once: true }));
    await Promise.race([engine.passesReady, aborted]);
    const start = performance.now();
    while (!signal.aborted) {
        const { drawn, failed } = engine.stats();
        if (drawn) {
            await Promise.race([engine.eyeReady(), aborted]);
            return !signal.aborted;
        }
        if (performance.now() - start > (failed ? 5_000 : 30_000)) return false;
        await new Promise(resolve => setTimeout(resolve, 200));
    }
    return false;
}
