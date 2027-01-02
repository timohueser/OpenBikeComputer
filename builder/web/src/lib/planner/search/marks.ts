/** Local highlights and optional completions. The submitted text and mapped evidence decide intent. */
import marks from '../../../../../../planner/search/query/marks.json' with { type: 'json' };
import { capital } from '../../format';
import { fold, scan, type Table, type Value } from '../../ui/search-bar/read';
import { placeIcon } from '../poi-kinds';
import { category } from './presentation';
import { ACTS, factIcon, factWord, kindWord, NEAREST, openWords, whereWords, withAct, type Act, type SlotId, type Slots } from './slots';
import type { QueryDay, Where } from './types';

/** A value of some words: a change of the slots. `kind` is the kind of a search area or an opening time, or `place` for a
 * kind of place. */
export interface Mark extends Value { slot: SlotId; kind?: 'place' | 'day' | 'part' | 'scope' | 'open'; set: (slots: Slots) => Slots }

export const kindMark = (kind: string): Mark =>
    ({ label: kindWord(kind), slot: 'find', kind: 'place', icon: 'search', path: placeIcon(category(kind), kind), set: slots => ({ ...slots, find: { kind } }) });
export const factMark = (fact: string): Mark => ({ label: factWord(fact), slot: 'find', icon: factIcon(fact), set: slots => ({ ...slots, find: { fact } }) });
const actMark = (act: Act): Mark => ({ label: ACTS[act].label, slot: 'find', icon: ACTS[act].icon, set: slots => withAct(slots, act) });

/** A search area from a day, a part or a scope, which the other words of a sentence complete: "middle" and "day 1" give
 * the middle of day 1, and a part with no day is a part of the route. */
function area(kind: 'day' | 'part' | 'scope', label: string, icon: string, place: (where: Where | undefined) => Where): Mark {
    return { label, slot: 'where', kind, icon, set: slots => ({ ...slots, where: place(slots.where) }) };
}
export const dayMark = (day: QueryDay, part?: string) => area('day', whereWords({ day, part })[0], 'calendar', where => {
    const kept = part ?? where?.part;
    return kept ? { day, part: kept, ...!part && where?.section ? { section: true } : {} } : { day };
});
const partMark = (part: string) =>
    area('part', capital(part), 'route', where => ({ ...where?.day !== undefined ? { day: where.day } : { scope: 'route' }, part, ...part === 'start' ? { section: true } : {} }));
export const scopeMark = (scope: string) => area('scope', whereWords({ scope })[0], scope === 'here' ? 'locate' : scope === 'view' ? 'fit' : 'route',
    where => scope === 'route' && where?.part && where.day === undefined ? { scope, part: where.part, ...where.section ? { section: true } : {} } : { scope });

const when = (open: NonNullable<Slots['open']>): Mark =>
    ({ label: openWords(open)[0], slot: 'when', kind: 'open', icon: open.now ? 'clock' : 'calendar', set: slots => ({ ...slots, open }) });
export const OPEN_NOW = when({ now: true });
/** "The next supermarket": the nearest one ahead on the route. */
const NEAREST_MARK = area('scope', whereWords(NEAREST)[0], 'locate', () => NEAREST);

const wordKey = (word: string) => word.replace(/[’‘`]/g, "'").replace(/ß/g, 'ss').replace(/œ/g, 'oe').replace(/æ/g, 'ae').replace(/([a-z])[\u0300-\u036f]+/g, '$1');

function table(): Table<Mark> {
    const phrases: Table<Mark>['phrases'] = [];
    const add = (terms: string[], value: Mark) => phrases.push(...terms.map(words => ({ words, value })));
    for (const [act, terms] of Object.entries(marks.action)) add(terms, actMark(act as Act));
    for (const [fact, terms] of Object.entries(marks.stretch)) add(terms, factMark(fact));
    for (const [kind, terms] of Object.entries(marks.kind)) add(terms, kindMark(kind));
    for (const [part, terms] of Object.entries(marks.part)) add(terms, partMark(part));
    for (const [key, terms] of Object.entries(marks.day)) {
        const [day, part] = key.split(' ');
        add(terms, dayMark(day as QueryDay, part));
    }
    for (const { ordinal, number, nouns } of marks.days) {
        for (const [n, terms] of Object.entries(ordinal)) add(terms.flatMap(term => nouns.map(noun => `${term} ${noun}`)), dayMark(Number(n)));
        for (const [n, terms] of Object.entries(number)) add(terms.flatMap(term => nouns.map(noun => `${noun} ${term}`)), dayMark(Number(n)));
    }
    for (const [scope, terms] of Object.entries(marks.scope)) add(terms, scopeMark(scope));
    add(marks.now.now, OPEN_NOW);
    for (const [weekday, terms] of Object.entries(marks.weekday)) add(terms, when({ weekday }));
    const nouns = marks.days.flatMap(day => day.nouns).join('|');
    return {
        phrases, starts: [], units: marks.units, not: [], glue: marks.glue, wordKey,
        patterns: [
            { match: new RegExp(`^(?:${nouns})\\s+(\\d{1,2})(?![\\p{L}\\d])`, 'u'), values: ([, n]) => [dayMark(Number(n))] },
            // Only before a kind of place: "next to", "next Sunday" and "the next 20 km" are other things.
            { match: new RegExp(`^(?:${marks.nearest.join('|')})(?![\\p{L}\\d])`, 'u'), values: match => placeFollows(match.input.slice(match[0].length)) ? [NEAREST_MARK] : [] },
        ],
    };
}
/** The words of the planner search for the reader of the text field. */
export const PLANNER_WORDS = table();

/** Possible place lookups, as half-open UTF-16 ranges. A category or connector may itself belong to a name,
 * so always offer the complete text. Only a leading category and an explicit locality link give a second range. */
export function placeSpans(text: string) {
    const from = text.length - text.trimStart().length, to = text.trimEnd().length;
    if (from >= to) return [];
    const embedded = embeddedPlace(text);
    return embedded ? [{ from, to }, embedded.span] : [{ from, to }];
}

/** Keep the marked category and time with a chosen locality so Enter can use its exact coordinates. */
export function embeddedPlace(text: string) {
    const parts = scan(text, PLANNER_WORDS);
    const head = parts.find(part => /[\p{L}\p{N}]/u.test(text.slice(part.from, part.to)));
    if (head?.kind !== 'value' || head.value.kind !== 'place') return;
    const link = locality.exec(fold(text.slice(head.to)));
    if (!link || areasAndTimes(text.slice(head.to))) return;
    const start = head.to + link[0].length;
    const last = parts.at(-1)!;
    const when = last.kind === 'value' && last.value.kind === 'open' && last.from > start && /\s/.test(text.slice(last.from, last.to))
        ? last.value : undefined;
    const end = (when ? text.slice(0, last.from) : text).trimEnd().length;
    if (start < end) return { span: { from: start, to: end }, kind: head.value, when };
}
const locality = new RegExp(`^\\s+(?:${marks.locality.map(term => term.replaceAll(' ', '\\s+')).join('|')})\\s+`, 'u');

/** A text says "the next" or "the nearest" of a place: the query model reads these words as no search area. */
export const saysNearest = (text: string) => scan(text, PLANNER_WORDS).some(part => part.kind === 'value' && part.value === NEAREST_MARK);

const STOP = new Set(marks.stop);
// Looking ahead for a category must not recursively look ahead for another “next”.
const withoutPatterns = { ...PLANNER_WORDS, patterns: [] };
/** A folded text starts with a kind of place, after words that carry no meaning. */
function placeFollows(text: string): boolean {
    const next = scan(text, withoutPatterns).find(part => part.kind !== 'glue' || !STOP.has(text.slice(part.from, part.to)));
    return next?.kind === 'value' && next.value.kind === 'place';
}
/** Two values that one search area or opening time cannot hold together: two of one kind, or a scope and a day. A part
 * goes with a day or a scope. */
const clash = (a: Mark, b: Mark) => a.kind === b.kind || (a.kind === 'scope' && b.kind === 'day') || (a.kind === 'day' && b.kind === 'scope');
/** The marks of a sentence of only search areas and opening times whose other words carry no meaning, which the page can
 * read with no model; undefined for any other sentence, such as one with "after" or two days. */
export function areasAndTimes(text: string): Mark[] | undefined {
    const found: Mark[] = [];
    for (const part of scan(text, PLANNER_WORDS)) {
        const words = fold(text.slice(part.from, part.to));
        if (part.kind === 'value' && part.value.slot !== 'find' && !found.some(mark => clash(mark, part.value))) found.push(part.value);
        else if (part.kind !== 'glue' || !(STOP.has(words) || /^[,;.!?]$/.test(words))) return undefined;
    }
    return found.length ? found : undefined;
}

/** The values that riders often add next: a thing to find, then a day, the opening time and a search area. */
export function oftenNext(slots: Slots, days: number): Mark[] {
    const { find, where, radius, open } = slots;
    if (!find) return [kindMark('water'), kindMark('food'), kindMark('sleep'), factMark('climb')];
    if ('name' in find) return [];
    const free = !where && !radius;
    return [free && days > 1 && dayMark(1), 'kind' in find && !open && OPEN_NOW, free && scopeMark('here'), free && scopeMark('route')]
        .filter((mark): mark is Mark => !!mark);
}
