/** The three slots of the planner search, "Find", "Where" and "When": the fields of a request that each slot holds, the
 * request that the slots give, their words, and how the request of an answer of the query model fills them. */
import { dayHalfLabel, partOf } from '../../../../../../planner/search/web/sections.mjs';
import { formatDistance } from '../../settings/format';
import { capital } from '../../format';
import { contract, kindLabel, pointLabel } from './presentation';
import type { Along, QueryDay, QueryPoint, QueryRequest, Quantity, SearchContext, Where } from './types';

export type SlotId = 'find' | 'where' | 'when';
/** One lookup for one or more kinds of places with an optional cuisine, a place by its name; or a fact of the route,
 * with its least size. */
export type Find = { kind: string; also?: string[]; cuisine?: string } | { name: string } | { fact: string; min?: Quantity };
export type Open = NonNullable<QueryRequest['open']>;
/** What a press on a place of the list does, by the request type of the change; with none, "Find" adds it as a stop. */
export type Act = 'route' | 'add_point' | 'end_day';
/** The values of the slots. "Find" holds `find` and `act`, "Where" holds `where` and `radius`. */
export interface Slots { find?: Find; act?: Act; endDay?: number; where?: Where; radius?: Quantity; open?: Open }

// Profile distances are only a preview. The resolver applies the original bounds to the current plan.
export function requestOf({ find, where, radius, open }: Slots): QueryRequest | undefined {
    if (!find) return undefined;
    if ('name' in find) return { type: 'place', name: find.name, ...where?.near ? { near: where.near[0] } : {} };
    if ('fact' in find) return { type: 'stretches', what: find.fact, ...where ? { where } : {}, ...find.min ? { min: find.min } : {}, ...radius && find.fact.startsWith('gap:') ? { radius } : {} };
    return { type: 'places', what: [find.kind, ...find.also ?? []], ...find.cuisine ? { cuisine: find.cuisine } : {}, ...where ? { where } : {}, ...radius ? { radius } : {}, ...open ? { open } : {} };
}

// ── The search area on the route ────────────────────────────────────────────

/** A stretch of the route, in km from its start. */
export type Stretch = [from: number, to: number];
/** The route and its days, in km. */
export type Plan = Pick<SearchContext['plan'], 'km' | 'days'>;

/** The search area of a stretch, at least a tenth of a km long. Its ends go out to a tenth of a km, so a place at an end
 * stays in it; the server limits the stretch to the route. */
export function stretchWhere([from, to]: Stretch): Where {
    const start = Math.floor(from * 10 + 1e-6) / 10, end = Math.max(Math.ceil(to * 10 - 1e-6) / 10, start + .1);
    return { along: { ref: 'km', from: { value: start, unit: 'km' }, to: { value: Math.round(end * 10) / 10, unit: 'km' } } };
}
/** How far ahead of the rider "Ahead of me" searches, in km. The owner has not chosen this length yet. */
const NEAREST_KM = 20;
/** The route ahead of the rider, from the place of the rider on it; the server ends it at the end of the route. */
export const NEAREST: Where = { along: { ref: 'here', from: { value: 0, unit: 'km' }, to: { value: NEAREST_KM, unit: 'km' } } };

/** A distance of the request in km; none for a time. */
const kmOf = (quantity: Quantity | undefined) => quantity?.unit === 'km' ? quantity.value : undefined;

/** Restrict the profile preview to the selected day. Time and rider-relative marks need the server. */
function alongIn({ ref, at, from, to }: Along, base: Stretch): Stretch | undefined {
    if (ref === 'here' || at || (from && from.unit !== 'km') || (to && to.unit !== 'km')) return;
    const origin = ref === 'km' ? 0 : ref === 'end' ? base[1] : base[0];
    const sign = ref === 'end' ? -1 : 1;
    const a = origin + sign * (from?.value ?? 0);
    const b = to ? origin + sign * to.value : ref === 'end' ? base[0] : base[1];
    return [Math.max(base[0], Math.min(a, b)), Math.min(base[1], Math.max(a, b))];
}

function limitKm(point: QueryPoint, total: number, days: Plan['days']): number | undefined {
    if ('along' in point) return point.along.ref === 'km' || point.along.ref === 'start' ? kmOf(point.along.at) : undefined;
    if ('plan' in point) return point.plan === 'start' ? 0 : total;
    if ('day' in point && typeof point.day === 'number') {
        const day = days.find(one => one.number === point.day);
        return day && (point.part === 'start' ? day.from : point.part === 'middle' ? (day.from + day.to) / 2 : day.to);
    }
    return undefined;
}

/** The stretch that a search area on the route covers before its part, within the route: the whole route or a day of the
 * plan, narrowed by `along` and by a point "after" or "before" it, as the server reads it. None for an area near a place,
 * the rider or a point, for a limit that only the server can place, or for a stretch that the route does not reach. */
export function baseOf(where: Where | undefined, { km, days }: Plan): Stretch | undefined {
    const total = km.at(-1) ?? 0;
    if (!where || !total || where.near || where.anchor) return undefined;
    const { along, day, scope, before, after } = where;
    let base: Stretch | undefined;
    if (typeof day === 'number') {
        const found = days.find(one => one.number === day);
        base = found && [found.from, found.to];
    } else if (day === undefined && (scope === 'route' || along || before || after)) base = [0, total];
    if (base && along) base = alongIn(along, base);
    for (const [key, point] of [['after', after], ['before', before]] as const) {
        if (!base || !point) continue;
        const at = limitKm(point, total, days);
        base = at === undefined ? undefined : key === 'after' ? [Math.max(base[0], at), base[1]] : [base[0], Math.min(base[1], at)];
    }
    const [from, to] = [Math.max(0, base?.[0] ?? 0), Math.min(total, base?.[1] ?? 0)];
    return base && from < to ? [from, to] : undefined;
}

export { partOf };
/** A single plan point and the corresponding edge of a route or day share one switch. */
export function edgeOf(where?: Where): Where | undefined {
    if (!where) return;
    if (where.near?.length === 1 && Object.keys(where).length === 1) {
        const [p] = where.near;
        if ('plan' in p) return { scope: 'route', part: p.plan };
        if ('day' in p && p.part !== 'middle') return { day: p.day, part: p.part ?? 'end' };
    }
    if (!where.near && !where.anchor && where.scope !== 'here' && (where.part === 'start' || where.part === 'end')) return where;
}

export function stretchOf(where: Where | undefined, plan: Plan, fact = false): Stretch | undefined {
    if (!fact && edgeOf(where) && !where?.section) return;
    const base = baseOf(where, plan);
    return base && partOf(base, where!.part);
}

/** A kind and the kinds over it, the nearest first. */
function lineage(kind: string): string[] {
    const kinds: Record<string, { parent: string | null }> = contract.kinds, line = [kind];
    for (let parent = kinds[kind]?.parent; parent; parent = kinds[parent]?.parent) line.push(parent);
    return line;
}
/** The top kind of a kind, such as `sleep` for `hotel`. */
export const topKind = (kind: string) => lineage(kind).at(-1)!;
/** The kinds under a kind, at any depth, in the order of the contract. */
export const kindsUnder = (kind: string) => Object.keys(contract.kinds).filter(other => other !== kind && lineage(other).includes(kind));

/** The action of a request that changes the plan, with the request of the places that it lists: a kind, in the area of
 * the request, or a name. None when the slots cannot hold the request, such as a route with a start or a day count, a
 * stop every 30 km, or a day end at a km mark. */
function actionOf({ type, to, point, at, day, where, ...rest }: QueryRequest): { act: Act; listed: QueryRequest } | undefined {
    const [act, place, area]: [Act?, QueryPoint?, Where?] =
        type === 'route' && !rest.from && !rest.via && !rest.bike && !rest.goal && !rest.days && !rest.per_day ? [type, to]
        : type === 'add_point' && !rest.every && rest.kind !== 'pass' ? [type, point, where]
        // A day end is near the end of its day.
        : type === 'end_day' && typeof day === 'number' && at && 'kind' in at ? [type, at, { day, part: 'end' }] : [];
    if (act && place && 'kind' in place) return { act, listed: { type: 'places', what: [place.kind], ...area ? { where: area } : {} } };
    if (act && place && 'name' in place && !place.source && !area) return { act, listed: { type: 'place', name: place.name } };
}

/** A simple action opens a choice of places. More specific edits keep their complete proposal for review. */
export function slotsOf(request: QueryRequest): Slots {
    const action = actionOf(request);
    if (action) return { ...slotsOf(action.listed), act: action.act, ...action.act === 'end_day' ? { endDay: request.day as number } : {} };
    const { type, what, cuisine, name, near, where, radius, open, min } = request;
    if (type === 'places' && Array.isArray(what) && what.length) {
        const [kind, ...also] = what;
        return { find: { kind, ...also.length ? { also } : {}, ...cuisine ? { cuisine } : {} }, where, radius, open };
    }
    if (type === 'place' && name) return { find: { name }, ...near ? { where: { near: [near] } } : {} };
    if (type === 'stretches' && typeof what === 'string') return { find: { fact: what, ...min ? { min } : {} }, where, radius };
    return {};
}

/** The slots after an answer of the query model: each slot that the answer holds a value of takes it, and the others keep
 * theirs. A named place keeps no search area: it is searched near the place that its answer names, else in the map view. */
export function fill(slots: Slots, found: Slots): Slots {
    const area = found.where || found.radius || (found.find && 'name' in found.find) ? found : slots;
    const what = found.find ? found : slots;
    return { find: what.find, act: what.act, endDay: what.endDay, where: area.where, radius: area.radius, open: found.open ?? slots.open };
}

/** The slots with action `act`, or none for "Find". An action is on a place, so a fact of the route leaves "Find". */
export const withAct = (slots: Slots, act: Act | undefined): Slots =>
    ({ ...slots, act, endDay: undefined, ...act && slots.find && 'fact' in slots.find ? { find: undefined } : {} });

/** The slots with the values of `slot` at their defaults. */
export function resetSlot(slots: Slots, slot: SlotId): Slots {
    return slot === 'find' ? { ...slots, find: undefined, act: undefined, endDay: undefined } : slot === 'where' ? { ...slots, where: undefined, radius: undefined } : { ...slots, open: undefined };
}

/** The same value, whatever the order of the keys of its objects. */
export const sameValue = (a: unknown, b: unknown) => {
    const sorted = (value: unknown) => JSON.stringify(value, (_, v) => v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort()) : v);
    return sorted(a) === sorted(b);
};

// ── Words ───────────────────────────────────────────────────────────────────

/** The label of "Find" with an action, the button of the action on a place, and its icon. */
export const ACTS: Record<Act, { label: string; button: string; icon: string }> = {
    route: { label: 'Route to', button: 'Route here', icon: 'route' },
    add_point: { label: 'Add a stop at', button: 'Add as a stop', icon: 'plus' },
    end_day: { label: 'End the day at', button: 'End the day here', icon: 'moon' },
};

/** The name of a kind of place, such as "Drinking water". */
export const kindWord = (kind: string) => kind === 'atm' ? 'ATM' : capital(kindLabel(kind));

const FACTS: Record<string, [word: string, icon: string]> = {
    climb: ['Climbs', 'ascent'], descent: ['Descents', 'descent'], steep: ['Steep parts', 'warning'], unpaved: ['Unpaved', 'gravel'],
    unknown_surface: ['Unknown surface', 'info'], pushing: ['Pushing', 'hiking'], closure: ['Closures', 'close'],
};
/** The name of a fact of the route, such as "Climbs" or "Longest stretch without drinking water". */
export const factWord = (fact: string) => fact.startsWith('gap:') ? `Longest stretch without ${kindLabel(fact.slice(4))}` : FACTS[fact]?.[0] ?? capital(kindLabel(fact));
export const factIcon = (fact: string) => fact.startsWith('gap:') ? 'water' : FACTS[fact]?.[1] ?? 'route';

const dayWord = (day: QueryDay) => typeof day === 'number' ? `Day ${day}` : day === 'every' ? 'every day' : day;
const WEEKDAYS: Record<string, string> = { mon: 'Monday', tue: 'Tuesday', wed: 'Wednesday', thu: 'Thursday', fri: 'Friday', sat: 'Saturday', sun: 'Sunday' };
export const weekdayWord = (day: string) => WEEKDAYS[day] ?? day;

/** The words of a search area, such as "Middle of Day 1" or "Near Freiburg". */
export function whereWords(where: Where | undefined): string[] {
    if (!where) return [];
    const half = dayHalfLabel(where);
    if (half) return [half];
    const edge = edgeOf(where);
    if (edge && !edge.along && !edge.before && !edge.after) {
        const first = edge.part === 'start';
        const label = edge.section ? first ? 'First section' : 'Last section' : first ? 'Near start' : 'Near finish';
        return [edge.day ? `${label} · ${dayWord(edge.day)}` : label];
    }
    const words = [
        where.anchor && 'Near the selected point',
        where.day !== undefined && capital(where.part ? `${where.part} of ${dayWord(where.day)}` : dayWord(where.day)),
        where.scope === 'route' && (where.part && where.day === undefined ? `${capital(where.part)} of the route` : 'Whole route'),
        where.scope === 'here' && 'Near me',
        where.scope === 'view' && 'In this map view',
        where.near && `${where.near.length > 1 ? 'Between' : 'Near'} ${where.near.map(pointLabel).join(' and ')}`,
        where.along && (sameValue(where, NEAREST) ? 'Ahead of me' : where.part ? `${capital(where.part)} of ${pointLabel({ along: where.along })}` : pointLabel({ along: where.along })),
        where.before && `Before ${pointLabel(where.before)}`,
        where.after && `After ${pointLabel(where.after)}`,
    ];
    return words.filter((word): word is string => !!word);
}

/** The words of an opening time, such as "Open now" or "Open on Sunday". */
export function openWords(open: Open | undefined): string[] {
    if (!open) return [];
    if (open.now) return ['Open now'];
    if (open.weekday) return [`Open on ${weekdayWord(open.weekday)}`];
    const day = open.day ?? 'today';
    return [typeof day === 'number' ? `Open on Day ${day}` : `Open ${dayWord(day)}`];
}

function findWords(find: Find | undefined): string[] {
    if (!find) return [];
    if ('name' in find) return [find.name];
    if ('fact' in find) return [factWord(find.fact), ...find.min ? [`At least ${find.min.value} ${find.min.unit}`] : []];
    return [[find.kind, ...find.also ?? []].map(kindWord).join(' or '), ...find.cuisine ? [capital(kindLabel(find.cuisine))] : []];
}

/** The words of each slot, in a fixed order. A slot with no words shows its default. */
export function slotWords(slots: Slots): Record<SlotId, string[]> {
    const radius = slots.radius ? [`Within ${formatDistance(slots.radius.value * 1000)}`] : [];
    const area = slots.find && 'fact' in slots.find && edgeOf(slots.where) ? { ...slots.where, section: true as const } : slots.where;
    return { find: findWords(slots.find), where: [...whereWords(area), ...radius], when: openWords(slots.open) };
}
