// Feature tiles decoded per specs/trailview-features.md: a string table and a stream per field, into
// features, each a kind with tags and parts in tile units, and a height per vertex once a solver has set one.

export type Geometry = 'point' | 'line' | 'area';

/** Tile units across a tile. The buffer lies outside 0..EXTENT. */
export const EXTENT = 16384;
/** The zoom whose tiles hold every kind, at full detail. */
export const DEEPEST = 13;
/** World units (2^30 across the world) per tile unit of a tile of zoom `level`. */
export const unitScale = (level: number) => 2 ** (30 - level) / EXTENT;
/** The square of tile `part`, at or under tile `tile`, in the tile units of `tile`: its west and north edges and its size. */
export function square(tile: { level: number; x: number; y: number }, part: { level: number; x: number; y: number }): [number, number, number] {
    const size = EXTENT / 2 ** (part.level - tile.level);
    return [part.x * size - tile.x * EXTENT, part.y * size - tile.y * EXTENT, size];
}
/** The archive format of specs/trailview-features.md that this decoder reads. */
export const FORMAT = 6;
/** The bit of a vertex word that marks a vertex on a bed, over the widening (`word` of specs/trailview-features.md): the
 * engine reads no `level`. */
const LEVEL_BIT = 2 ** 20;
/** A feature with an alignment counts its coordinates in FINE parts of a tile unit. */
const FINE = 4;
/** The codes of a turn of a tangent, and of a rise per metre in a grade and a bank. */
const TURN = 1024, GRADE = 250, BANK = 1000;
/** The bits of `side`: the way back along a part, and the way on. */
export const SIDE_BACK = 1, SIDE_ON = 2;
/** The bits of `walk`: a sidewalk left and right of the direction of a part. */
export const WALK_LEFT = 1, WALK_RIGHT = 2;

/**
 * The heap that a worker's kept tiles may hold, their features and what TileMaps derive from them; each worker sets
 * its own (tileBudget). The four quarters of a tile reach a worker far apart in its queue.
 */
let budget = 32 * 2 ** 20;
interface Kept { features: Promise<Feature[]>; bytes: number; pinned?: boolean }
const kept = new Map<string, Kept>();
let held = 0;

/** Sets the heap bytes that this worker's kept tiles may hold. */
export function tileBudget(bytes: number): void {
    budget = bytes;
}

/** The tiles that jobs on their way or still wished read: see wantTiles. */
let wanted = new Set<string>();

/** Names the tiles that jobs on their way or still wished read: `trim` keeps them, as it keeps the newest. The others fall back under the budget at once. */
export function wantTiles(names: Iterable<string>): void {
    wanted = new Set(names);
    trim();
}

/**
 * The tiles that have gone longest without use go, but never `newest` or a wanted one: an unpinned one past the
 * budget, a pinned one past a third of it, so the unpinned tiles always keep the rest.
 */
function trim(newest?: Kept): void {
    let pins = 0;
    for (const item of kept.values()) if (item.pinned) pins += item.bytes;
    for (const [old, item] of kept) {
        if (held <= budget && pins <= budget / 3) break;
        if (item === newest || wanted.has(old) || (item.pinned ? pins <= budget / 3 : held <= budget)) continue;
        kept.delete(old);
        held -= item.bytes;
        if (item.pinned) pins -= item.bytes;
    }
}

/**
 * Adds the heap of `values` to kept tile `item`, and trims. An object that values of two calls share counts twice: a set
 * of what a tile counted would itself hold some 30 bytes per object.
 */
function charge(name: string, item: Kept, values: unknown[]): void {
    let bytes = 0;
    const seen = new Set<object>();
    for (const value of values) bytes += heapBytes(value, seen);
    item.bytes += bytes;
    if (kept.get(name) !== item) return;
    held += bytes;
    trim(item);
}

/** Keeps a kept tile through `trim` while `pinned`, within a third of the budget. A failed decode leaves `kept` at once, pinned or not. */
export function pinTile(name: string, pinned: boolean): void {
    const entry = kept.get(name);
    if (entry) entry.pinned = pinned;
}

/** The features of tile `name` while it is among the last bytes of the budget; undefined after it left. */
export function heldTile(name: string): Promise<Feature[]> | undefined {
    const entry = kept.get(name);
    if (!entry) return undefined;
    kept.delete(name);
    kept.set(name, entry);
    return entry.features;
}

/** The features of tile body `body`, gzip or not, named `name`: decoded once while it is among the last bytes of the budget. */
export function decodedTile(name: string, body: ArrayBuffer): Promise<Feature[]> {
    const known = heldTile(name);
    if (known) return known;
    // The Promise is kept at once, so a second message for the tile waits for this decode.
    const created: Kept = { features: decodeBody(body), bytes: 0 };
    created.features.then(features => {
        charge(name, created, [features]);
    }, () => { if (kept.get(name) === created) kept.delete(name); });
    kept.set(name, created);
    return created.features;
}

async function decodeBody(body: ArrayBuffer): Promise<Feature[]> {
    let bytes = new Uint8Array(body);
    // Some feature bodies carry their own gzip.
    if (bytes[0] === 0x1f && bytes[1] === 0x8b) bytes = new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
    return decodeFeatures(bytes);
}

/** The kept tile whose job runs (`onTile`), and the values that TileMaps took during it. */
let atHand: { item: Kept; made: unknown[] } | undefined;

/**
 * Runs `job`, a synchronous job on the features of kept tile `name`: what TileMaps take during it counts toward the
 * tile's bytes, which the budget bounds.
 */
export function onTile<T>(name: string, job: () => T): T {
    const item = kept.get(name);
    if (!item) return job();
    atHand = { item, made: [] };
    try {
        return job();
    } finally {
        // Counted after the job: a value is often filled after it was set.
        charge(name, item, atHand.made);
        atHand = undefined;
    }
}

/**
 * A WeakMap of what is derived from a tile's features, which lives as long as the worker keeps the tile: a value set
 * during `onTile` counts toward that tile's bytes.
 */
export class TileMap<K extends object, V> extends WeakMap<K, V> {
    override set(key: K, value: V): this {
        atHand?.made.push(value);
        return super.set(key, value);
    }
}

/**
 * The heap that `value` holds past the objects in `seen`, at the sizes that V8 gives them with 8-byte pointers: a typed
 * array its buffer, an array 12 bytes per item with room to grow, an object 8 bytes per field and 16 more per boxed
 * double, a Map or Set 48 bytes per entry, a string its length, each with a header. On the stamp jobs of the fixture's
 * zoom 13 tiles it gives a third more than the heap that they retain.
 */
function heapBytes(value: unknown, seen: Set<object>): number {
    let bytes = 0;
    const stack = [value];
    while (stack.length) {
        const at = stack.pop();
        if (typeof at === 'string') bytes += 16 + at.length;
        if (typeof at !== 'object' || at === null || seen.has(at)) continue;
        seen.add(at);
        if (ArrayBuffer.isView(at)) {
            // Not `at.buffer`: asking for it makes JavaScriptCore give a small array an ArrayBuffer, which holds more than its numbers.
            bytes += 200 + at.byteLength;
        } else if (at instanceof ArrayBuffer) bytes += at.byteLength;
        else if (Array.isArray(at)) {
            bytes += 48 + 12 * at.length;
            for (const item of at) if (typeof item !== 'number') stack.push(item);
        } else if (at instanceof Map || at instanceof Set) {
            bytes += 96 + 48 * at.size;
            for (const entry of at instanceof Map ? [...at.keys(), ...at.values()] : at) stack.push(entry);
        } else {
            const fields = Object.values(at);
            bytes += 32 + 8 * fields.length;
            for (const field of fields) if (typeof field === 'number' && !Number.isInteger(field)) bytes += 16;
            stack.push(...fields);
        }
    }
    return bytes;
}

/** The curve of a line per vertex, in the direction of the line (specs/trailview-features.md, Alignment). */
export interface Alignment {
    /** Metres along its stroke at the first vertex. */
    along: number;
    /** The metres along fall along the line: it runs against its stroke. */
    backward: boolean;
    /** Radians from x to y. */
    tangent: Float32Array;
    /** Rise per metre. */
    grade: Float32Array;
    /** Rise per metre to the left. */
    bank: Float32Array;
    /** Metres that the half-width gains. */
    widen: Float32Array;
    /** Which ways out of a vertex leave its junction as a side: SIDE_BACK and SIDE_ON. */
    side: Float32Array;
    /** The sides of the segment from a vertex on that have a sidewalk: WALK_LEFT and WALK_RIGHT. */
    walk: Float32Array;
}

export interface FeaturePart {
    /** An outer ring. The rings after it, up to the next outer ring, are its holes. Never set for a point or a line. */
    outer: boolean;
    /** x, y of each vertex in tile units, y down, in quarters of them in a feature with an alignment. A ring does not repeat its first vertex. */
    xy: Int32Array | Float32Array;
    /** Metres per vertex, NaN where no solver has set a height; null when the feature has no height. */
    z: Float32Array | null;
    /** Null for a part that the road solver left alone, and for every part of a tile below zoom 13. */
    plan?: Alignment | null;
}

export interface Feature {
    kind: string;
    tags: Record<string, string>;
    geometry: Geometry;
    parts: FeaturePart[];
}

const GEOMETRIES: Geometry[] = ['point', 'line', 'area'];

/** The features of one decompressed tile. */
export function decodeFeatures(bytes: Uint8Array): Feature[] {
    let at = 0;
    // Arithmetic, not bit operations: a varint can hold more than 31 bits.
    const read = (): number => {
        let value = 0, scale = 1, byte: number;
        do {
            if (at >= bytes.length) throw new Error('The feature tile ends inside a number.');
            byte = bytes[at++];
            value += (byte & 0x7f) * scale;
            scale *= 128;
        } while (byte & 0x80);
        return value;
    };
    const signed = (value: number) => (value % 2 ? -(value + 1) / 2 : value / 2);
    const text = new TextDecoder('utf-8', { fatal: true });
    const strings: string[] = [];
    for (let count = read(); count > 0; count--) {
        const length = read();
        if (at + length > bytes.length) throw new Error('The feature tile ends inside a string.');
        strings.push(text.decode(bytes.subarray(at, at + length)));
        at += length;
    }
    const string = (): string => {
        const value = strings[read()];
        if (value === undefined) throw new Error('A feature names a string that the tile does not have.');
        return value;
    };
    const heads = Array.from({ length: read() }, () => ({ kind: string(), header: read() }));
    const features: Feature[] = heads.map(({ kind, header }) => {
        const tags: [string, string][] = [];
        for (let pairs = read(); pairs > 0; pairs--) tags.push([string(), string()]);
        const geometry = GEOMETRIES[header % 4];
        if (!geometry) throw new Error('A feature has an unknown geometry.');
        // fromEntries keeps a key such as `__proto__` as an own property.
        return { kind, tags: Object.fromEntries(tags), geometry, parts: [] };
    });
    heads.forEach(({ header }, f) => {
        const solved = Math.floor(header / 4) % 2 === 1, planned = Math.floor(header / 8) % 2 === 1;
        for (let remaining = Math.floor(header / 16); remaining > 0; remaining--) {
            const head = read(), vertices = Math.floor(head / 2);
            features[f].parts.push({ outer: head % 2 === 1, xy: planned ? new Float32Array(2 * vertices) : new Int32Array(2 * vertices), z: solved ? new Float32Array(vertices) : null, plan: null });
        }
    });
    for (const [f, { parts }] of features.entries()) {
        const fine = Math.floor(heads[f].header / 8) % 2 === 1 ? FINE : 1;
        let x = 0, y = 0, height = 0;
        for (const { xy, z } of parts) {
            for (let v = 0; v < xy.length / 2; v++) {
                xy[2 * v] = (x += signed(read())) / fine;
                xy[2 * v + 1] = (y += signed(read())) / fine;
                if (!z) continue;
                const code = read();
                if (code) height += signed(code - 1);
                z[v] = code ? height / 100 : NaN;
            }
        }
    }
    const aligned: { part: FeaturePart; code: number }[] = [];
    for (const [f, { parts }] of features.entries()) {
        if (Math.floor(heads[f].header / 8) % 2 === 0) continue;
        for (const part of parts) {
            const code = read();
            if (code) aligned.push({ part, code });
        }
    }
    /** The values of a stream of the alignment, per part with one, each the sum of the codes of its part so far when `running`. */
    const column = (decoded: (value: number) => number, running = false) => aligned.map(({ part }) => {
        const values = new Float32Array(part.xy.length / 2);
        let sum = 0;
        for (let v = 0; v < values.length; v++) values[v] = decoded(running ? (sum += signed(read())) : read());
        return values;
    });
    const tangents = column(value => ((value % TURN) + TURN) % TURN * (2 * Math.PI / TURN), true), grades = column(value => value / GRADE, true);
    const banks = column(value => signed(value) / BANK), words = column(value => value);
    aligned.forEach(({ part, code }, n) => {
        part.plan = {
            along: Math.floor((code - 1) / 2) / 10, backward: (code - 1) % 2 === 1, tangent: tangents[n], grade: grades[n], bank: banks[n],
            widen: words[n].map(word => Math.floor((word % LEVEL_BIT) / 16) / 100), side: words[n].map(word => word % 4), walk: words[n].map(word => Math.floor(word / 4) % 4),
        };
    });
    if (at !== bytes.length) throw new Error('The feature tile has bytes after its last feature.');
    return features;
}
