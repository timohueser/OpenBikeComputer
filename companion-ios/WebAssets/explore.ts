/** The Explore page of the web planner for the app: the routes that a search finds, their collections and their words.
 * Swift gives it the files of the route catalog, and calls each function with one JSON value. It holds a search as text. */
import { cumulative, kilometres, simplify, type Coordinate } from '../../builder/web/src/lib/planner/geo';
import { decodeCoordinates } from '../../builder/web/src/lib/planner/route-answer';
import { gradeName, kinds, routePlan, type CatalogFacts, type CatalogRecord, type FactsPlace, type RouteRecord, type TrailEntry } from '../../builder/web/src/lib/planner/signed-routes';
import { distanceIn, formatDistance, formatHeight, heightIn } from '../../builder/web/src/lib/settings/format';
import { settings } from '../../builder/web/src/lib/settings/settings.svelte';
import { profileHeight } from '../../builder/web/src/lib/trailview/route/profile';
import { fold, scan, suggest, typing } from '../../builder/web/src/lib/ui/search-bar/read';
import { ridge } from '../../builder/web/src/pages/explore/characteristics';
import { collections, previews } from '../../builder/web/src/pages/explore/collections';
import { apply, changes, phraseTable } from '../../builder/web/src/pages/explore/phrases';
import { bikeOf, heldStages, kindName, LEVELS, osmCredit, partLabel, partSection, shownDescription, stagePart } from '../../builder/web/src/pages/explore/signed-page';
import { counts, find, GRADE_TOP, queryParams, readQuery, ROUND_TRIPS, wishesOf, type Loaded, type Query, type Row, type Shape, type Sort, type Wish } from '../../builder/web/src/pages/explore/search';
import { gradeText, shapesSet } from '../../builder/web/src/pages/explore/slots';
import { GRADES, hikeGrade, liftAt, parkAt, placeName, ROUTE_WISHES, SHAPE_WORDS, shapeLabel, shortDistance, snowText, WAY_WISHES, wishIcon, wishLabel } from '../../builder/web/src/pages/explore/words';
import { PROFILE_STEP_M, rangeText, splitDay, type Range } from '../../builder/web/src/pages/routes/filter';

type Bike = Query['activity'];
const records = new Map<number, CatalogRecord>(), facts = new Map<number, CatalogFacts>(), places = new Map<string, FactsPlace>(), trails = new Map<number, TrailEntry>();
const recordOf = (id: number) => records.get(id), place = (id: string) => places.get(id);

/** Takes a cell file, a facts file or a trails file of the catalog. */
export function add(file: { routes?: CatalogRecord[] | Record<string, CatalogFacts>; places?: Record<string, FactsPlace>; trails?: TrailEntry[] }) {
    // The file of a cell has the pieces of a trail that lie in the cell.
    for (const entry of file.trails ?? []) trails.set(entry.id, { ...entry, far_udeg: [...trails.get(entry.id)?.far_udeg ?? [], ...entry.far_udeg] });
    for (const [id, one] of Object.entries(file.places ?? {})) places.set(id, one);
    if (Array.isArray(file.routes)) for (const record of file.routes) records.set(record.id, record);
    else for (const [id, one] of Object.entries(file.routes ?? {})) facts.set(Number(id), one);
    days.clear();
    return null;
}
/** The words use the units of the rider. */
export const units = (next: 'km' | 'mi') => { settings.units = next; return null; };

const days = new Map<Bike, Loaded>();
/** The routes for one day. The stages of a long trail are on the page of the trail. */
function loaded(bike: Bike): Loaded {
    let known = days.get(bike);
    if (!known) {
        const all = [...records.values()].filter(record => record.line_udeg && kinds[bike].includes(record.kind));
        days.set(bike, known = { records: splitDay(all, trails, recordOf).day, factsOf: id => facts.get(id), place });
    }
    return known;
}

// ── A search ────────────────────────────────────────────────────────────────

interface Ask {
    search: string; today: string; here?: Coordinate; sort?: Sort | 'near'; collection?: string;
    /** Finds the routes of this name, whatever the search says. */
    name?: string;
}

/** The search that the app opens with: round trips, and those that are usually free of snow come first. */
export const opening = ({ bike, today }: { bike: Bike; today: string }) =>
    queryParams({ ...readQuery('', today).query, activity: bike, lift: 'helps', shapes: [...ROUND_TRIPS], wishes: { snow: 'nice' } }, today);

const start = (record: CatalogRecord): Coordinate => [record.line_udeg![0] / 1e6, record.line_udeg![1] / 1e6];
const away = (record: CatalogRecord, here?: Coordinate) => here && kilometres(here, start(record)) * 1000;

/** Two routes with one name have their length in it. The app shows the length beside each name. */
const nameOf = (record: CatalogRecord) => (record.name ?? record.ref ?? '').replace(/ · [\d.]+ km$/, '');

const card = (row: Row, here?: Coordinate) => ({
    id: row.record.id, shape: row.shape, bike: bikeOf(row.record), name: nameOf(row.record), tag: SHAPE_WORDS[row.shape].tag,
    meters: row.length_m, ascent: row.ascent_m, descent: row.descent_m, seconds: row.moving_s, grade: hikeGrade(row), away: away(row.record, here),
    isFree: row.met.includes('snow') || undefined,
});
/** Each route once, in its first shape. */
const once = (rows: Row[]) => rows.filter((row, i) => rows.findIndex(other => other.record.id === row.record.id) === i);

/** Those with a name that has these words, from the start of one of its words. */
function named<T extends { name?: string; ref?: string }>(all: T[], text: string): T[] {
    const wanted = fold(text.trim());
    return wanted.length < 2 ? [] : all.filter(one => fold(`${one.name ?? ''} ${one.ref ?? ''}`).split(/[\s\-–/().]+/).some((_, i, words) => words.slice(i).join(' ').startsWith(wanted)));
}

function rowsOf({ search, today, here, sort, collection, name }: Ask): Row[] {
    const { query } = readQuery(search, today), order = sort === 'near' ? 'match' : sort ?? 'match', known = loaded(query.activity);
    let rows = name ? find({ ...readQuery('', today).query, activity: query.activity, lift: 'helps' }, { ...known, records: named(known.records, name) }, order) : find(query, known, order);
    if (collection) rows = collections(rows, place, order).find(one => one.id === collection)?.rows ?? [];
    return sort === 'near' && here ? [...rows].sort((a, b) => away(a.record, here)! - away(b.record, here)!) : rows;
}

/** The collections of the found routes with their first ones, no route twice. */
export function shelves(ask: Ask) {
    const rows = rowsOf(ask), shown = previews(collections(rows, place), once(rows).length), used = new Set(shown.flatMap(one => one.cards.map(row => row.record.id)));
    return {
        count: once(rows).length,
        shelves: shown.map(({ id, title, icon, description, count, rows, cards }) => {
            const more = once(rows).filter(row => !used.has(row.record.id)).slice(0, 8 - cards.length);
            for (const row of more) used.add(row.record.id);
            return { id, title, icon, about: description, count, cards: [...cards, ...more].map(row => card(row, ask.here)) };
        }),
    };
}

/** The routes that a search finds, each once. */
export const list = (ask: Ask) => once(rowsOf(ask)).map(row => card(row, ask.here));

/** The lines of the found routes for a map from far. */
export const lines = (ask: Ask) => once(rowsOf(ask)).map(({ record }) => {
    const line = decodeCoordinates(record.line_udeg!);
    return { id: record.id, line: simplify(line, 0.02).map(at => line[at]) };
});

/** How long a route is usually free of snow, in the 183 steps of a year. Where nobody knows it, half of them. */
const season = (row: Row) => { const free = facts.get(row.record.id)?.snow_free; return !free ? 91 : free.length ? (free[1] - free[0] + 183) % 183 : 0; };

/** The routes for the cover of a day: near, and free of snow, or in winter those with the least of it. They change from day to day. */
export function picks({ today, here, bike }: { today: string; here?: Coordinate; bike: Bike }) {
    const rows = once(rowsOf({ search: opening({ bike, today }), today })).filter(row => row.length_m > 3000 && row.record.name), free = rows.filter(row => row.met.length);
    const from = free.length > 11 ? free : [...rows].sort((a, b) => season(b) - season(a)).slice(0, Math.max(24, rows.length >> 2));
    const near = here ? from.filter(row => away(row.record, here)! < 30_000) : [], pool = near.length > 11 ? near : from;
    // A day moves each route to another place of the order.
    const day = Math.floor(Date.parse(today) / 86_400_000), place = (row: Row) => (Math.abs(row.record.id) * 7919 + day * 104_729) % 100_003;
    return pool.sort((a, b) => place(a) - place(b)).slice(0, 24).map(row => card(row, here));
}

// ── The choices of a search ─────────────────────────────────────────────────

interface Choice { label: string; icon?: string; search: string; isOn: boolean; count?: number }
/** The ends of the lengths and the climbs, in the units of the rider. */
const LENGTHS: Record<Bike, Record<'km' | 'mi', number[]>> = { hiking: { km: [5, 10, 20], mi: [3, 6, 12] }, mtb: { km: [10, 20, 40], mi: [6, 12, 25] }, touring: { km: [20, 50, 100], mi: [12, 30, 60] } };
const CLIMBS = { km: [300, 600, 1000], mi: [1000, 2000, 3500] };
const between = (ends: number[], size: number): Range[] => [0, ...ends].map((low, i) => [Math.round(low / size), i < ends.length ? Math.round(ends[i] / size) : Infinity]);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const shortRange = ([low, high]: Range, of: (value: number) => number) => low === 0 ? `<${Math.round(of(high))}` : high === Infinity ? `${Math.round(of(low))}+` : `${Math.round(of(low))}–${Math.round(of(high))}`;

/** What the rider can choose, each with the search after a tap, and what is chosen. */
export function choices({ search, today }: Ask) {
    const { query } = readQuery(search, today), bike = query.activity, hiking = bike === 'hiking', units = settings.units;
    const text = (change: Partial<Query>) => queryParams({ ...query, ...change }, today);
    const range = (key: 'length' | 'climb', one: Range, of: (value: number) => number): Choice => {
        const isOn = same(query[key], one);
        return { label: shortRange(one, of), search: text({ [key]: isOn ? undefined : one }), isOn };
    };
    const shapes = shapesSet(query), round = same(shapes, ROUND_TRIPS);
    const shape = (label: string, icon: string, next: Shape[], isOn: boolean): Choice => ({ label, icon, search: text({ shapes: next }), isOn });
    const met = counts(query, loaded(bike), find(query, loaded(bike))).wishes;
    const wish = (id: Wish): Choice => {
        const isOn = query.wishes[id] === 'must', { [id]: _, ...rest } = query.wishes;
        const wishes = isOn ? id === 'snow' ? { ...rest, snow: 'nice' as const } : rest : { ...rest, [id]: 'must' as const };
        return { label: wishLabel(id, place, true), icon: id === 'ridge' ? 'ridge' : wishIcon(id, place), search: text({ wishes }), isOn, count: met.get(id) ?? undefined };
    };
    const via = wishesOf(query, 'must').filter(id => id.startsWith('via:'));
    const known = [...via, ...WAY_WISHES, ...ROUTE_WISHES].filter(id => hiking || !['ridge', 'alpine', 'official'].includes(id)).map(wish).filter(one => one.isOn || one.count !== undefined);
    const top = query.grade[1];
    const chosen: Choice[] = [
        ...shapes.length && !round ? [{ label: shapes.map(one => shapeLabel(one, bike)).join(', '), search: text({ shapes: [...ROUND_TRIPS] }), isOn: true }] : [],
        ...query.length ? [{ label: rangeText(query.length, shortDistance), search: text({ length: undefined }), isOn: true }] : [],
        ...query.climb ? [{ label: `${rangeText(query.climb, formatHeight)} climb`, search: text({ climb: undefined }), isOn: true }] : [],
        ...gradeText(query) ? [{ label: gradeText(query)!, search: text({ grade: [0, GRADE_TOP] }), isOn: true }] : [],
        ...known.filter(one => one.isOn),
    ];
    return {
        bike, chosen,
        lengths: between(LENGTHS[bike][units], distanceIn(1)).map(one => range('length', one, distanceIn)),
        climbs: between(CLIMBS[units], heightIn(1)).map(one => range('climb', one, heightIn)),
        grades: hiking ? GRADES.slice(0, 5).map(([name], i): Choice => ({ label: `T${i + 1}`, icon: name, search: text({ grade: top === i ? [0, GRADE_TOP] : [0, i] }), isOn: top === i })) : [],
        shapes: [shape('Loop', 'loop', same(shapes, ['loop']) ? [...ROUND_TRIPS] : ['loop'], same(shapes, ['loop'])),
            shape('With a lift', 'lift', same(shapes, ['liftDown', 'liftUp']) ? [...ROUND_TRIPS] : ['liftDown', 'liftUp'], same(shapes, ['liftDown', 'liftUp'])),
            shape('There and back', 'undo', same(shapes, ['back']) ? [...ROUND_TRIPS] : ['back'], same(shapes, ['back']))],
        wishes: known,
    };
}

/** What a typed text means: the search with its words, what can come next, and the routes and trails of that name. */
export function typed({ text, search, today, here }: Ask & { text: string }) {
    const { query } = readQuery(search, today), known = loaded(query.activity), table = phraseTable(known, () => undefined);
    const parts = scan(text, table), values = parts.flatMap(part => part.kind === 'value' ? [part.value] : []);
    const unknown = parts.flatMap(part => part.kind === 'unknown' ? [text.slice(part.from, part.to)] : []), next = apply(query, values);
    const ofName = once(rowsOf({ search, today, here, name: text })), found = values.length ? once(find(next, known)) : ofName;
    return {
        search: queryParams(next, today), words: values.map(value => value.label), unknown,
        // Words that only names have find the routes of that name.
        count: found.length,
        choices: suggest(text.slice(typing(text, table)), table).filter(value => changes(query, value) && !values.some(known => known.label === value.label)).slice(0, 5)
            .map((value): Choice => ({ label: value.label, icon: value.icon, search: queryParams(apply(next, [value]), today), isOn: false })),
        // A word such as "ridge" can be a wish and a part of a name.
        routes: once([...ofName, ...found]).slice(0, 12).map(row => card(row, here)),
        trails: named([...trails.values()].filter(trail => kinds[query.activity].includes(trail.kind)), text).slice(0, 5).map(trailCard),
    };
}

// ── A route ─────────────────────────────────────────────────────────────────

/** The line of a route as the catalog writes it, and the first of its cells. */
export const line = (id: number) => { const record = records.get(id); return record?.line_udeg ? { steps: record.line_udeg, cell: record.cells[0] } : null; };

/** The height at each point of the line. */
function heights(record: CatalogRecord, points: Coordinate[]): (number | null)[] {
    const km = cumulative(points), total = km.at(-1)!, entries = record.profile_m;
    return !entries || !total ? [] : km.map(at => profileHeight({ step: PROFILE_STEP_M, heights: entries, length: record.length_m }, at / total * record.length_m));
}

/** A harder path needs the planner to allow it (`specs/route-catalog.md`). */
const preferenceOf = ({ kind, hardest = 0 }: CatalogRecord) => kind === 'mtb' ? hardest > 2 ? 'technical' : 'balanced' : kind !== 'bicycle' && hardest > 1 ? 'alpine' : 'balanced';

/** A way out, then the same way back, which does not say its far end twice. */
const outAndBack = <T>(way: T[]) => [...way, ...way.slice(0, -1).reverse()];

/** The page of a route in one of its shapes. */
export function page({ id, shape, today }: { id: number; shape?: Shape; today: string }) {
    const record = records.get(id);
    if (!record?.line_udeg) return null;
    const every = { ...readQuery('', today).query, activity: bikeOf(record), lift: 'helps' as const, wishes: { snow: 'nice' as const } };
    const rows = find(every, { records: [record], factsOf: one => facts.get(one), place }), row = rows.find(one => one.shape === shape) ?? rows[0];
    // A stage of a trail goes one way.
    const isStage = !shape && !record.loop, reverse = !!row.reverse, about = row.facts, inOrder = <T>(all: T[]) => reverse ? [...all].reverse() : all;
    const isBack = !isStage && row.shape === 'back', whole = <T>(way: T[]) => isBack ? outAndBack(inOrder(way)) : inOrder(way);
    const points = decodeCoordinates(record.line_udeg), high = heights(record, points), plan = routePlan(record as RouteRecord, reverse);
    // A plan that comes back to its start is a loop, which does not repeat the start. On a way out and back it turns at both ends.
    const last = plan.points.length - 1, turns = isBack ? [0, ...plan.turnarounds, last, ...plan.turnarounds.map(at => 2 * last - at)] : plan.turnarounds;
    const { part, long } = stagePart(record, recordOf), names = (about?.places ?? []).map(([one]) => placeName(place(one)));
    const lift = row.shape === 'liftUp' || row.shape === 'liftDown', park = place(parkAt(about, place) ?? ''), stop = place(liftAt(about) ?? ''), grade = isStage ? record.hardest === undefined || record.kind === 'bicycle' ? undefined : gradeName(record.kind, record.hardest) : hikeGrade(row);
    const passes = names.length > 5 ? `${names.slice(0, 5).join(', ')} and ${names.length - 5} more` : names.join(', ');
    const access = lift ? { icon: 'lift', text: `${place(about?.lift_ends?.[0] ?? '')?.name ?? 'A lift'}: ${row.shape === 'liftUp' ? 'ride up, then walk down' : 'walk up, then ride down'}` }
        : record.made ? { icon: /park/i.test(record.made.start) ? 'car' : 'flag', text: record.made.start } : park ? { icon: 'car', text: `${park.name ?? 'Car park'} at the route` }
            : stop ? { icon: 'lift', text: `${stop.name ?? 'A lift'} stops at the route` } : about && { icon: 'car', text: 'No car park at the route' };
    const snow = snowText(about?.snow_free), isSnowy = !!snow && !row.met.includes('snow'), season = snow && { icon: 'snow', text: isSnowy ? `Expect snow today. ${snow}` : snow };
    return {
        ...card(row), shape: shape ?? row.shape, ...isStage ? { tag: 'One way', meters: record.length_m, ascent: record.ascent_m, descent: record.descent_m, seconds: record.moving_s } : {},
        kind: kindName(record), part: part || undefined, trail: long && (long.name ?? long.ref) ? { id: long.trail ?? long.id, name: long.name ?? long.ref } : undefined,
        grade, gradeAbout: grade && record.kind !== 'mtb' ? GRADES[record.hardest!] : undefined,
        line: whole(points), heights: whole(high),
        plan: { points: record.loop || isBack ? whole(plan.points).slice(0, -1) : plan.points, turnarounds: turns, isLoop: record.loop || isBack },
        preference: preferenceOf(record),
        isSnowy,
        facts: [
            isSnowy && season,
            access,
            !isSnowy && season,
            passes && { icon: 'pin', text: passes },
            about && ridge({ record, facts: about }) && { icon: 'ascent', text: `${formatDistance(about.ridge_m!)} on ridges` },
            about && { icon: 'paved', text: about.paved_pct > 0 ? `${about.paved_pct} % paved` : 'Nothing paved' },
            about?.canopy_pct !== undefined && { icon: 'tree', text: `${about.canopy_pct} % forest` },
        ].filter(one => !!one),
        description: shownDescription(record, recordOf), operator: record.operator, website: record.website, credit: [record.credit, osmCredit(record)].filter(one => !!one).join(' · '),
    };
}

// ── Long trails ─────────────────────────────────────────────────────────────

function trailCard(trail: TrailEntry) {
    // Two trails can have one name, such as the national and the international Via Alpina.
    const isShared = [...trails.values()].some(other => other.id !== trail.id && other.kind === trail.kind && other.name === trail.name);
    return { id: trail.id, bike: bikeOf(trail), name: trail.name ?? trail.ref ?? '', level: (isShared && LEVELS[trail.rank]) || undefined, number: trail.ref, meters: trail.length_m, ascent: trail.ascent_m, stages: trail.stage_count,
        grade: trail.kind !== 'bicycle' && trail.hardest !== undefined ? gradeName(trail.kind, trail.hardest) : undefined, line: trail.far_udeg.map(piece => decodeCoordinates(piece)) };
}
/** The long trails, the most important first. An international trail and its part in one country are two records with one line here. */
export const trailList = (bike: Bike) => [...trails.values()].filter(trail => kinds[bike].includes(trail.kind))
    .sort((a, b) => b.rank - a.rank || b.length_m - a.length_m || a.id - b.id)
    .filter((trail, i, all) => all.findIndex(other => other.rank === trail.rank && String(other.far_udeg) === String(trail.far_udeg)) === i).map(trailCard);

/** "Altdorf – Engelberg" for the stage "Via Alpina, Altdorf – Engelberg": the page has the name of the trail. */
function ownName(stage: string, trail = ''): string {
    return (trail && stage.startsWith(trail) && stage.slice(trail.length).replace(/^[\s,:–-]+/, '')) || stage;
}
/** A stage in the direction of its trail: the line, and the points that make the same line. */
export function stage({ id, backwards }: { id: number; backwards: boolean }) {
    const record = records.get(id);
    if (!record?.line_udeg) return null;
    const points = decodeCoordinates(record.line_udeg), high = heights(record, points), plan = routePlan(record as RouteRecord, backwards), [ascent, descent] = backwards ? [record.descent_m, record.ascent_m] : [record.ascent_m, record.descent_m];
    return {
        line: backwards ? points.reverse() : points, heights: backwards ? high.reverse() : high, plan: plan.points, turnarounds: plan.turnarounds,
        meters: record.length_m, ascent, descent, seconds: record.moving_s, preference: preferenceOf(record),
    };
}
/** The page of a trail, from the file of the whole trail. */
export function trailFile({ routes: [record] }: { routes: CatalogRecord[] }) {
    // A part outside the ground of the release has no ends.
    const count = record.stage_count ?? 0, held = heldStages(record.parts ?? [], count), parts = (record.parts ?? []).filter(part => !part.missing || part.start_udeg);
    return {
        id: record.id, bike: bikeOf(record), name: record.name ?? record.ref ?? '', kind: kindName(record), meters: record.length_m, ascent: record.ascent_m, descent: record.descent_m, seconds: record.moving_s,
        grade: record.kind !== 'bicycle' && record.hardest !== undefined ? gradeName(record.kind, record.hardest) : undefined, heights: record.trail_profile_m ?? [],
        /** Such as "12 of 116": the catalog does not hold every stage. */
        held: count < 2 ? undefined : held < count ? `${held} of ${count}` : String(count),
        stages: parts.map(part => {
            const own = part.name && ownName(part.name, record.name), ends = own ? own.split(/\s+[–-]\s+/) : [];
            return {
                id: part.id, number: part.stage, name: own && part.stage !== undefined ? `${part.stage} · ${own}` : partLabel(part.stage, partSection(part), part.name) || undefined,
                // The name goes with the trail. It can start with that of another trail: "Nord-Süd-Route, Flüelen – Andermatt".
                from: ends.length > 1 ? ends[0].split(', ').at(-1) : undefined, to: ends.length > 1 ? ends.at(-1) : undefined,
                meters: part.length_m, ascent: part.ascent_m, seconds: part.moving_s, isBackwards: !!part.backwards, isMissing: part.missing || !records.get(part.id)?.line_udeg,
            };
        }),
        description: shownDescription(record, recordOf), website: record.website, credit: [record.credit, osmCredit(record)].filter(one => !!one).join(' · '),
    };
}
