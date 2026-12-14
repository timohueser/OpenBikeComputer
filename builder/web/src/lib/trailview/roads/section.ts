// Widths used for placement before a ground plan is available.
import { PATH, RAIL, RAIL_CODE, ROAD, SHOULDER_M, surfaceName, walkOf, type Line } from '../terrain/bins';
import { LEFT, RIGHT } from '../terrain/town';

/** Ballast spilt past a track's bed. */
export const SPILL_M = 0.35;

/** Metres past the core. The first and last sampled rows stand on the stamped ground, the outer row under the mesh. */
const ROAD_BAND = { first: 0.35, last: 2, outer: 3.2 }, PATH_BAND = { first: 0.3, last: 0.8, outer: 1.6 };
export const bandOf = (kind: number) => kind === PATH ? PATH_BAND : ROAD_BAND;

export const shoulderOf = (line: Line) => (line.kind === ROAD ? SHOULDER_M[surfaceName(line)] ?? 0 : 0);

/** Side 1 is left along the source line, even when approaching a junction in reverse. */
export const walkWidth = (line: Line, side: 1 | -1, v: number) => ((line.sidewalks?.[v] ?? 0) & (side > 0 ? LEFT : RIGHT) ? walkOf(line) : 0);

export function edgeOf(line: Line, side: 1 | -1, v: number, h: number): number {
    const walk = walkWidth(line, side, v);
    return h + (walk || (line.kind === RAIL || line.code >= RAIL_CODE ? SPILL_M : shoulderOf(line)));
}
