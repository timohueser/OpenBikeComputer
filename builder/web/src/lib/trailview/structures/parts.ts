// Bridge construction and the tunnel parts of a node, from the part records of its feature tile (`tunnel-end`, `tunnel-tube`): their meshes,
// the boxes in which the ground does not draw, the floor segments and the rings that the parts take from the ground.
// host/obc-trailview-parts builds them, as WASM that this module inlines as a data: URL, so it loads the same way in a
// stamp worker and in the Node bake.
import wasm from './pkg/obc_trailview_parts_bridge_bg.wasm?url&inline';
import { built, deck, deck_walks, footprints as footprintsOf, initSync, meshes, near_volumes as nearVolumes, volumes } from './pkg/obc_trailview_parts_bridge';
import type { Feature } from '../stream/features';
import { classPaint, headWays, isPath, metresPerUnit, RAIL_CODE, surfaceName, TUNNEL, worldPoint, type Line, type PartStamps } from '../terrain/bins';
import type { Node } from '../terrain/lod';
import type { StructureMesh } from './mesh';

let ready = false;

/** Starts the bridge on the first call. */
function bridge(): void {
    if (ready) return;
    initSync({ module: Uint8Array.from(atob(wasm.slice(wasm.indexOf(',') + 1)), c => c.charCodeAt(0)) });
    ready = true;
}

export function deckWalks(data: number[], arms: number[]): Float64Array {
    bridge();
    return deck_walks(Float64Array.from(data), Float64Array.from(arms));
}

/** The storey line's build and planks from the same tags, before its cell exists. */
export function deckMaterial(line: Pick<Line, 'bridge' | 'profile' | 'code'>) {
    bridge();
    const tags = line.bridge!, covered = tags.bridge === 'covered', path = isPath(line), rail = line.code >= RAIL_CODE;
    const sidewalk = tags.footway === 'sidewalk' && tags.material !== 'wood' && tags['bridge:material'] !== 'wood';
    const bits = deck(tags['bridge:structure'] ?? '', covered, path, rail, surfaceName(line), sidewalk);
    const build = (['concrete', 'timber', 'steel'] as const)[bits & 3];
    return { build, planks: !!(bits & 4), covered, rail, parapets: !!(bits & 8) };
}

/** The part records of each tile as the bridge's JSON holds them, made once; null for a tile without part records. */
const records = new WeakMap<Feature[], string | null>();

function recordsOf(list: Feature[], tile: Node): string | null {
    let known = records.get(list);
    if (known !== undefined) return known;
    const ends: object[] = [], chords: object[] = [];
    for (const { kind, tags, parts } of list) {
        for (const { xy, z } of kind === 'tunnel-end' || kind === 'tunnel-tube' ? parts : []) {
            if (!z) continue;
            if (kind === 'tunnel-end') ends.push({ at: worldPoint(tile, xy, 0), z: z[0], tags });
            else chords.push({ a: [...worldPoint(tile, xy, 0), z[0]], b: [...worldPoint(tile, xy, 1), z[1]], tags, ...lanePaint(tags) });
        }
    }
    known = ends.length || chords.length ? `"ends":${JSON.stringify(ends)},"chords":${JSON.stringify(chords)}` : null;
    records.set(list, known);
    return known;
}

/** The surface code and the lines of each lane of a chord, by the rows `class` and `surface` (`-` for no surface). */
function lanePaint(tags: Record<string, string>): { code: number[]; marked: boolean[] } {
    const surfaces = tags.surface?.split(' ');
    const paints = tags.class.split(' ').map((cls, i) => classPaint(cls, surfaces && surfaces[i] !== '-' ? surfaces[i] : undefined));
    return { code: paints.map(p => p.code), marked: paints.map(p => p.marked) };
}

/** A node's square [x0, y0, x1, y1] in world units, as the bridge reads it. */
const squareOf = ({ level, x, y }: Node) => [x, y, x + 1, y + 1].map(v => v * 2 ** (30 - level));

/**
 * The input of the bridge for `node` of its feature tile: the node's square and the tile's part records in world
 * units, each chord with the surface code and the lines of a way of each lane's class and surface; null for a tile
 * without part records.
 */
export function partInput(list: Feature[], tile: Node, node: Node): string | null {
    const parts = recordsOf(list, tile);
    return parts && `{"square":${JSON.stringify(squareOf(node))},${parts}}`;
}


/** The meshes of the parts that the input's square draws; null with none. */
export function partMeshes(input: string): StructureMesh | null {
    bridge();
    const out = meshes(input), n = out[0];
    return out.length > 1 ? { vertices: out.slice(1, 1 + n).buffer, indices: out.slice(1 + n) } : null;
}

/** The volumes of each tile's built parts, as `volumes` of the bridge gives them, made once; null for a tile without part records. */
const tileVolumes = new WeakMap<Feature[], Float64Array | null>();

/**
 * The boxes (`BOX` of obc-trailview-parts, `BOX` words each) and the floor segments (`FLOOR` words) of the parts near the square
 * of `node`, from the volumes of its feature tile; null for a tile without part records.
 */
export function partVolumes(list: Feature[], tile: Node, node: Node): { boxes: Float64Array<ArrayBuffer>; floors: Float64Array<ArrayBuffer> } | null {
    bridge();
    let all = tileVolumes.get(list);
    if (all === undefined) {
        const input = partInput(list, tile, tile);
        tileVolumes.set(list, (all = input ? volumes(input) : null));
    }
    if (!all) return null;
    const out = nearVolumes(Float64Array.from(squareOf(node)), all), n = out[0];
    return { boxes: out.slice(1, 1 + n), floors: out.slice(1 + n) };
}

/** The ring that each built part of the input takes from the ground, its points x, y in world units. */
export function footprints(input: string): number[][] {
    bridge();
    const out = footprintsOf(input), rings: number[][] = [];
    for (let at = 1; rings.length < out[0]; at += 1 + 2 * out[at]) rings.push(Array.from(out.subarray(at + 1, at + 1 + 2 * out[at])));
    return rings;
}

/** The cover over a part starts this far past its collar (`need` of obc-trailview-parts). */
const COVER_START_M = 1;

const stamped = new WeakMap<Feature[], PartStamps>();

/** The metres along a line. */
const lengthOf = (line: Line) => line.z.slice(1).reduce((sum, _, v) => sum + Math.hypot(line.xy[2 * v + 2] - line.xy[2 * v], line.xy[2 * v + 3] - line.xy[2 * v + 1]) * metresPerUnit(line.xy[2 * v + 3]), 0);

/**
 * What the parts of a tile stamp with the ground plan (`PartStamps` of bins.ts), made once. A tunnel line of a chain that
 * draws as parts stamps nothing from the end vertex of each way that enters a head (`shift` metres before the opening)
 * to the start of the head's cover, its longest `collar` + COVER_START_M past the opening, along the chain into its next
 * line: there the ground is the ground of the ground plan that the bake's measure read to fit the parts.
 */
export function partStamps(list: Feature[], tile: Node, lines: Line[]): PartStamps {
    const known = stamped.get(list);
    if (known) return known;
    const input = partInput(list, tile, tile);
    const out: PartStamps = { built: new Set(), stops: new Map(), taken: input ? footprints(input) : [] };
    stamped.set(list, out);
    if (!input) return out;
    const vertex = (line: Line, v: number) => `${line.xy[2 * v]},${line.xy[2 * v + 1]}`;
    // The ends of the built tunnel lines at each vertex.
    const at = new Map<string, [Line, number][]>();
    for (const line of lines) {
        if (line.kind !== TUNNEL || !line.parts || !built(line.parts)) continue;
        out.built.add(line);
        for (const end of [0, 1]) {
            const key = vertex(line, end ? line.z.length - 1 : 0);
            (at.get(key) ?? at.set(key, []).get(key)!).push([line, end]);
        }
    }
    const stop = (line: Line, end: number, metres: number) => {
        for (;;) {
            const stops = out.stops.get(line) ?? [0, 0];
            stops[end] = Math.max(stops[end], metres);
            out.stops.set(line, stops);
            metres -= lengthOf(line);
            const next = at.get(vertex(line, end ? 0 : line.z.length - 1))?.filter(([other]) => other !== line);
            if (metres <= 0 || next?.length !== 1) return;
            [line, end] = next[0];
        }
    };
    for (const { kind, tags } of list) {
        // A seam has no way that enters it.
        if (kind !== 'tunnel-end' || !tags.way) continue;
        // Per way that enters the head its shift; the longest collar of the head's holes.
        const shifts = tags.shift.split(' ').map(Number), collar = Math.max(...tags.collar.split(' ').map(Number));
        headWays(tags.way).forEach((key, w) => {
            for (const [line, end] of at.get(key) ?? []) stop(line, end, shifts[w] + collar + COVER_START_M);
        });
    }
    return out;
}
