// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import type { Pointer } from '../../lib/trailview/frame/controls';
import { defaultView } from '../../lib/trailview/view';
import TrailViewWindow from './TrailViewWindow.svelte';
import TrailViewCover, { caught } from './TrailViewCover.svelte';

const engine = {
    view: defaultView([8.3, 47, 8.31, 47.01]), attribution: [] as string[],
    showRoutes: vi.fn(), showPins: vi.fn(), showMarker: vi.fn(), boldRoute: vi.fn(), routeAt: vi.fn(), destroy: vi.fn(),
};
let pointer: Pointer = {};
// Whether the view stays unsettled until the window closes or `settle` runs.
let waiting = false;
let settle: (() => void) | undefined;
vi.mock('../../lib/planner/trailview', async original => ({
    ...await original<typeof import('../../lib/planner/trailview')>(),
    loadTrailView: async () => ({
        landmarkNames: () => ({ controls: {}, start() {}, set() {} }),
        startTrailView: async (...args: unknown[]) => {
            pointer = args[5] as Pointer;
            return engine;
        },
        viewSettled: (_engine: unknown, signal: AbortSignal) => waiting
            ? new Promise(resolve => {
                signal.addEventListener('abort', () => resolve(false));
                settle = () => resolve(true);
            })
            : Promise.resolve(true),
    }),
}));

// The small map needs WebGL, which happy-dom lacks.
vi.mock('./TrailViewMiniMap.svelte', () => ({ default: () => {} }));

// An animation ends at once here; happy-dom plays it in real time.
Element.prototype.animate = () => ({ finished: Promise.resolve(), cancel() {}, pause() {} }) as unknown as Animation;

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    shown = undefined;
    localStorage.removeItem('trailview-shaders');
    document.body.replaceChildren();
});

it('selects the route under a click, clears the selection with a click beside the routes, and makes the selected route bold when the pointer leaves the view', async () => {
    const line: [number, number][] = [[8.3, 47], [8.31, 47.01]];
    const onselect = vi.fn();
    shown = mount(TrailViewWindow, { target: document.body, props: {
        routes: [{ id: 'a', line, colour: '#cc2a93' }, { id: 'b', line, colour: '#1f5fd6' }], view: engine.view,
        selected: 'a', onselect, origin: [0, 0], onClose: () => {},
    } });
    await vi.waitFor(() => expect(engine.showRoutes).toHaveBeenCalledOnce());

    engine.routeAt.mockReturnValue(2);
    pointer.onclick!(10, 10);
    expect(onselect).toHaveBeenCalledWith('b');
    // A click where no route is clears the selection, as a click on the empty map does.
    engine.routeAt.mockReturnValue(null);
    pointer.onclick!(10, 10);
    expect(onselect).toHaveBeenLastCalledWith(undefined);
    engine.routeAt.mockReturnValue(2);

    pointer.onhover!(10, 10);
    expect(engine.boldRoute).toHaveBeenLastCalledWith(2);
    document.querySelector('canvas')!.dispatchEvent(new Event('pointerleave'));
    flushSync();
    expect(engine.boldRoute).toHaveBeenLastCalledWith(1);
});

it('hides the line independently of its colour and restores the chosen colour', async () => {
    const line: [number, number][] = [[8.3, 47], [8.31, 47.01]];
    const colours = { day: ['#cc2a93'], grade: ['#e0662a'] };
    const profile = [{ progress: 0, height: 400 }, { progress: 1, height: 500 }];
    shown = mount(TrailViewWindow, { target: document.body, props: {
        at: line[0], near: { route: line, metresPerPx: 1, overlay: { colours, profile, nights: [] } }, origin: [0, 0], onClose: () => {},
    } });
    const check = () => document.querySelector<HTMLButtonElement>('.profile button[aria-pressed]')!;
    await vi.waitFor(() => expect(check()).toBeTruthy());
    document.querySelectorAll<HTMLButtonElement>('[aria-label="Route colour"] [role=radio]')[1].click();
    flushSync();
    expect(engine.showRoutes).toHaveBeenLastCalledWith([{ line, colours: colours.grade }]);
    check().click();
    flushSync();
    expect(engine.showRoutes).toHaveBeenLastCalledWith([]);
    expect(document.querySelector('[aria-label="Elevation profile of the route"]')).not.toBeNull();
    check().click();
    flushSync();
    expect(engine.showRoutes).toHaveBeenLastCalledWith([{ line, colours: colours.grade }]);
});

it('names the direction of the view once it has settled', async () => {
    localStorage.setItem('trailview-shaders', import.meta.env.VITE_TRAILVIEW_SHADERS);
    engine.view = { ...engine.view, heading: 150 };
    shown = mount(TrailViewWindow, { target: document.body, props: { routes: [], view: engine.view, origin: [0, 0], onClose: () => {} } });
    const caption = document.querySelector('[role="status"]')!;
    expect(caption.textContent).toBe('Loading the view');
    await vi.waitFor(() => expect(caption.textContent).toBe('Looking south-east'));
});

it('stops the needle when the window closes while the view loads', async () => {
    waiting = true;
    let spin: { cancel: () => void } | undefined;
    const animate = vi.spyOn(Element.prototype, 'animate').mockImplementation(function (this: Element) {
        const animation = { finished: new Promise(() => {}), cancel: vi.fn(), pause() {}, currentTime: 0 };
        if (this.classList.contains('needle')) spin = animation;
        return animation as unknown as Animation;
    });
    engine.showRoutes.mockClear();
    const trailView = mount(TrailViewWindow, { target: document.body, props: { routes: [], view: engine.view, origin: [0, 0], onClose: () => {} } });
    await vi.waitFor(() => expect(engine.showRoutes).toHaveBeenCalled());
    unmount(trailView);
    expect(spin!.cancel).toHaveBeenCalled();
    animate.mockRestore();
    waiting = false;
});

it('takes the cover away when the rider asks for less motion while the view loads', async () => {
    waiting = true;
    settle = undefined;
    let reduced = false;
    const media = vi.spyOn(window, 'matchMedia').mockImplementation(() => ({ matches: reduced }) as MediaQueryList);
    // As in a browser, an animation that is cancelled never finishes.
    const animate = vi.spyOn(Element.prototype, 'animate').mockImplementation(() =>
        ({ finished: new Promise(() => {}), cancel() {}, pause() {}, currentTime: 500 }) as unknown as Animation);
    shown = mount(TrailViewWindow, { target: document.body, props: { routes: [], view: engine.view, origin: [0, 0], onClose: () => {} } });
    await vi.waitFor(() => expect(settle).toBeDefined());
    reduced = true;
    settle!();
    await vi.waitFor(() => expect(document.querySelector('.cover')!.classList).toContain('gone'));
    animate.mockRestore();
    media.mockRestore();
    waiting = false;
});

it('runs the needle from where it is on to the heading, a quarter turn at least, and brings it to rest there', () => {
    for (const [from, heading] of [[0, 0], [0, 89], [0, 90], [200, 150], [359, 0], [30, 300]]) {
        const { run, duration, angle } = caught(from, heading);
        const travel = angle(run) - from;
        expect(angle(0)).toBe(from);
        expect(travel).toBeGreaterThanOrEqual(90);
        expect(travel).toBeLessThan(450);
        expect(((angle(run) - heading) % 360 + 360) % 360).toBeCloseTo(0);
        expect(angle(duration)).toBeCloseTo(angle(run));
    }
});

it('shows setup immediately on first open and after shader changes, until a view settles', async () => {
    shown = mount(TrailViewCover, { target: document.body });
    expect(document.querySelector('.cover.setup')).toBeTruthy();
    const progress = document.querySelector('[role=progressbar]')!;
    expect(progress.getAttribute('aria-valuenow')).toBe('0');
    shown.compiled(0.25);
    flushSync();
    expect(progress.getAttribute('aria-valuenow')).toBe('25');
    await unmount(shown);
    expect(localStorage.getItem('trailview-shaders')).toBeNull();

    localStorage.setItem('trailview-shaders', 'previous');
    const cover = mount(TrailViewCover, { target: document.body });
    shown = cover;
    expect(document.querySelector('[role=status]')!.textContent).toContain('Setting up TrailView');
    flushSync();
    await cover.swing(270);
    await unmount(cover);

    shown = mount(TrailViewCover, { target: document.body });
    expect(document.querySelector('[role=status]')!.textContent).toBe('Loading the view');
});

it('returns to setup for a slow batch, keeps it until the view settles and hands off to the heading', async () => {
    localStorage.setItem('trailview-shaders', import.meta.env.VITE_TRAILVIEW_SHADERS);
    vi.useFakeTimers();
    const media = vi.spyOn(window, 'matchMedia').mockImplementation(() => ({ matches: true }) as MediaQueryList);
    const cover = mount(TrailViewCover, { target: document.body });
    try {
        const status = document.querySelector('[role=status]')!;
        cover.compiling(Promise.resolve());
        await vi.advanceTimersByTimeAsync(1500);
        expect(status.textContent).toBe('Loading the view');
        cover.compiling(new Promise(resolve => setTimeout(resolve, 1500)));
        await vi.advanceTimersByTimeAsync(999);
        expect(status.textContent).toBe('Loading the view');
        await vi.advanceTimersByTimeAsync(1);
        expect(status.textContent).toContain('Setting up TrailView');
        await vi.advanceTimersByTimeAsync(2000);
        expect(status.textContent).toContain('Later visits are faster.');
        const swing = cover.swing(270);
        await vi.advanceTimersByTimeAsync(150);
        await swing;
        expect(status.textContent).toBe('Looking west');
        expect(document.querySelector<HTMLElement>('.needle')!.style.transform).toBe('rotate(270deg)');
    } finally {
        unmount(cover);
        media.mockRestore();
        vi.useRealTimers();
    }
});
