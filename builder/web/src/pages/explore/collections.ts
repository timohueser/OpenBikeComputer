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

const walk = ({ record }: Row) => record.kind === 'hiking' || record.kind === 'foot';
const distinct = (rows: Row[]) => new Set(rows.map(row => row.record.id));

function summit({ record, facts }: Row, place: Loaded['place']) {
    if (!record.profile_m || !facts?.places) return false;
    const high = record.profile_m.reduce<number>((max, h) => Math.max(max, h ?? -Infinity), -Infinity);
    return facts.places.some(([id, distance]) => {
        if (distance > 40) return false;
        const peak = place(id);
        return peak?.kind === 'peak' && peak.name && peak.ele_m !== undefined && Math.abs(peak.ele_m - high) <= 60;
    });
}

export function ridge(row: Row): boolean {
    const { facts, record } = row;
    const metres = facts?.ridge_m ?? 0;
    return walk(row) && metres >= 1000 && metres * 5 >= record.length_m && (facts?.ridge_longest_m ?? 0) >= 600;
}

// Unknown canopy lies halfway between fully open and fully wooded. Wooded ridges still qualify.
function ridgeScore({ facts }: Row) {
    return facts!.ridge_m! * (100 - (facts!.ridge_canopy_pct ?? 50)) / 100;
}

function alpine({ record }: Row) {
    const metres = record.grades_m?.slice(3, 6).reduce((sum, m) => sum + m, 0) ?? 0;
    return metres >= 500 && metres * 10 >= record.length_m;
}

/** All matching shapes survive drill-down. Counts, overlap and previews use the route only once. */
export function collections(rows: Row[], place: Loaded['place'], sort: Sort = 'match'): Collection[] {
    const groups: Collection[] = [];
    function add(id: string, title: string, icon: string, description: string, matches: Row[]) {
        groups.push({ id, title, icon, description, rows: matches, count: distinct(matches).size, cards: [] });
    }
    const hikes = rows.filter(walk);
    add('summit', 'Summit hikes', 'mountain', 'A named peak within 40 m of the route, near its highest elevation', hikes.filter(row => summit(row, place)));
    add('water', 'By the water', 'lake', 'At least a third of the route beside water', rows.filter(row => (row.facts?.water_pct ?? 0) >= 34));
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
    add('forest', 'Forest trails', 'tree', 'At least 60% of the route in forest', rows.filter(row => (row.facts?.canopy_pct ?? 0) >= 60));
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
