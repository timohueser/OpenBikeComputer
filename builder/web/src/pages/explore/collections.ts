import { alongWater, alpine, forest, ridge, ridgeScore, summit, walk } from './characteristics';
import type { Loaded, Row, Sort } from './search';

export interface Collection {
    id: string;
    title: string;
    icon: string;
    description: string;
    rows: Row[];
    count: number;
    cards: Row[];
}

const distinct = (rows: Row[]) => new Set(rows.map(row => row.record.id));

/** All matching shapes survive drill-down. Counts, overlap and previews use the route only once. */
export function collections(rows: Row[], place: Loaded['place'], sort: Sort = 'match'): Collection[] {
    const groups: Collection[] = [];
    function add(id: string, title: string, icon: string, description: string, matches: Row[]) {
        groups.push({ id, title, icon, description, rows: matches, count: distinct(matches).size, cards: [] });
    }
    const hikes = rows.filter(walk);
    add('summit', 'Summit hikes', 'mountain', 'A named peak within 40 m of the route, near its highest elevation', hikes.filter(row => summit(row, place)));
    add('water', 'By the water', 'lake', 'At least a third of the route beside water', rows.filter(alongWater));
    add('easy', 'Easy walks', 'walk', 'T1, up to 10 km and 250 m of ascent', hikes.filter(row => row.record.hardest === 0 && row.length_m <= 10000 && row.ascent_m <= 250));
    const ridges = rows.filter(ridge);
    if (sort === 'match') ridges.sort((a, b) => b.met.length - a.met.length || ridgeScore(b) - ridgeScore(a)
        || b.facts!.ridge_longest_m! - a.facts!.ridge_longest_m! || b.facts!.ridge_m! / b.record.length_m - a.facts!.ridge_m! / a.record.length_m);
    add('ridge', 'Ridge walks', 'mountain', 'At least 1 km on ridges, including a continuous 600 m stretch', ridges);
    add('alpine', 'Alpine hikes', 'ascent', 'At least 500 m and 10% of the route at T4 or harder', hikes.filter(alpine));
    const mtb = rows.filter(row => row.record.kind === 'mtb');
    add('climbs', 'Big climbs', 'ascent', 'At least 600 m of ascent', mtb.filter(row => row.ascent_m >= 600));
    add('short', 'Short loops', 'loop', 'Up to 15 km, finishing where you started', mtb.filter(row => row.shape === 'loop' && row.length_m <= 15000));
    const lifts = hikes.filter(row => row.ascent_m <= 300).flatMap(row => {
        if (row.shape === 'liftUp' || row.shape === 'liftDown') return [row];
        const ways = row.ways.filter(way => way.kind === 'lift' || (way.kind === 'pin' && place(way.place)?.kind === 'lift'));
        return ways.length ? [{ ...row, ways }] : [];
    });
    add('lift', 'Lift-assisted walks', 'lift', 'Take a lift and climb up to 300 m on foot', lifts);
    add('forest', 'Forest trails', 'tree', 'At least 60% of the route in forest', rows.filter(forest));
    return groups;
}

export function previews(groups: Collection[], total: number): Collection[] {
    if (total <= 6) return [];
    const candidates = groups.filter(group => group.count >= 3 && group.count < total * 0.8);
    const reserve = distinct(candidates.filter(group => group.count === 3).flatMap(group => group.rows));
    const used = new Set<number>(), shown: Collection[] = [], previous: Set<number>[] = [];
    for (const group of candidates) {
        const ids = distinct(group.rows);
        if (previous.some(other => [...ids].filter(id => other.has(id)).length >= 0.7 * Math.min(ids.size, other.size))) continue;
        const seen = new Set(used);
        const available = group.rows.filter(({ record }) => {
            if (seen.has(record.id)) return false;
            seen.add(record.id);
            return true;
        });
        const reserved = (row: Row) => Number(reserve.has(row.record.id));
        available.sort((a, b) => b.met.length - a.met.length || reserved(a) - reserved(b));
        if (available.length < 3) continue;
        const objectives = new Set<string>();
        const cards: Row[] = [];
        for (const row of available) {
            const goal = row.record.made?.objective;
            if (goal && objectives.has(goal)) continue;
            if (goal) objectives.add(goal);
            cards.push(row);
            if (cards.length === 3) break;
        }
        if (cards.length < 3) cards.push(...available.filter(row => !cards.includes(row)).slice(0, 3 - cards.length));
        cards.forEach(row => used.add(row.record.id));
        shown.push({ ...group, cards });
        previous.push(ids);
        if (shown.length === 5) break;
    }
    return shown;
}
