import { expect, it } from 'vitest';
import { lastVotes, letterPlaces, profileOf, runs, shownRoutes, stripes, tallies, trace, viewAlong, voteOf, type ArenaRoute, type Engine, type Pair } from './arena';

const route = (engine: Engine, line: ArenaRoute['line'] = [[8, 47, 400], [8.01, 47, 500]]): ArenaRoute => ({ engine, km: 1, up: 100, down: 0, line });
const pair = (id: string, engines: [Engine, Engine] = ['new', 'brouter']): Pair =>
    ({ id, activity: 'hiking', from: 'Here', to: 'There', routes: [route(engines[0]), route(engines[1])] });

it('shows a pair in the same order at each visit, and about half of the pairs in the other order', () => {
    const pairs = Array.from({ length: 200 }, (_, i) => pair(`hiking-central-${i}`));
    const first = pairs.map(one => shownRoutes('one', one)[0].engine);
    expect(pairs.map(one => shownRoutes('one', one)[0].engine)).toEqual(first);
    expect(pairs.map(one => shownRoutes('two', one)[0].engine)).not.toEqual(first);
    const swapped = first.filter(engine => engine === 'brouter').length;
    expect(swapped).toBeGreaterThan(75);
    expect(swapped).toBeLessThan(125);
});

it('resolves an answer to the engine that the page showed under that letter', () => {
    for (const id of ['p1', 'p2', 'p3', 'p4']) {
        const one = pair(id), [a, b] = shownRoutes('one', one);
        expect(voteOf('one', one, 'a', ' steep ')).toEqual({
            round: 'one', pair: id, activity: 'hiking', pick: 'a', winner: a.engine, engines: ['new', 'brouter'], shown: [a.engine, b.engine], note: 'steep',
        });
        expect(voteOf('one', one, 'b', '').winner).toBe(b.engine);
        expect(voteOf('one', one, 'same', '').winner).toBe('same');
    }
});

it('counts the last vote on each pair of the round, whatever the order of the engines', () => {
    const win = (id: string, engine: Engine, engines?: [Engine, Engine]) => {
        const one = pair(id, engines);
        return voteOf('one', one, shownRoutes('one', one)[0].engine === engine ? 'a' : 'b', '');
    };
    const votes = [win('p1', 'brouter'), win('p1', 'new'), win('p2', 'brouter', ['brouter', 'new']), win('p3', 'today', ['today', 'new']),
        voteOf('one', pair('p4'), 'same', ''), voteOf('one', pair('p5'), 'bad', ''), voteOf('two', pair('p6'), 'bad', '')];
    expect(tallies(lastVotes(votes, 'one').values())).toEqual([
        { activity: 'hiking', engines: ['new', 'brouter'], wins: [1, 1], same: 1, bad: 1 },
        { activity: 'hiking', engines: ['new', 'today'], wins: [0, 1], same: 0, bad: 0 },
    ]);
});

it('gives both lines the same stripes where they share a road, and each its own colour and letter where it goes alone', () => {
    // Both run east for 760 m; then B leaves to the north.
    const [a, b] = trace([route('new', [[8, 47, 0], [8.02, 47, 0]]), route('brouter', [[8, 47.00005, 0], [8.01, 47.00005, 0], [8.01, 47.02, 0]])]);
    const [ofA, ofB] = [stripes(a, 'A', ['A', 'B'], 0.2), stripes(b, 'B', ['A', 'B'], 0.2)];
    expect(runs(a.line, ofA).map(run => run.colour)).toEqual(['A', 'B', 'A', 'B', 'A']);
    expect(runs(b.line, ofB).map(run => run.colour)).toEqual(['A', 'B', 'A', 'B']);
    expect(ofB.slice(0, 70)).toEqual(ofA.slice(0, 70));
    expect(runs(a.line, ofA).at(-1)!.coordinates.at(-1)).toEqual([8.02, 47]);
    expect(letterPlaces(a, 0.5)).toEqual([[expect.closeTo(8.015, 3), 47]]);
    expect(letterPlaces(b, 0.5)).toEqual([[8.01, expect.closeTo(47.01, 3)]]);
});

it('looks along a line from above a point of it', () => {
    const one = route('new', [[8, 47, 400], [8.02, 47, 500]]), [a] = trace([one, route('brouter', [[8, 46, 0], [8, 46.01, 0]])]);
    expect(viewAlong(a, profileOf(one), letterPlaces(a, 0.5)[0])).toEqual({
        lat: 47, lon: expect.closeTo(8.01, 3), heading: expect.closeTo(90, 3), pitch: -20, mode: 'fly', height: expect.closeTo(510, 0),
    });
});

it('reads the height at each step of a route and at its end', () => {
    const { heights, length } = profileOf(route('new', [[8, 47, 400], [8, 47.001, 500]]));
    expect(length).toBeCloseTo(111.2, 1);
    expect(heights.map(height => Math.round(height!))).toEqual([400, 445, 490, 500]);
});
