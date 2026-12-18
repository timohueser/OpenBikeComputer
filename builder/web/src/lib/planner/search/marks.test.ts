import { describe, expect, it } from 'vitest';
import { scan, suggest, typing } from '../../ui/search-bar/read';
import { areasAndTimes, placeSpans, PLANNER_WORDS, saysNearest, type Mark } from './marks';
import { NEAREST, requestOf } from './slots';

/** Each marked phrase of a text with the label and the slot of its value. */
const marked = (text: string) => scan(text, PLANNER_WORDS).flatMap(part => part.kind === 'value' ? [[text.slice(part.from, part.to), (part.value as Mark).label, part.value.slot]] : []);
/** The slots after the marked values of a text, in their order. */
const applied = (text: string) => scan(text, PLANNER_WORDS).reduce((slots, part) => part.kind === 'value' ? part.value.set(slots) : slots, {});

describe('the words of the planner search', () => {
    it('marks the kinds, the facts, the days with their parts and the opening times of the examples', () => {
        expect(marked('drinking water in the middle of day 1')).toEqual([['drinking water', 'Drinking water', 'find'], ['middle', 'Middle', 'where'], ['day 1', 'Day 1', 'where']]);
        expect(marked('climbs over 300 m on day 2')).toEqual([['climbs', 'Climbs', 'find'], ['day 2', 'Day 2', 'where']]);
        expect(marked('supermarket open now')).toEqual([['supermarket', 'Supermarket', 'find'], ['open now', 'Open now', 'when']]);
        expect(marked('a cafe open on Sundays near me')).toEqual([['cafe', 'Cafe', 'find'], ['open on Sundays', 'Open on Sunday', 'when'], ['near me', 'Near me', 'where']]);
    });

    it('marks an action as the label of "Find", and "the next" of a place as the nearest one ahead, not a stretch', () => {
        expect(marked('route to the next supermarket')).toEqual([['route to', 'Route to', 'find'], ['next', 'Ahead of me', 'where'], ['supermarket', 'Supermarket', 'find']]);
        expect(applied('route to the next supermarket')).toEqual({ act: 'route', find: { kind: 'supermarket' }, where: NEAREST });
        expect(marked('add a stop at a bakery')).toEqual([['add a stop at', 'Add a stop at', 'find'], ['bakery', 'Bakery', 'find']]);
        expect(marked('sleep at a campsite')).toEqual([['sleep at', 'End the day at', 'find'], ['campsite', 'Campsite', 'find']]);
        expect(saysNearest('the closest cafe')).toBe(true);
        // Only before a kind of place: "the next 20 km" is a stretch, which the query model reads.
        for (const text of ['campsite next to a lake', 'bakery open next sunday', 'water in the next twenty km', 'water in the next 20 km', 'next week'])
            expect(saysNearest(text), text).toBe(false);
        // "Next Sunday" alone goes to the query model.
        expect(areasAndTimes('next sunday')).toBeUndefined();
    });

    it('puts a part and a day of a sentence together in one search area', () => {
        expect(applied('in the middle of day 1')).toEqual({ where: { day: 1, part: 'middle' } });
        expect(applied('second day, at the end')).toEqual({ where: { day: 2, part: 'end' } });
        expect(applied('the end of the route')).toEqual({ where: { scope: 'route', part: 'end' } });
        expect(applied('tonight')).toEqual({ where: { day: 'today', part: 'end' } });
    });

    it('reads with no model only a sentence of areas and times whose other words carry no meaning', () => {
        expect(areasAndTimes('on day 2, open now')?.map(mark => mark.label)).toEqual(['Day 2', 'Open now']);
        expect(areasAndTimes('end of day 2')?.map(mark => mark.label)).toEqual(['End', 'Day 2']);
        expect(areasAndTimes('in the middle of day 1')?.map(mark => mark.label)).toEqual(['Middle', 'Day 1']);
        for (const text of ['open tomorrow', 'open on day 2', 'after day 2', 'between day 1 and day 2', 'water on day 2', 'day 1 or day 2',
            'tonight and tomorrow', 'over day 2', 'around day 2', 'day 2 near me']) expect(areasAndTimes(text), text).toBeUndefined();
        // An exact term wins over a plural of another: each morning, not the start of a day.
        expect(marked('mornings')).toEqual([['mornings', 'Near start · every day', 'where']]);
    });
});

describe('local planner vocabulary', () => {
    it.each([
        ['drinking water', 'food', 'pizza', 'middle of day 2', 'open now', 'open on Sundays'],
        ['Trinkbrunnen', 'Essen', 'Pizzerien', 'Mitte des zweiten Tages', 'jetzt geöffnet', 'Sonntags geöffnet'],
        ['eau potable', 'déjeuner', 'pizzas', 'milieu du deuxième jour', 'ouvert maintenant', 'ouvert le dimanche'],
        ['acqua potabile', 'pranzo', 'pizzerie', 'metà della seconda tappa', 'aperta adesso', 'aperto domenica'],
    ])('offers and marks %s, %s and %s with a section and an opening time', (water, food, pizza, section, now, sunday) => {
        for (const [term, kind] of [[water, 'drinking_water'], [food, 'food'], [pizza, 'pizza']]) {
            const prefix = term.slice(0, -1);
            const fragment = prefix.slice(typing(prefix, PLANNER_WORDS));
            expect(suggest(fragment, PLANNER_WORDS).map(choice => choice.set({}))).toContainEqual({ find: { kind } });
            expect(applied(term)).toEqual({ find: { kind } });
        }
        expect(areasAndTimes(`${section}, ${now}`)?.reduce((slots, mark) => mark.set(slots), {}))
            .toEqual({ where: { day: 2, part: 'middle' }, open: { now: true } });
        expect(applied(sunday)).toEqual({ open: { weekday: 'sun' } });
    });

    it('agrees with the model-free interpreter about cuisine, nearby and the nearest ahead on a route', async () => {
        const { interpret } = await import(new URL('../../../../../../planner/search/web/phrases.mjs', import.meta.url).href);
        for (const text of ['Döner', 'pizza', 'Pizzerien', 'pizzerie', 'next cafe', 'nächster Supermarkt', 'prochaine gare',
            'prossima stazione', 'cafe nearby', 'Café in der Nähe', 'café près de moi', 'caffè vicino a me']) {
            const submitted = interpret(text, { routed: true }).request;
            expect(submitted.type, text).toBe('places');
            expect(requestOf(applied(text)), text).toEqual(submitted);
        }
        for (const text of ['next 20 miles', 'nächsten 2 Kilometern', 'prochains 4 kilomètres', 'prossimi 5 chilometri']) {
            expect(saysNearest(text), text).toBe(false);
            expect(areasAndTimes(text), text).toBeUndefined();
            expect(text.slice(typing(text, PLANNER_WORDS))).toMatch(/^\d/);
        }
    });

    it('keeps corrections optional, rejects invented inflections and respects word boundaries', () => {
        expect(suggest('restaurrant', PLANNER_WORDS)[0].set({})).toEqual({ find: { kind: 'restaurant' } });
        for (const text of ['restaurrant', 'Brunnens', 'giorno zwei', 'Tag two', 'Wasserburg', '東京', 'Wasserstraße 12']) {
            expect(marked(text), text).toEqual([]);
        }
        expect(marked('Cafe\u0301s')).toEqual([['Cafe\u0301s', 'Cafe', 'find']]);
        expect(marked('Straßensperrungen')).toEqual([['Straßensperrungen', 'Closures', 'find']]);
        expect(marked('Brunnen')).toEqual([['Brunnen', 'Fountain', 'find']]);
        for (const text of ['Brunnen', 'La Tour', 'Frankfurt an der Oder', 'après le deuxième jour', 'nach Tag 2', 'dopo la seconda tappa'])
            expect(areasAndTimes(text), text).toBeUndefined();
    });

    it('keeps a possible literal intact, including a connector or a category within a proper name', () => {
        expect(placeSpans('  ')).toEqual([]);
        for (const text of ['Brunnen', 'Frankfurt an der Oder', 'Dorfstrasse 5, 6390 Engelberg', 'Café de Flore',
            'Brunnen am Markt', 'Route du Café', 'Berlin Mitte', '東京 駅', 'Meiringen station', 'restaurants near me', 'Restaurants in der Nähe', 'water on day 1']) {
            expect(placeSpans(text), text).toEqual([{ from: 0, to: text.length }]);
        }
    });

    it('locates an embedded place in UTF-16 and leaves the rest of the sentence untouched', () => {
        expect(placeSpans('restaurants in Le Dimanche')[1]).toEqual({ from: 15, to: 26 });
        const text = '🍕 restaurants in Brunnen open now';
        expect(placeSpans(text)).toEqual([{ from: 0, to: 34 }, { from: 18, to: 25 }]);
        for (const lead of ['restaurants in', 'Restaurants in der Nähe von', 'restaurants près de', 'ristoranti vicino a']) {
            const name = 'Zu\u0308rich  HB, 1';
            const original = `  ${lead}  ${name} open now  `;
            const [, { from, to }] = placeSpans(original);
            expect(original.slice(from, to)).toBe(name);
            expect(original.slice(0, from) + 'Zürich' + original.slice(to)).toBe(`  ${lead}  Zürich open now  `);
        }
    });
});
