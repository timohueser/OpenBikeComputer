// TrailView in the iPhone app, which packs this page (tools/build-trailview-ios.sh) and draws its own keys over it. The app
// sets `opening` before the page runs, gets the messages of `tell`, and calls the functions of `trailView`.
import '../../../docs/assets/theme.css';
import { mount, unmount } from 'svelte';
import TrailViewCover from './components/planner/TrailViewCover.svelte';
import { plannerConfig } from './lib/planner/config';
import type { Coordinate } from './lib/planner/geo';
import { activeRelease, pageRelease } from './lib/planner/release';
import { hasTrailView } from './lib/planner/trailview';
import { daylight } from './lib/planner/solar';
import { routeView } from './lib/planner/trailview-first';
import { coverView, landmarkNames, startTrailView, viewSettled } from './lib/planner/trailview-start';
import type { TrailView } from './lib/trailview/engine';
import { WALK_EYE } from './lib/trailview/frame/camera';
import type { Overlays } from './lib/trailview/names';
import { defaultView, TIME_ZONE, type View } from './lib/trailview/view';

type Light = Pick<View, 'date' | 'time' | 'weather'>;

interface Opening {
    /** The route or the ride; it can be empty. */
    line: Coordinate[];
    /** The place on the map where the rider wants to stand, and the metres of a point of the screen there. Without it, the view shows the whole line. */
    at?: Coordinate;
    metresPerPx?: number;
    /** YYYY-MM-DD, in place of today. */
    date?: string;
}

/** `broken` is a failure that a new start can mend. `daylight` holds the minutes of sunrise and sunset. */
type Message = { ready: Light } | { failed: string } | { broken: string } | { heading: number } | { credits: string[] } | { daylight: [number, number] | null };

const page = window as unknown as {
    opening: Opening;
    trailView: unknown;
    webkit?: { messageHandlers: { trailView: { postMessage(message: Message): void } } };
};
const tell = (message: Message) => page.webkit?.messageHandlers.trailView.postMessage(message);
/** A failure that the rider can read. */
class Refusal extends Error {}

const canvas = document.querySelector('canvas')!;
let cover = mount(TrailViewCover, { target: document.body });

/** The wait for the first picture: after a failed load, and without one. A first start can hold the GPU for minutes, also after its pipelines are in. */
const LOST_MS = 30_000, SILENT_MS = 300_000;

/** Uncovers the view once it shows the land about the eye. */
async function uncover(engine: TrailView, signal: AbortSignal): Promise<void> {
    const began = performance.now();
    while (!await viewSettled(engine, signal)) {
        if (performance.now() - began > (engine.stats().failed ? LOST_MS : SILENT_MS)) throw new Refusal('TrailView could not load this place. Try again with a better connection.');
    }
    await cover.swing(engine.view.heading);
    const { date, time, weather, heading } = engine.view;
    tell({ heading });
    tellDaylight(engine.view);
    tell({ ready: { date, time, weather } });
}

const tellDaylight = ({ lon, lat, date }: View) => tell({ daylight: daylight([lon, lat], date, TIME_ZONE) });

async function open({ line, at, metresPerPx = 1, date }: Opening): Promise<void> {
    const abort = new AbortController(), { signal } = abort;
    const config = plannerConfig(await activeRelease());
    pageRelease(config.id);
    if (!hasTrailView(config)) throw new Refusal('TrailView needs a newer version of iOS.');
    const [west, south, east, north] = config.bounds, outside = 'TrailView does not reach this place yet.';
    if (at && !(at[0] > west && at[0] < east && at[1] > south && at[1] < north)) throw new Refusal(outside);

    const start = { ...defaultView(at ? [...at, ...at] : config.bounds), ...(date && { date }) };
    const { clientWidth: width, clientHeight: height } = canvas;
    const view = at ? start : await coverView([line], config, { ...start, width, height });
    if (!view) throw new Refusal(outside);

    const near = at && { metresPerPx, route: line, overlay: { colours: { day: [], grade: [] }, nights: [], profile: [] } };
    const names = landmarkNames(canvas, config, signal);
    const engine = await startTrailView(canvas, config, view, near, signal, { ...names.controls, onCompile: cover.compiling, onCompiled: cover.compiled });
    if (!engine) throw new Refusal('TrailView cannot use the graphics of this iPhone.');
    names.start(engine);
    names.set({ peaks: 'rest', towns: true, poi: false });

    const colour = getComputedStyle(document.documentElement).getPropertyValue('--route').trim(), colours = line.slice(1).map(() => colour);
    const route = (shown: boolean) => engine.showRoutes(shown && line.length > 1 ? [{ line, colours }] : []);
    route(true);
    let told: number | undefined;
    engine.onView = view => {
        names.moved();
        const heading = Math.round(view.heading);
        if (heading !== told) tell({ heading: told = heading });
    };
    engine.onAttribution = () => tell({ credits: [...new Set([config.attribution, config.landcover_attribution ?? '', config.terrain_attribution, ...engine.attribution].filter(Boolean))] });
    engine.onAttribution();

    page.trailView = {
        route,
        light: (light: Light) => {
            const { date } = engine.view;
            engine.view = { ...engine.view, ...light };
            if (light.date !== date) tellDaylight(engine.view);
        },
        labels: (labels: Overlays) => names.set(labels),
        /** The stick to the right and ahead, and the lever up, each from -1 to 1. */
        push: (to: [number, number, number]) => engine.fingers?.push(to),
        north: () => { engine.view = { ...engine.view, heading: 0 }; },
        /** A mark on the line, or none. */
        mark: (at: Coordinate | null) => engine.showMarker(at, colour),
        /** Stands on the line at `at` and looks along it. */
        stand: async (at: Coordinate) => {
            const next = routeView(line, at, 50);
            if (!next) return;
            await unmount(cover);
            cover = mount(TrailViewCover, { target: document.body });
            engine.showMarker(null);
            engine.view = { ...engine.view, ...next, mode: 'walk', height: WALK_EYE, pitch: 0 };
            await uncover(engine, signal).catch(refuse);
        },
    };
    await uncover(engine, signal);
}

function refuse(error: unknown): void {
    console.error('TrailView:', error);
    tell(error instanceof Refusal ? { failed: error.message } : { broken: 'TrailView could not start.' });
}

open(page.opening).catch(refuse);
