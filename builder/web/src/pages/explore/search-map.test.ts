import { describe, expect, it } from 'vitest';
import { kmPerDegree, type Coordinate } from '../../lib/planner/geo';
import type { CatalogFacts, CatalogRecord, FactsPlace } from '../../lib/planner/signed-routes';
import { defaultQuery, find, type Loaded, type Query, type Row } from './search';
import { mapData, mapStart } from './search-map';

const START: Coordinate = [8, 47];
const at = (east: number, north = 0): Coordinate => [START[0] + east / (kmPerDegree * Math.cos(47 * Math.PI / 180)), START[1] + north / kmPerDegree];
const udeg = ([lon, lat]: Coordinate): [number, number] => [Math.round(lon * 1e6), Math.round(lat * 1e6)];

function route(id: number, points: Coordinate[], fields: Partial<CatalogRecord> = {}): CatalogRecord {
    const line = points.map(udeg).flatMap(([lon, lat], i, all) => i ? [lon - all[i - 1][0], lat - all[i - 1][1]] : [lon, lat]);
    return { id, kind: 'hiking', rank: 1, loop: true, length_m: 10_000, ascent_m: 600, descent_m: 600, moving_s: 14_400, hardest: 1, cells: [], line_udeg: line, ...fields };
}

// A loop 5 km east of the start with a small car park at the route, a large one 200 m away and one 2 km away; a lift whose
// top is on a second loop; a summit and a hut on the first loop, a lake on the second.
const places: Record<string, FactsPlace> = {
    n1: { kind: 'parking', size: 'small', at_udeg: udeg(at(5)) },
    n2: { kind: 'parking', size: 'large', at_udeg: udeg(at(5, 0.2)) },
    n3: { kind: 'parking', size: 'small', at_udeg: udeg(at(5, 2)) },
    w4: { kind: 'lift', at_udeg: udeg(at(10)), valley_udeg: udeg(at(8)) },
    n5: { kind: 'peak', at_udeg: udeg(at(6)) },
    n6: { kind: 'hut', at_udeg: udeg(at(6, 1)) },
    w7: { kind: 'lake', at_udeg: udeg(at(10, 1)) },
};
const facts: Record<number, Partial<CatalogFacts>> = {
    1: { parking: [['n1', 0], ['n2', 200], ['n3', 2000]], places: [['n5', 0], ['n6', 20]] },
    2: { lifts: [['w4', 0]], places: [['w7', 40]] },
};
const loaded: Loaded = {
    records: [route(1, [at(5), at(6), at(6, 1), at(5)]), route(2, [at(10), at(11), at(10, 1), at(10)])],
    factsOf: id => facts[id] && { paved_pct: 0, big_road_pct: 0, water_pct: 0, ...facts[id] },
    place: id => places[id],
};
const query = (change: Partial<Query> = {}): Query => ({ ...defaultQuery('2026-07-01'), ...change });

describe('the layers of the markers', () => {
    it('only dims unrelated access points and cables when a route has focus', () => {
        const rows = find(query(), loaded);
        const muted = (hot?: Row) => mapData(rows, query(), hot, loaded.place).features
            .filter(feature => feature.properties!.muted).map(feature => feature.properties!.id ?? feature.properties!.role);
        expect(muted()).toEqual([]);
        expect(muted(rows[0])).toEqual(['w4', 'cable', 'valley']);
        expect(muted(rows[1])).toEqual(['n2']);
    });

    it('separates parking from lifts so the overview can show lifts and the focused car park', () => {
        const roles = (change: Partial<Query>) => mapData(find(query(change), loaded), query(change), undefined, id => places[id]).features
            .map(({ properties }) => `${properties!.role} ${properties!.id ?? ''}`.trim());
        expect(roles({ start: at(5, 2.1), car: true, wishes: { peak: 'nice', 'via:w7': 'nice' } }))
            .toEqual(['parking n1', 'places n5', 'pin w7', 'reach']);
        expect(roles({ wishes: {} })).toEqual(['parking n2', 'lift w4', 'cable', 'valley']);
    });

    it('places the start control at the pin while it overrides the chosen point', () => {
        expect(mapStart(query({ start: START, pin: 'n2' }), loaded.place)).toEqual({ at: places.n2.at_udeg.map(v => v / 1e6), pinned: true });
        expect(mapStart(query({ start: START }), loaded.place)).toEqual({ at: START, pinned: false });
    });
});
