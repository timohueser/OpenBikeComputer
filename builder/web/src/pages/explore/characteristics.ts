import type { Loaded, Row } from './search';

type Route = Pick<Row, 'record' | 'facts'>;

export function summit({ record, facts }: Route, place: Loaded['place']): boolean | null {
    if (!facts) return null;
    if (!facts.places?.length) return false;
    const high = record.profile_m?.reduce<number>((max, h) => Math.max(max, h ?? -Infinity), -Infinity);
    let unknown = false;
    for (const [id, distance] of facts.places) {
        if (distance > 40) continue;
        const peak = place(id);
        if (!peak) unknown = true;
        if (peak?.kind !== 'peak' || !peak.name) continue;
        if (peak.ele_m === undefined || high === undefined || high === -Infinity) unknown = true;
        else if (Math.abs(peak.ele_m - high) <= 60) return true;
    }
    return unknown ? null : false;
}

export const forest = ({ facts }: Route) => facts?.canopy_pct === undefined ? null : facts.canopy_pct >= 60;
export const alongWater = ({ facts }: Route) => facts ? facts.water_pct >= 34 : null;

export const walk = ({ record }: Route) => record.kind === 'hiking' || record.kind === 'foot';

export function ridge(row: Route): boolean {
    const { facts, record } = row;
    const metres = facts?.ridge_m ?? 0;
    return walk(row) && metres >= 1000 && metres * 5 >= record.length_m && (facts?.ridge_longest_m ?? 0) >= 600;
}

// Unknown canopy lies halfway between fully open and fully wooded. Wooded ridges still qualify.
export function ridgeScore({ facts }: Row) {
    return facts!.ridge_m! * (100 - (facts!.ridge_canopy_pct ?? 50)) / 100;
}

export function alpine(row: Route) {
    const { record } = row;
    const metres = record.grades_m?.slice(3, 6).reduce((sum, m) => sum + m, 0) ?? 0;
    return walk(row) && metres >= 500 && metres * 10 >= record.length_m;
}
