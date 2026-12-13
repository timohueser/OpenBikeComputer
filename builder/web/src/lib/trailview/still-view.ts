import type { PlannerConfig } from '../planner/config';
import { worldPixel } from '../planner/layers/mercator';
import { clock, instantAt, solarPosition, solarTerms } from '../planner/solar';
import { MAX_ALTITUDE, NEAR, VFOV } from './frame/camera';
import { CURVATURE, frameAt } from './frame/frame';
import { terrainPixels } from './stream/exact-pixels';
import { heightOf } from './stream/heights';
import { releaseTiles } from './stream/terrain';
import { TIME_ZONE, type View } from './view';

const RAD = Math.PI / 180;
/** The headings that the search tests, and how near the sun's bearing no view looks: into the sun, lakes turn white and the haze grows. */
const HEADING_STEP = 30, SUN_DEG = 60;
/** The tilts that the search tests, from the flattest to the steepest; it halves their range down to TILT_STEP. */
const STEEP = -89, TILT_STEP = 2;
/** The share of the points of the lines that a view must show. */
const SHOWN = 0.9;
/** The outer limits of the line, in half widths and half heights from the centre. */
const FILL = 0.85;
/** The points of the lines that the search tests, shared by their lengths: 200 resolve the shown share to 0.5 %. A line gets at least LEAST_POINTS, so many lines get more. */
const POINTS = 200, LEAST_POINTS = 3;
/** Only terrain hides the line in a still. Lift the sample just above its own ground. */
const POINT_M = 1;
/** The line of sight leaves out this many cells at the point: they hold the point's own ground. */
const OWN_CELLS = 2;
/** A route less than this many metres across has no view: the frame would hold it with the eye on it. */
const LEAST_M = 10;
/** The grid reaches this share of the route's box beyond it on each side: the eye of a low tilt stands outside the route. */
const PAD = 0.8;
/** Terrain tiles of the tile service: their pixels, the deepest zoom, and the most tiles that the search loads. */
const TILE = 512, DEEPEST = 12, MAX_TILES = 4;

/** Heights in metres above sea level, NaN where none is known: cell (i, j) is the Web Mercator pixel (x0 + i, y0 + j) of a world `size` pixels wide. */
export interface HeightGrid { size: number; x0: number; y0: number; width: number; height: number; heights: Float32Array }

/** A fly view without its time and weather. */
export type Camera = Pick<View, 'lat' | 'lon' | 'heading' | 'pitch' | 'mode' | 'height'>;

const separation = (a: number, b: number) => Math.abs(((a - b) % 360 + 540) % 360 - 180);

/** Sun behind the camera hides the shadows that give a ridge its shape. Keep the
 * framing and try the afternoon only when it lights the slope from the side. */
export function routeLight(view: View): View {
    if (view.time !== '10:00' && view.time !== '10:00:00') return view;
    const sun = (minutes: number) => solarPosition([view.lon, view.lat], solarTerms(instantAt(view.date, minutes, TIME_ZONE)));
    if (separation(view.heading, sun(10 * 60).bearing / RAD) < 150) return view;
    const afternoon = 15 * 60 + 30, { bearing, altitude } = sun(afternoon);
    // Low winter light can put the whole valley in shadow.
    return altitude > 15 * RAD && Math.abs(separation(view.heading, bearing / RAD) - 90) <= 30 ? { ...view, time: clock(afternoon) } : view;
}

type Vec = [number, number, number];
interface Axes { forward: Vec; right: Vec; up: Vec }
interface Candidate { eye: Vec; distance: number; heading: number; pitch: number; axes: Axes }

/**
 * The cover view of lines of [lon, lat] points for an image of `width` × `height` pixels, with the sun
 * at bearing `sun` in degrees: for each heading every HEADING_STEP that does not look within SUN_DEG of
 * the sun, find the lowest tilt that shows SHOWN of the sampled points. Favour a long line on screen
 * and, on a local route, a low view with room for the landscape above the line.
 * The search works in metres about the centre of the lines, with the curvature of the Earth taken off, as
 * the engine draws it. A line of fewer than two points is left out. Undefined when the lines are less than
 * LEAST_M across, when no view fits, or when the eye must be higher than MAX_ALTITUDE.
 */
export function chooseView(lines: readonly (readonly [number, number][])[], grid: HeightGrid, { width, height, sun }: { width: number; height: number; sun: number }): Camera | undefined {
    const drawn = lines.filter(line => line.length > 1);
    if (!drawn.length) return undefined;
    const tanV = Math.tan(VFOV / 2 * RAD), tanH = tanV * width / height;
    const box = boxOf(drawn), frame = frameAt((box[0] + box[2]) / 2, (box[1] + box[3]) / 2);
    const drop = (east: number, north: number) => CURVATURE * (east * east + north * north);
    const cellOf = (lon: number, lat: number) => {
        const [x, y] = worldPixel([lon, lat], grid.size);
        return [x - grid.x0, y - grid.y0];
    };
    const groundAt = (x: number, y: number) => {
        const i = Math.floor(x), j = Math.floor(y);
        return i >= 0 && j >= 0 && i < grid.width && j < grid.height ? grid.heights[j * grid.width + i] : NaN;
    };
    const counts = pointCounts(drawn);
    // `first` starts a line: the drawn length leaves out the step to it.
    const points = drawn.flatMap((line, k) => resample(line, counts[k]).map(([lon, lat], i) => {
        const [east, north] = frame.local(lon, lat), [x, y] = cellOf(lon, lat);
        return { at: [east, north, groundAt(x, y) + POINT_M - drop(east, north)] as Vec, x, y, first: !i, end: i === counts[k] - 1 };
    }));
    if (points.some(({ at }) => Number.isNaN(at[2]))) return undefined;
    const across = (axis: 0 | 1) => Math.max(...points.map(({ at }) => at[axis])) - Math.min(...points.map(({ at }) => at[axis]));
    const span = Math.max(across(0), across(1));
    if (span < LEAST_M) return undefined;

    // A small loop leaves an extra fifth of the picture above it. At 30 km across the
    // terrain has little relief at card size, so give the whole frame to the route.
    const local = Math.max(0, 1 - span / 30_000);
    const headroom = 0.4 * local;
    const flatPitch = -Math.round(26 - 10 * local);
    const allowed = points.length - Math.ceil(SHOWN * points.length);

    /** Whether the terrain hides at most `allowed` samples from `eye`. */
    const shows = (eye: Vec) => {
        const [ex, ey] = cellOf(...frame.lonLat(eye[0], eye[1]));
        let hidden = 0;
        for (const { at, x, y, first, end } of points) {
            const dx = x - ex, dy = y - ey, steps = Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)));
            for (let s = 1; s < steps - OWN_CELLS; s++) {
                const t = s / steps, east = eye[0] + t * (at[0] - eye[0]), north = eye[1] + t * (at[1] - eye[1]);
                if (groundAt(ex + t * dx, ey + t * dy) - drop(east, north) > eye[2] + t * (at[2] - eye[2])) {
                    // A hidden endpoint loses the start marker or the destination.
                    if (first || end || ++hidden > allowed) return false;
                    break;
                }
            }
        }
        return true;
    };
    /** Each point on the screen, from −1 to 1 across the frame; Infinity behind the eye. */
    const project = (eye: Vec, { forward, right, up }: Axes) => points.map(({ at }) => {
        const v: Vec = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]], z = dot(v, forward);
        return z > 0 ? [dot(v, right) / z / tanH, dot(v, up) / z / tanV] : [Infinity, Infinity];
    });
    /** The nearest eye on the line of sight through `aim` that holds every point inside the margins. */
    const fit = (aim: Vec, { forward, right, up }: Axes) => {
        // Moving the eye back adds the same depth to every point without changing its lateral offsets.
        let distance = 0;
        for (const { at } of points) {
            const v: Vec = [at[0] - aim[0], at[1] - aim[1], at[2] - aim[2]];
            const x = dot(v, right) / tanH, y = dot(v, up) / tanV;
            const depth = Math.max(NEAR, Math.abs(x) / FILL, -y / FILL, y / (FILL - headroom));
            distance = Math.max(distance, depth - dot(v, forward));
        }
        const eye = aim.map((a, i) => a - forward[i] * distance) as Vec;
        return { eye, distance };
    };
    const base = points.reduce((sum, { at }) => sum + at[2], 0) / points.length;
    /** The view at a heading and a tilt: the aim moves until the route's extent on the screen is centred. */
    const view = (heading: number, pitch: number): Candidate => {
        const axes = axesOf(heading, pitch);
        let aim: Vec = [0, 0, base], fitted = fit(aim, axes);
        for (let pass = 0; pass < 3; pass++) {
            const screen = project(fitted.eye, axes), xs = screen.map(p => p[0]), ys = screen.map(p => p[1]);
            const cx = (Math.min(...xs) + Math.max(...xs)) / 2, cy = (Math.min(...ys) + Math.max(...ys) + headroom) / 2;
            aim = aim.map((a, j) => a + fitted.distance * (cx * tanH * axes.right[j] + cy * tanV * axes.up[j])) as Vec;
            fitted = fit(aim, axes);
        }
        return { ...fitted, heading, pitch, axes };
    };
    /** The length of the lines on the screen in pixels. */
    const length = ({ eye, axes }: Candidate) => {
        const screen = project(eye, axes);
        let sum = 0;
        for (let i = 1; i < screen.length; i++) if (!points[i].first) sum += Math.hypot((screen[i][0] - screen[i - 1][0]) * width, (screen[i][1] - screen[i - 1][1]) * height) / 2;
        return sum;
    };
    /** Heights in the search lie on the plane about the centre: the eye's altitude adds the drop back. */
    const altitude = ({ eye }: Candidate) => eye[2] + drop(eye[0], eye[1]);

    let best: { candidate: Candidate; score: number } | undefined;
    for (let heading = 0; heading < 360; heading += HEADING_STEP) {
        if (separation(heading, sun) < SUN_DEG) continue;
        // The shown share grows as the tilt steepens.
        let lowest: Candidate | undefined = view(heading, flatPitch);
        if (!shows(lowest.eye)) {
            lowest = view(heading, STEEP);
            if (!shows(lowest.eye)) continue;
            for (let flat = flatPitch, steep = STEEP; flat - steep > TILT_STEP;) {
                const tilt = Math.round((flat + steep) / 2), candidate = view(heading, tilt);
                if (shows(candidate.eye)) [steep, lowest] = [tilt, candidate];
                else flat = tilt;
            }
        }
        if (altitude(lowest) > MAX_ALTITUDE) continue;
        // On a small loop a view 16° steeper must draw twice as much line to win.
        const score = length(lowest) * 2 ** ((lowest.pitch - flatPitch) * local / 16);
        if (!best || score > best.score) best = { candidate: lowest, score };
    }
    if (!best) return undefined;
    const { eye, heading, pitch } = best.candidate, [lon, lat] = frame.lonLat(eye[0], eye[1]);
    // A view's heading is from true north at the eye; the frame's north turns from it away from the centre.
    const [east, north] = frame.local(lon, lat + 1e-4), convergence = Math.atan2(east - eye[0], north - eye[1]) / RAD;
    return { lat, lon, heading: ((heading - convergence) % 360 + 360) % 360, pitch, mode: 'fly', height: altitude(best.candidate) };
}

/**
 * The cover view of lines of [lon, lat] points (`chooseView`) from the terrain tiles of the release, lit
 * by the sun at the date and the time of the view. A line with a point outside the bounds of the release
 * is left out. The grid comes from the deepest zoom at which the box of the lines, with PAD of its size
 * beyond it on each side, needs at most MAX_TILES tiles. Undefined when no line is left, or when no view fits.
 */
export async function coverView(lines: readonly (readonly [number, number][])[], config: PlannerConfig, { width, height, date, time, weather }: { width: number; height: number } & Pick<View, 'date' | 'time' | 'weather'>): Promise<View | undefined> {
    const [west, south, east, north] = config.bounds;
    const inside = lines.filter(line => line.length && line.every(([lon, lat]) => lon >= west && lon <= east && lat >= south && lat <= north));
    if (!inside.length) return undefined;
    const box = boxOf(inside), centre: [number, number] = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2];
    // The pad is a share of the longer side, in degrees of latitude: a long thin route leaves its eye room to the side.
    const pad = PAD * Math.max((box[2] - box[0]) * Math.cos(centre[1] * RAD), box[3] - box[1]), padLon = pad / Math.cos(centre[1] * RAD);
    const tilesAt = (z: number) => {
        const [x0, y0] = worldPixel([box[0] - padLon, box[3] + pad], 2 ** z).map(Math.floor), [x1, y1] = worldPixel([box[2] + padLon, box[1] - pad], 2 ** z).map(Math.floor);
        return { z, x0, y0, columns: x1 - x0 + 1, rows: y1 - y0 + 1 };
    };
    let tiles = tilesAt(DEEPEST);
    while (tiles.z > 0 && tiles.columns * tiles.rows > MAX_TILES) tiles = tilesAt(tiles.z - 1);
    const grid = await heightGrid(config, tiles);
    const minutes = time.split(':').map(Number).reduce((sum, part, i) => sum + part * [60, 1, 1 / 60][i], 0);
    let instant: number;
    try {
        instant = instantAt(date, minutes, TIME_ZONE);
    } catch {
        // The clock skips this time when it changes to summer time.
        instant = instantAt(date, minutes + 60, TIME_ZONE);
    }
    const sun = solarPosition(centre, solarTerms(instant)).bearing / RAD;
    const camera = chooseView(inside, grid, { width, height, sun });
    return camera && { ...camera, date, time, weather, debug: 'off', plan: 'off' };
}

/** The heights of a rectangle of tiles at zoom `z`, decoded into one grid. */
async function heightGrid(config: PlannerConfig, { z, x0, y0, columns, rows }: { z: number; x0: number; y0: number; columns: number; rows: number }): Promise<HeightGrid> {
    const width = columns * TILE, height = rows * TILE, heights = new Float32Array(width * height).fill(NaN), fetch = releaseTiles(config);
    await Promise.all(Array.from({ length: columns * rows }, async (_, k) => {
        const column = k % columns, row = Math.floor(k / columns), body = await fetch(z, x0 + column, y0 + row);
        if (!body) return;
        const { data, size: side } = await terrainPixels(body);
        if (side !== TILE) throw new Error(`A terrain tile has ${side} px, not ${TILE}.`);
        for (let j = 0; j < TILE; j++) for (let i = 0; i < TILE; i++) heights[(row * TILE + j) * width + column * TILE + i] = heightOf(data, 4 * (j * TILE + i));
    }));
    return { size: TILE * 2 ** z, x0: x0 * TILE, y0: y0 * TILE, width, height, heights };
}

/** The box of the points of the lines: west, south, east, north. */
function boxOf(lines: readonly (readonly [number, number][])[]): [number, number, number, number] {
    let [west, south, east, north] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const line of lines) for (const [lon, lat] of line) {
        west = Math.min(west, lon);
        south = Math.min(south, lat);
        east = Math.max(east, lon);
        north = Math.max(north, lat);
    }
    return [west, south, east, north];
}

/** The sample points of each line that the search tests: its share of POINTS by its length, and at least LEAST_POINTS. */
export function pointCounts(lines: readonly (readonly [number, number][])[]): number[] {
    const lengths = lines.map(line => distances(line).at(-1)!), total = lengths.reduce((sum, length) => sum + length, 0);
    return lengths.map(length => Math.max(LEAST_POINTS, Math.round(POINTS * length / total || 0)));
}

/** The distance of each point from the start of the line, in degrees of latitude. */
function distances(line: readonly [number, number][]): number[] {
    const along = [0];
    for (let i = 1; i < line.length; i++) along.push(along[i - 1] + Math.hypot((line[i][0] - line[i - 1][0]) * Math.cos(line[i][1] * RAD), line[i][1] - line[i - 1][1]));
    return along;
}

/** `count` points at even distances along the line. */
function resample(line: readonly [number, number][], count: number): [number, number][] {
    const along = distances(line), out: [number, number][] = [];
    for (let s = 0, i = 0; s < count; s++) {
        const t = along.at(-1)! * s / (count - 1);
        while (i < line.length - 2 && along[i + 1] < t) i++;
        const f = along[i + 1] > along[i] ? (t - along[i]) / (along[i + 1] - along[i]) : 0;
        out.push([line[i][0] + f * (line[i + 1][0] - line[i][0]), line[i][1] + f * (line[i + 1][1] - line[i][1])]);
    }
    return out;
}

const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** The camera's axes, as `viewProjection` of frame/camera.ts makes them. */
function axesOf(heading: number, pitch: number): Axes {
    const h = heading * RAD, p = pitch * RAD;
    return {
        forward: [Math.sin(h) * Math.cos(p), Math.cos(h) * Math.cos(p), Math.sin(p)],
        right: [Math.cos(h), -Math.sin(h), 0],
        up: [-Math.sin(h) * Math.sin(p), -Math.cos(h) * Math.sin(p), Math.cos(p)],
    };
}
