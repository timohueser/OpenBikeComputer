/** The search of the web planner for the app: the words of its slots, what a sentence means, and the text of a request.
 * Swift calls each function with one JSON value and reads one back. It holds the slots and a request as text. */
import { cumulative, type Coordinate } from '../../builder/web/src/lib/planner/geo';
import { areasAndTimes, embeddedPlace, factMark, kindMark, saysNearest, type Mark } from '../../builder/web/src/lib/planner/search/marks';
import { searchLine } from '../../builder/web/src/lib/planner/search/plan';
import { category, contract } from '../../builder/web/src/lib/planner/search/presentation';
import { climbs as climbsOf, routeSegments } from '../../builder/web/src/lib/planner/search/segments';
import { fill, kindsUnder, NEAREST, openWords, requestOf, sameValue, slotsOf, slotWords, topKind, whereWords, type SlotId, type Slots } from '../../builder/web/src/lib/planner/search/slots';
import { lookupWords } from '../../builder/web/src/lib/planner/search/suggestions';
import type { Destination, QueryRequest, Where } from '../../builder/web/src/lib/planner/search/types';

const text = (value: unknown) => JSON.stringify(value), slotsIn = (value: string): Slots => JSON.parse(value);

/** One choice of a slot: the slots after a tap on it. */
interface Choice { label: string; icon?: string; category?: string; slots: Slots; isOn: boolean; isUnder?: boolean }

/** The app has no data for these facts of the route. */
const UNKNOWN = ['pushing', 'closure'];

/** The words of the slots, their request, and the choices of each slot. `days` is 0 without a route. */
export function bar({ slots: held, days }: { slots: string; days: number }) {
    const slots = slotsIn(held);
    const kinds: Record<string, { parent: string | null }> = contract.kinds, find = slots.find;
    const kind = find && 'kind' in find && !find.also ? find.kind : undefined, fact = find && 'fact' in find ? find.fact : undefined;
    const place = (one: string, isOn: boolean, isUnder = false): Choice => ({ label: kindMark(one).label, category: category(one), slots: { ...slots, find: isOn ? undefined : { kind: one } }, isOn, isUnder });
    const places = Object.keys(kinds).filter(one => !kinds[one].parent).flatMap(one => !kind || topKind(kind) !== one ? [place(one, false)]
        : [place(one, kind === one), ...kindsUnder(one).map(under => place(under, kind === under, true))]);
    const facts = days ? [...contract.stretches.filter(one => !UNKNOWN.includes(one)), 'gap:water'].map((one): Choice => {
        const mark = factMark(one), isOn = fact === one;
        return { label: mark.label, icon: mark.icon, slots: isOn ? { ...slots, find: undefined } : { ...mark.set(slots), act: undefined, endDay: undefined }, isOn };
    }) : [];
    const where = (area: Where | undefined, icon: string): Choice =>
        ({ label: whereWords(area ?? { scope: 'view' })[0], icon, slots: { ...slots, where: area, radius: undefined }, isOn: sameValue(area ?? { scope: 'view' }, slots.where ?? { scope: 'view' }) });
    const part = (part: string): Where => ({ scope: 'route', part, ...part === 'middle' ? {} : { section: true } });
    const areas = [where(undefined, 'fit'), where({ scope: 'here' }, 'locate'),
        ...days ? [where({ scope: 'route' }, 'route'), where(NEAREST, 'locate'), ...['start', 'middle', 'end'].map(one => where(part(one), 'route'))] : [],
        ...days > 1 ? Array.from({ length: days }, (_, i) => where({ day: i + 1 }, 'route')) : []];
    const when = (open: Slots['open']): Choice => ({ label: openWords(open)[0] ?? 'Any time', icon: 'clock', slots: { ...slots, open }, isOn: sameValue(open, slots.open) });
    const times = [when(undefined), when({ now: true }), when({ day: 'tomorrow' }), ...contract.weekdays.map(weekday => when({ weekday }))];
    // A sentence can give an area or a time that is not in the list.
    const withOwn = (choices: Choice[], label: string, icon: string) => choices.some(one => one.isOn) ? choices : [{ label, icon, slots, isOn: true }, ...choices];
    const words = slotWords(slots), request = requestOf(slots), named = request?.type === 'place';
    const packed = (choices: Choice[]) => choices.map(choice => ({ ...choice, slots: text(choice.slots) }));
    return {
        request: request && text(request),
        usesView: named ? !request.near : (slots.where ?? { scope: 'view' }).scope === 'view', usesRoute: !named && !!slots.where && !['view', 'here'].includes(slots.where.scope ?? ''),
        find: words.find.join(' · '), where: named ? '' : words.where.join(' · '), when: words.when.join(' · '), act: slots.act,
        // A name is looked for on the map, and a fact of the route has no opening hours.
        choices: { find: packed([...places, ...facts]), where: packed(named ? [] : withOwn(areas, words.where.join(' · '), 'route')), when: packed(named || fact ? [] : withOwn(times, words.when.join(' · '), 'clock')) } satisfies Record<SlotId, unknown>,
    };
}

/** The slots after a sentence of areas and times alone, which needs no language model; else null. */
export const read = ({ text: typed, slots }: { text: string; slots: string }) => {
    const marks = areasAndTimes(typed);
    return marks ? text(marks.reduce((next, mark) => mark.set(next), slotsIn(slots))) : null;
};

/** The slots after the language model read `typed`, from its answer. Without slots, the answer changes the plan in a way
 * that they cannot hold. `again` says that the slots ask for something else than the answer, so they search for themselves. */
export function took({ text: typed, slots, answer, days }: { text: string; slots: string; answer: string; days: number }) {
    const { request, notice }: { request: QueryRequest; notice?: string } = JSON.parse(answer), { ignored, ...asked } = request;
    const found = slotsOf(request);
    // The model can return a word in another form, such as "1" for "one".
    const left = notice ?? (!ignored?.length ? undefined : ignored.every(word => typed.includes(word)) ? `Couldn’t use “${ignored.join('”, “')}” in this search.` : 'Only part of your search was understood.');
    if (!found.find) return { notice: left };
    if (found.act && 'kind' in found.find && !found.where && saysNearest(typed)) found.where = days ? NEAREST : { scope: 'here' };
    const next = fill(slotsIn(slots), found);
    return { notice: left, slots: text(next), again: !sameValue(requestOf(next), asked), isUnknown: 'fact' in found.find && UNKNOWN.includes(found.find.fact) };
}

/** The body of the question for suggestions, or null when `text` cannot be the name of a place yet. A place can end a sentence
 * such as "water near Sar". The service takes only a coarse view, which does not tell where the rider looks. */
export function suggestion({ text: typed, view }: { text: string; view: number[] }) {
    const suggest = lookupWords(typed);
    return suggest ? { isPart: Boolean(embeddedPlace(typed)), body: text({ suggest, view: view.map((n, i) => (i < 2 ? Math.floor(n * 100) : Math.ceil(n * 100)) / 100) }) } : null;
}

/** A suggestion that ends a sentence such as "water near Sar": the text and the slots with the place. Null when the place
 * is the whole search. */
export function complete({ text: typed, slots, place }: { text: string; slots: string; place: Destination }) {
    const phrase = embeddedPlace(typed);
    if (!phrase) return null;
    const { span, kind, when } = phrase;
    const near: Where = place.precision === 'place' ? { near: [{ name: place.name, source: place.source }] } : { anchor: [place.lon, place.lat] };
    const filters = (kind as Mark).set({ where: near });
    return { text: typed.slice(0, span.from) + place.name + typed.slice(span.to), slots: text(fill(slotsIn(slots), when ? (when as Mark).set(filters) : filters)) };
}

/** The climbs of a line, each with the indices of its foot and its top. `along` and `heights` are in metres. */
export const climbs = ({ along, heights }: { along: number[]; heights: number[] }) => climbsOf(along, heights);

interface Route { coordinates: Coordinate[]; elevation: (number | null)[]; elapsed: number[]; surfaces: string[] }
let route: Route | undefined;
/** The line of the plan for the next requests, or null. */
export const setRoute = (next: Route | null) => { route = next ?? undefined; return null; };

/** The body of a search request, as `searchPlaces` in the web planner writes it. `ends` are the shares of the route at which
 * its days end. */
export function body({ text: q, view, here, request, hiking, ends, points }: {
    text: string; view: number[]; here?: Coordinate; request?: string; hiking: boolean; ends: number[]; points: unknown[];
}) {
    const coordinates = route?.coordinates ?? [], km = cumulative(coordinates), total = km.at(-1) ?? 0;
    const segments = route && routeSegments({ coordinates, elevation: route.elevation, edges: { surfaces: route.surfaces, pushing: route.surfaces.map(() => false) } } as never);
    const days = coordinates.length ? ends.map((end, i) => ({ number: i + 1, from: (ends[i - 1] ?? 0) * total, to: i === ends.length - 1 ? total : end * total })) : [];
    return text({ view, here, plan: { hiking, days, points, ...searchLine(coordinates, km, route?.elapsed), segments }, q, limit: 100, request: request && JSON.parse(request) });
}
