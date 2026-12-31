import '../../../docs/assets/theme.css';
import { mount, unmount } from 'svelte';
import TrailViewCover from './components/planner/TrailViewCover.svelte';
import { viewSettled } from './lib/planner/trailview-start';
import { plannerConfig, type PlannerConfig } from './lib/planner/config';
import { activeRelease, pageRelease } from './lib/planner/release';
import { TrailView } from './lib/trailview/engine';
import { Gpu } from './lib/trailview/gpu/device';
import { hud } from './lib/trailview/hud';
import { landmarkNames } from './lib/trailview/names';
import { motionOf } from './lib/trailview/motion';
import { preload } from './lib/trailview/plan/bridge';
import { scaleOf } from './lib/trailview/resolve/targets';
import { canRenderStills } from './lib/trailview/gpu/adapter';
import { still, type StillJob } from './lib/trailview/still';
import { coverView } from './lib/trailview/still-view';
import { BUDGETS } from './lib/trailview/budget';
import { defaultView, finestOf, formatView, parseView, tierOf } from './lib/trailview/view';

/** The address follows the view at most this often. */
const ADDRESS_MS = 200;
const NO_WEBGPU = 'TrailView needs WebGPU. Open this page in a current version of Chrome, Edge or Safari.';

function notice(text: string): void {
    const message = document.createElement('p');
    message.className = 'notice';
    message.setAttribute('role', 'alert');
    message.textContent = text;
    document.body.replaceChildren(message);
}

/**
 * The release and the device, and the plan's bridge and its workers, which load side by side; undefined
 * after the notice that the browser has no WebGPU. The device rejects when the browser has no adapter.
 */
async function open(): Promise<{ gpu: Promise<Gpu>; release: PlannerConfig } | undefined> {
    if (!navigator.gpu) return void notice(NO_WEBGPU);
    const preview: string | undefined = import.meta.env.VITE_PLANNER_CONFIG;
    const config = (async () => plannerConfig(preview ? JSON.parse(preview) : await activeRelease()))();
    config.catch(() => {});
    // `start` reports a failed load. The pipelines compile at the attach: a compile from the device on would hold the
    // start of the ground's workers, whose WebGL waits for the same GPU process.
    preload(BUDGETS[tierOf(location.search)].planWorkers);
    const gpu = Gpu.request().then(gpu => {
        if (!gpu) throw new Error(NO_WEBGPU);
        return gpu;
    });
    gpu.catch(() => {});
    const release = await config;
    pageRelease(release.id);
    return { gpu, release };
}

/** With `still` in the address, the page starts no engine: a headless script renders stills through `window.trailviewStill`. */
async function stills(): Promise<void> {
    const opened = await open();
    if (!opened) return;
    const { release } = opened, gpu = await opened.gpu;
    // No engine runs before the first still, so no worker waits for this compile.
    TrailView.prepare(gpu).catch(() => {});
    Object.assign(window, {
        trailviewStill: {
            release: release.id,
            view: (search: string) => parseView(search, defaultView(release.bounds)),
            still: (job: StillJob, options?: Parameters<typeof still>[3]) => still(gpu, release, job, options),
            coverView: (line: [number, number][], when: Parameters<typeof coverView>[2]) => coverView([line], release, when),
            canRenderStills,
        },
    });
}

async function main(): Promise<void> {
    const opened = await open();
    if (!opened) return;
    const { gpu, release } = opened;
    const view = parseView(location.search, defaultView(release.bounds));
    const canvas = document.querySelector('canvas')!, names = landmarkNames(canvas, release);
    const panel = document.querySelector<HTMLElement>('#hud')!;
    const cover = mount(TrailViewCover, { target: panel, props: { standalone: true } });
    const abort = new AbortController();
    try {
        const engine = await TrailView.start(canvas, gpu, release, view, scaleOf(location.search), {
            finest: finestOf(location.search), tier: tierOf(location.search), readDepth: true, ...names.controls,
            signal: abort.signal, onCompile: cover.compiling,
        });
        engine.motion = motionOf(location.search);
        connect(engine, panel, names);
        if (!await viewSettled(engine, abort.signal)) throw new Error('TrailView could not load this place. Reload the page to try again.');
        await cover.swing(engine.view.heading);
    } catch (error) {
        abort.abort();
        await unmount(cover);
        throw error;
    }
}

function connect(engine: TrailView, panel: HTMLElement, names: ReturnType<typeof landmarkNames>): void {
    names.start(engine);

    const address = () => `${location.origin}${location.pathname}${formatView(engine.view, location.search)}`;
    let writing: ReturnType<typeof setTimeout> | undefined;
    engine.onView = () => {
        names.moved();
        writing ??= setTimeout(() => {
            writing = undefined;
            history.replaceState(null, '', address());
        }, ADDRESS_MS);
    };
    engine.onView(engine.view);
    // Ctrl+C copies the view as an address, and Ctrl+V shows a pasted address or query string.
    addEventListener('copy', event => {
        if (getSelection()?.toString()) return;
        event.clipboardData?.setData('text/plain', address());
        event.preventDefault();
    });
    addEventListener('paste', event => {
        const text = event.clipboardData?.getData('text/plain').trim();
        if (!text) return;
        engine.view = parseView(text.includes('?') ? text.slice(text.indexOf('?')) : text, engine.view);
        event.preventDefault();
    });
    hud(panel, engine);
    const query = new URLSearchParams(location.search);
    function selector(title: string, key: string, modes: string[], fallback: string) {
        const select = document.createElement('select');
        select.setAttribute('aria-label', title);
        for (const mode of modes) select.add(new Option(title + ': ' + ({ off: 'Off', point: 'Point', rest: 'At rest' })[mode], mode));
        select.value = query.get(key) ?? '';
        if (!select.value) select.value = fallback;
        select.onchange = () => {
            const url = new URL(location.href);
            url.searchParams.set(key, select.value);
            history.replaceState(null, '', url);
            select.blur();
            update();
        };
        panel.append(select);
        return select;
    }
    const peaks = selector('Peaks & passes', 'names', ['off', 'point', 'rest'], 'point');
    const towns = selector('Towns & lakes', 'places', ['off', 'rest'], 'rest');
    const poi = selector('Points of interest', 'poi', ['off', 'point'], 'off');
    function update() {
        names.set({ peaks: peaks.value as 'off' | 'point' | 'rest', towns: towns.value === 'rest', poi: poi.value === 'point' });
    }
    update();
    Object.assign(window, { trailView: engine });
}

(new URLSearchParams(location.search).has('still') ? stills() : main()).catch((error: unknown) => notice(error instanceof Error ? error.message : String(error)));
