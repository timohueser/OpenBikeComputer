/** The pairs, the votes and the lines of the Arena page (`src/pages/Arena.svelte`), a page of the dev server alone. */
import { profileHeight, type Profile } from '../trailview/route/profile';
import type { View } from '../trailview/view';
import { cumulative, kmPerDegree, type Coordinate } from './geo';

export const ENGINES = { new: 'Ours', today: 'Ours today', gravel: 'Ours, more gravel', brouter: 'BRouter', valhalla: 'Valhalla' } as const;
export const ACTIVITIES = { hiking: 'Hiking', touring: 'Touring', gravel: 'Gravel', mtb: 'Mountain bike', road: 'Road bike' } as const;
export type Engine = keyof typeof ENGINES;
export type ArenaActivity = keyof typeof ACTIVITIES;
export type Answer = 'a' | 'b' | 'same' | 'bad';

/** A route of one engine: its length in km, its climb and descent in metres, and its points with their heights. */
export interface ArenaRoute { engine: Engine; km: number; up: number; down: number; line: [number, number, number | null][] }
/** `preset` names the route preference that our route took, where it is not the balanced one. */
export interface Pair { id: string; activity: ArenaActivity; preset?: string; from: string; to: string; routes: [ArenaRoute, ArenaRoute] }
export interface Round { round: string; pairs: Pair[] }
export interface Vote {
    round: string; pair: string; activity: ArenaActivity; pick: Answer;
    winner: Engine | 'same' | 'bad';
    engines: Engine[];
    /** The engines of the routes that the page showed as A and as B. */
    shown: Engine[];
    note: string;
}

/** The routes of a pair as A and B: in a random order that is the same at each visit. */
export function shownRoutes(round: string, { id, routes: [first, second] }: Pair): [ArenaRoute, ArenaRoute] {
    let hash = 0x811c9dc5;
    for (const char of `${round}/${id}`) hash = Math.imul(hash ^ char.charCodeAt(0), 0x01000193);
    // The low bits of the hash follow the last characters of the id, so mix the high ones in.
    hash = Math.imul(hash ^ (hash >>> 16), 0x85ebca6b);
    return (hash >>> 31) ? [second, first] : [first, second];
}

export function voteOf(round: string, pair: Pair, pick: Answer, note: string): Vote {
    const shown = shownRoutes(round, pair).map(route => route.engine);
    return {
        round, pair: pair.id, activity: pair.activity, pick, winner: pick === 'a' ? shown[0] : pick === 'b' ? shown[1] : pick,
        engines: pair.routes.map(route => route.engine), shown, note: note.trim(),
    };
}

/** The last vote on each pair of a round, by the id of the pair. */
export const lastVotes = (votes: Vote[], round: string): Map<string, Vote> =>
    new Map(votes.filter(vote => vote.round === round).map(vote => [vote.pair, vote]));

/** How often each of two engines won against the other in one activity. */
export interface Tally { activity: ArenaActivity; engines: Engine[]; wins: number[]; same: number; bad: number }

export function tallies(votes: Iterable<Vote>): Tally[] {
    const found = new Map<string, Tally>(), order = Object.keys(ENGINES), activities = Object.keys(ACTIVITIES);
    for (const { activity, engines: both, winner } of votes) {
        const engines = [...both].sort((a, b) => order.indexOf(a) - order.indexOf(b)), key = `${activity} ${engines.join(' ')}`;
        const tally = found.get(key) ?? { activity, engines, wins: [0, 0], same: 0, bad: 0 };
        found.set(key, tally);
        if (winner === 'same' || winner === 'bad') tally[winner]++;
        else tally.wins[engines.indexOf(winner)]++;
    }
    return [...found.values()].sort((a, b) => activities.indexOf(a.activity) - activities.indexOf(b.activity));
}

/** A line with a point at least each STEP_KM, `at` km along it. `shared` is the place in km along A where the other line
 * is within SHARED_KM of the point, or null where the line goes alone. */
export interface Trace { line: Coordinate[]; at: number[]; shared: (number | null)[] }
const STEP_KM = 0.01, SHARED_KM = 0.012;

function dense(route: ArenaRoute): Trace {
    const points = route.line.map(([lon, lat]): Coordinate => [lon, lat]), along = cumulative(points);
    const line = [points[0]], at = [0];
    for (let i = 1; i < points.length; i++) {
        const [a, b] = [points[i - 1], points[i]], steps = Math.ceil((along[i] - along[i - 1]) / STEP_KM);
        for (let s = 1; s <= steps; s++) {
            const t = s / steps;
            line.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            at.push(along[i - 1] + (along[i] - along[i - 1]) * t);
        }
    }
    return { line, at, shared: [] };
}

/** The lines of A and B with the stretches that they share. */
export function trace(routes: readonly ArenaRoute[]): [Trace, Trace] {
    const [a, b] = routes.map(dense), kx = kmPerDegree * Math.cos(a.line[0][1] * Math.PI / 180);
    const flat = ([lon, lat]: Coordinate) => [lon * kx, lat * kmPerDegree], cell = (km: number) => Math.floor(km / SHARED_KM);
    /** The index in `other` of the point nearest each point of `line`, or -1. */
    const nearest = (line: Coordinate[], other: Coordinate[]) => {
        const points = other.map(flat), cells = new Map<string, number[]>();
        points.forEach(([x, y], i) => {
            const key = `${cell(x)} ${cell(y)}`, list = cells.get(key);
            if (list) list.push(i); else cells.set(key, [i]);
        });
        return line.map(point => {
            const [x, y] = flat(point);
            let best = -1, least = SHARED_KM;
            for (let i = -1; i <= 1; i++) for (let j = -1; j <= 1; j++) for (const k of cells.get(`${cell(x) + i} ${cell(y) + j}`) ?? []) {
                const km = Math.hypot(points[k][0] - x, points[k][1] - y);
                if (km < least) [best, least] = [k, km];
            }
            return best;
        });
    };
    a.shared = nearest(a.line, b.line).map((k, i) => k < 0 ? null : a.at[i]);
    b.shared = nearest(b.line, a.line).map(k => k < 0 ? null : a.at[k]);
    return [a, b];
}

/** The colour of each edge of a line: its own, and on a shared stretch stripes of `km` in the colours of both lines. Both
 * lines have the same stripes there, so that they look the same whichever is on top. */
export function stripes({ shared }: Trace, own: string, both: readonly string[], km: number): string[] {
    return shared.slice(1).map((at, i) => at === null || shared[i] === null ? own : both[Math.floor(at / km) % 2]);
}

/** The runs of edges of one colour. */
export function runs(line: Coordinate[], colours: string[]): { colour: string; coordinates: Coordinate[] }[] {
    const found: { colour: string; coordinates: Coordinate[] }[] = [];
    let start = 0;
    for (let i = 1; i <= colours.length; i++) {
        if (i < colours.length && colours[i] === colours[start]) continue;
        found.push({ colour: colours[start], coordinates: line.slice(start, i + 1) });
        start = i;
    }
    return found;
}

/** Where a line takes its letter: at `share` of its longest stretch alone, and of each other one over a tenth of the line. */
export function letterPlaces({ line, at, shared }: Trace, share: number): Coordinate[] {
    const alone: { from: number; km: number }[] = [];
    for (let i = 0, from = 0; i <= shared.length; i++) {
        if (i < shared.length && shared[i] === null) continue;
        if (i > from) alone.push({ from: at[from], km: at[i - 1] - at[from] });
        from = i + 1;
    }
    return alone.sort((a, b) => b.km - a.km).filter(({ km }, i) => !i || km > at.at(-1)! / 10)
        .map(({ from, km }) => line[at.findIndex(along => along >= from + km * share)]);
}

/** The heights along a route. */
export function profileOf({ line }: ArenaRoute): Profile {
    const step = 50, along = cumulative(line.map(([lon, lat]): Coordinate => [lon, lat])), length = along.at(-1)! * 1000;
    const heights: (number | null)[] = [];
    for (let metres = 0, i = 1; metres < length; metres += step) {
        while (along[i] * 1000 < metres) i++;
        const [from, to] = [line[i - 1][2], line[i][2]], t = (metres / 1000 - along[i - 1]) / (along[i] - along[i - 1] || 1);
        heights.push(from === null || to === null ? null : from + (to - from) * t);
    }
    return { step, heights: [...heights, line.at(-1)![2]], length };
}

/** The eye 60 m above the point `at` of a line, which looks along it. */
export function viewAlong({ line, at: along }: Trace, profile: Profile, at: Coordinate): { [K in 'lat' | 'lon' | 'heading' | 'pitch' | 'height']: number } & { mode: View['mode'] } {
    const i = line.indexOf(at), [lon, lat] = at, [east, north] = line[Math.min(i + 40, line.length - 1)];
    const heading = Math.atan2((east - lon) * Math.cos(lat * Math.PI / 180), north - lat) * 180 / Math.PI;
    return { lat, lon, heading: (heading + 360) % 360, pitch: -20, mode: 'fly', height: (profileHeight(profile, along[i] * 1000) ?? 0) + 60 };
}
