// The cross-section of a road, track, path or railway: per side, the points across it from the
// carriageway's edge outward, then the rows of its band. The point placement by cores (cores.ts) and the street
// lamps (lamps.ts) read it.
import { KERB_RISE_M, LIFT_M, marked, MOTORWAYS, PATH, PROFILES, RAIL, RAIL_CODE, ROAD, SETTS, SHOULDER_M, SURFACES, walkOf, type Line } from '../terrain/bins';
import { LEFT, RIGHT } from '../terrain/town';
import { isDeck } from './decks';

const CLASS_NAMES = Object.keys(PROFILES), SURFACE_NAMES = Object.keys(SURFACES) as (keyof typeof SURFACES)[];
export const classOf = (line: Line) => CLASS_NAMES[line.profile];
export const surfaceName = (line: Line) => SURFACE_NAMES[(line.code & 15) - 1];

/** Face materials, as MAT_* of looks.wgsl and details.wgsl: the ground under the face, the stone of a town street, what stands beside a road, and a ground plan piece's water. */
export const MAT = { GROUND: 1, KERB: 2, SIDEWALK: 3, RAIL: 40, RAIL_POST: 41, RAIL_BLOCK: 42, DELI: 44, DELI_BAND: 45, REFLECTOR: 46, WALL: 48, CAP: 49, WATER: 50 } as const;
/** The looks of the ways, as LOOK_* of looks.wgsl. */
export const LOOK = { GIVE_WAY: 15, ZEBRA: 16, ZEBRA_SETT: 17, ZEBRA_PAVERS: 18, ZEBRA_CONCRETE: 19, ASPHALT: 20, MAIN: 21, MOTORWAY: 22, CONCRETE: 23, SETT: 24, PAVERS: 25, GRAVEL: 26, DIRT: 27, TRAIL: 28, BALLAST: 29, STRIPS: 30, TREAD: 31, RISER: 32, SLEEPER: 33, TIMBER: 34, RAIL: 35, RAIL_HEAD: 36, RACK: 37, CABLE: 38, LOG: 39 } as const;
/**
 * Vertex flags, as CF_* of looks.wgsl. SAMPLE: a band's row on the stamped ground. MESH: a band's row or
 * the foot of a cheek of steps under the drawn mesh. FILL, both of these: a backfill's row at its height, or under the drawn mesh where that lies
 * lower. UNDER: a band's row over another way's carriageway, which it passes under. NO_LEFT_LINE, NO_RIGHT_LINE: a
 * carriageway without its edge line on that side, at a junction's mouth.
 */
export const CF = { SAMPLE: 1, MESH: 2, FILL: 3, UNDER: 4, NO_LEFT_LINE: 8, NO_RIGHT_LINE: 16 } as const;

/** How far a paved shoulder lies under the carriageway's edge. */
const SHOULDER_DROP_M = 0.02;
/** The width of the top of a town road's kerb. */
const KERB_TOP_M = 0.16;
/** Ballast spilt past a track's bed. */
export const SPILL_M = 0.35;
/**
 * The band's rows past the road's outer edge: the stamped ground along the road, so its creases run with
 * the road. The last row sinks under the drawn mesh, where the terrain takes over.
 */
const BAND_M = [0.35, 1.0, 2.0], BAND_OUTER_M = 3.2, PATH_BAND_M = [0.3, 0.8], PATH_BAND_OUTER_M = 1.6;

/** A point across a way: metres out from the line, metres up, the material of the face that ends at it, its flags, and whether the far range keeps it. */
export interface Part { a: number; dz: number; mat: number; flags: number; far: boolean }

/** Whether a line gets a corridor: roads, tracks and paths on the ground, and the decks of road bridges. */
export const corridorLine = (line: Line) => ((line.kind === ROAD || line.kind === RAIL || line.kind === PATH) && !line.gallery) || isDeck(line);

/** The look of a line's carriageway, by its class, its surface code and its OSM surface. */
function lookOf(line: Line): number {
    if (line.kind === RAIL || line.code >= RAIL_CODE) return LOOK.BALLAST;
    const tag = line.surface ?? '', name = surfaceName(line), cls = classOf(line);
    if (SETTS.includes(tag)) return LOOK.SETT;
    if (tag === 'paving_stones' || name === 'paving' || cls === 'pedestrian') return LOOK.PAVERS;
    if (tag.startsWith('concrete')) return cls === 'track' ? LOOK.STRIPS : LOOK.CONCRETE;
    if (name === 'gravel') return LOOK.GRAVEL;
    if (name === 'dirt' || name === 'grass') return line.kind === PATH ? LOOK.TRAIL : LOOK.DIRT;
    if (name === 'path') return LOOK.TRAIL;
    return !marked(line) ? LOOK.ASPHALT : MOTORWAYS.includes(cls) ? LOOK.MOTORWAY : LOOK.MAIN;
}

/** The kerb of a town street from the carriageway's edge at `a`, `dz`: its face, bevel and top, the sidewalk, and the edging stone at its outer edge. */
function kerb(a: number, dz: number, walk: number): Part[] {
    const point = (at: number, up: number, mat: number, far = false): Part => ({ a: at, dz: up, mat, flags: 0, far });
    return [
        point(a, dz + 0.1, MAT.KERB), point(a + 0.025, dz + 0.125, MAT.KERB, true), point(a + KERB_TOP_M, dz + 0.125, MAT.KERB), point(a + KERB_TOP_M + 0.01, dz + KERB_RISE_M, MAT.KERB),
        point(a + walk - 0.1, dz + KERB_RISE_M, MAT.SIDEWALK, true), point(a + walk - 0.1, dz + 0.135, MAT.KERB), point(a + walk, dz + 0.135, MAT.KERB), point(a + walk + 0.01, dz + 0.07, MAT.KERB, true),
    ];
}

/** The width of the sidewalk on a side of a line at segment v. */
const walkAt = (line: Line, side: 1 | -1, v: number) => ((line.sidewalks?.[v] ?? 0) & (side > 0 ? LEFT : RIGHT) ? walkOf(line) : 0);

/** The shoulder of a line, which the stamp holds flat. */
export const shoulderOf = (line: Line) => (line.kind === ROAD ? SHOULDER_M[surfaceName(line)] ?? 0 : 0);

/** The points of a side from the carriageway's edge out to the core's outer edge `a`, which the stamp holds flat. */
function core(line: Line, side: 1 | -1, v: number, h: number): { out: Part[]; a: number } {
    const walk = walkAt(line, side, v);
    if (walk > 0) return { out: kerb(h, LIFT_M, walk), a: h + walk };
    if (line.kind === RAIL || line.code >= RAIL_CODE) return { out: [{ a: h + SPILL_M, dz: LIFT_M - SHOULDER_DROP_M, mat: LOOK.BALLAST, flags: 0, far: true }], a: h + SPILL_M };
    const shoulder = shoulderOf(line);
    if (shoulder <= 0) return { out: [], a: h };
    // A paved strip beside a main road, a verge of the ground beside a minor one.
    const look = lookOf(line), paved = look === LOOK.MAIN || look === LOOK.MOTORWAY || look === LOOK.ASPHALT;
    const mat = paved ? look : look === LOOK.CONCRETE || look === LOOK.STRIPS || look === LOOK.SETT || look === LOOK.PAVERS ? LOOK.ASPHALT : MAT.GROUND;
    return { out: [{ a: h + shoulder, dz: LIFT_M - SHOULDER_DROP_M, mat, flags: 0, far: true }], a: h + shoulder };
}

/**
 * One side of a line, side 1 its left and -1 its right, in metres out from its middle: the points past the
 * carriageway's edge, then the band, and `edge`, the core's outer edge where the band starts. A deck has no band.
 */
export function sideOf(line: Line, side: 1 | -1, v: number, h: number): { parts: Part[]; edge: number } {
    const { out, a } = core(line, side, v, h), path = line.kind === PATH, rows = path ? PATH_BAND_M : BAND_M;
    if (isDeck(line)) return { parts: out, edge: a };
    rows.forEach((d, row) => out.push({ a: a + d, dz: 0, mat: MAT.GROUND, flags: CF.SAMPLE, far: row === 0 }));
    out.push({ a: a + (path ? PATH_BAND_OUTER_M : BAND_OUTER_M), dz: 0, mat: MAT.GROUND, flags: CF.MESH, far: true });
    return { parts: out, edge: a };
}
