// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import type { Pointer } from '../../lib/trailview/frame/controls';
import { defaultView } from '../../lib/trailview/view';
import TrailViewWindow from './TrailViewWindow.svelte';

const engine = {
    view: defaultView([8.3, 47, 8.31, 47.01]), attribution: [] as string[],
    showRoutes: vi.fn(), boldRoute: vi.fn(), routeAt: vi.fn(), destroy: vi.fn(),
};
let pointer: Pointer = {};
// Whether the view stays unsettled until the window closes.
let waiting = false;
vi.mock('../../lib/planner/trailview', async original => ({
    ...await original<typeof import('../../lib/planner/trailview')>(),
    loadTrailView: async () => ({
        startTrailView: async (...args: unknown[]) => {
            pointer = args[5] as Pointer;
            return engine;
        },
        viewSettled: (_engine: unknown, signal: AbortSignal) => waiting
            ? new Promise(resolve => signal.addEventListener('abort', () => resolve(false)))
            : Promise.resolve(true),
    }),
}));

// The small map needs WebGL, which happy-dom lacks.
vi.mock('./TrailViewMiniMap.svelte', () => ({ default: () => {} }));

// happy-dom has no Web Animations.
Element.prototype.animate ??= () => ({ finished: Promise.resolve(), cancel() {}, pause() {} }) as unknown as Animation;

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    shown = undefined;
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

it('names the direction of the view once it has settled', async () => {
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
