// The ground pages of a ground tile on a date: a 512 px tile of zoom z gives the 256 × 256 texel
// pages of its four nodes one level finer, with every other layer resampled onto its texels. Workers
// use this module.

import { PAGE } from './heights';

const TILE = 2 * PAGE;
/** A ground texel (specs/trailview-tiles.md#ground): the material byte, bit 7 no data; the barren share; the lithology; the region. */
const NO_DATA_BIT = 0x80, MATERIAL_BITS = 0x3f;
/** The region byte of no data. */
const NO_REGION = 255;
/** The run byte of a snow pixel without data. */
const NO_SNOW_DATA = 255;
/** The colour alpha codes: fewer than 3 looks, and a quarter that saw snow. */
const UNSEEN = 0, SNOW_MARK = 1;
/** The mark of a measured texel in the NDVI tile of a colour tile; the other marks are the alpha codes. */
const MEASURED = 2;

/** Decoded pixels of tile z/x/y: `channels` bytes per pixel, `size` pixels a side. */
export interface Raster { z: number; x: number; y: number; size: number; channels: number; data: Uint8Array }

/**
 * A colour tile as RGBA with its NDVI code in alpha, from its NDVI tile and its colour, both decoded as
 * RGBA (specs/trailview-tiles.md#colour). The NDVI tile has the code of each 2 × 2 block in red and the
 * marks of its four texels in green, 2 bits each in reading order. Writes the alpha into `rgb`.
 */
export function colourTexels(ndvi: Uint8Array, rgb: Uint8Array): Uint8Array {
    for (let row = 0; row < TILE; row++) {
        for (let col = 0; col < TILE; col++) {
            const block = 4 * ((row >> 1) * (TILE / 2) + (col >> 1)), mark = (ndvi[block + 1] >> (2 * (2 * (row & 1) + (col & 1)))) & 3;
            rgb[4 * (row * TILE + col) + 3] = mark === MEASURED ? ndvi[block] : mark;
        }
    }
    return rgb;
}

/** The date of the pages: the weight of the second quarter and the snow band of the date. */
export interface GroundDate { weight: number; band: number }

/** What the pages of one ground tile come from; a layer without a tile there is undefined. */
export interface GroundInputs {
    z: number; x: number; y: number;
    ground?: Raster;
    /** The two quarters around the date. */
    quarters?: [Raster | undefined, Raster | undefined];
    /** The snow tile of the ground tile's zoom, or of a coarser one. */
    snow?: Raster;
    date: GroundDate;
    /** The region id that stands for no data. */
    world: number;
    /** The number of regions of the rules: a region code at or above it is no data. */
    regionCount: number;
}

/**
 * One page: per texel `cells` (material, lithology, region, barren × 255), `colour` (the satellite on
 * the date, and its NDVI code: 0 where no quarter looked) and `snow` (snow on the band of the date
 * by the run of specs/planner-snow-tiles.md, snow data known, the satellite's snow mark, 0).
 */
export interface GroundPage { cells: Uint8Array<ArrayBuffer>; colour: Uint8Array<ArrayBuffer>; snow: Uint8Array<ArrayBuffer> }

/** Where texel centre i of the ground tile's grid falls in a raster, in its pixels, along one axis. */
function axis(raster: Raster, z: number, tile: number, axisOf: 'x' | 'y'): Float64Array {
    const scale = 2 ** (z - raster.z), out = new Float64Array(TILE);
    for (let i = 0; i < TILE; i++) out[i] = ((tile + (i + 0.5) / TILE) / scale - raster[axisOf]) * raster.size - 0.5;
    return out;
}

const clampIndex = (v: number, size: number) => Math.min(size - 1, Math.max(0, v));

/** Values per raster pixel, resampled bilinearly onto the grid; the raster's edge repeats. */
function bilinear(raster: Raster, values: Float32Array, z: number, x: number, y: number): Float32Array {
    if (raster.z === z && raster.x === x && raster.y === y && raster.size === TILE) return values;
    const u = axis(raster, z, x, 'x'), v = axis(raster, z, y, 'y'), n = raster.size, out = new Float32Array(TILE * TILE);
    // The columns are the same in every row.
    const fxs = new Float64Array(TILE), c0s = new Int32Array(TILE), c1s = new Int32Array(TILE);
    for (let i = 0; i < TILE; i++) {
        const i0 = Math.floor(u[i]);
        fxs[i] = u[i] - i0;
        c0s[i] = clampIndex(i0, n);
        c1s[i] = clampIndex(i0 + 1, n);
    }
    for (let j = 0; j < TILE; j++) {
        const j0 = Math.floor(v[j]), fy = v[j] - j0, r0 = clampIndex(j0, n) * n, r1 = clampIndex(j0 + 1, n) * n;
        for (let i = 0; i < TILE; i++) {
            const fx = fxs[i], c0 = c0s[i], c1 = c1s[i];
            const top = values[r0 + c0] + (values[r0 + c1] - values[r0 + c0]) * fx;
            const bottom = values[r1 + c0] + (values[r1 + c1] - values[r1 + c0]) * fx;
            out[j * TILE + i] = top + (bottom - top) * fy;
        }
    }
    return out;
}

/**
 * The satellite on the date at each pixel of the two quarters, as the prototype's `groundOn` blends
 * them: a quarter that saw nothing hands its weight to the other. A quarter that saw snow measured no
 * NDVI of the ground under it; the nearer quarter's snow mark goes with the colour.
 */
export function dateColour(a: Raster | undefined, b: Raster | undefined, weight: number): { rgb: Float32Array[]; ndvi: Float32Array; seen: Float32Array; mark: Float32Array } {
    const raster = a ?? b!, count = raster.size * raster.size;
    const rgb = [0, 1, 2].map(() => new Float32Array(count)), ndvi = new Float32Array(count), seen = new Float32Array(count), mark = new Float32Array(count);
    // A missing quarter reads as zeros. Scalars per pixel, not arrays: this runs for every pixel of every tile.
    const da = a?.data ?? new Uint8Array(4 * count), db = b?.data ?? new Uint8Array(4 * count);
    for (let i = 0; i < count; i++) {
        const p = 4 * i, codeA = da[p + 3], codeB = db[p + 3], markedA = +(codeA === SNOW_MARK), markedB = +(codeB === SNOW_MARK);
        const lookedA = +(codeA !== UNSEEN && Math.max(da[p], da[p + 1], da[p + 2]) > 0), lookedB = +(codeB !== UNSEEN && Math.max(db[p], db[p + 1], db[p + 2]) > 0);
        const wA = lookedA * (1 - weight + weight * (1 - lookedB)), wB = lookedB * (weight + (1 - weight) * (1 - lookedA)), sum = wA + wB;
        for (let c = 0; c < 3; c++) rgb[c][i] = (wA * da[p + c] + wB * db[p + c]) / 255;
        ndvi[i] = sum > 0 ? wA * (markedA ? 0 : (codeA - 1) / 127 - 1) + wB * (markedB ? 0 : (codeB - 1) / 127 - 1) : 0.45;
        seen[i] = +(sum > 0);
        mark[i] = weight < 0.5 ? markedA : markedB;
    }
    return { rgb, ndvi, seen, mark };
}

/**
 * Per pixel of a snow tile, a run of the first and the last band (specs/planner-snow-tiles.md):
 * snow where the run holds `band`, and whether the data knows. The bytes 253 and 255 lie above every
 * band, so they give no snow.
 */
export function snowState(snow: Raster, band: number): [Float32Array, Float32Array] {
    const area = snow.size * snow.size, snowy = new Float32Array(area), known = new Float32Array(area);
    for (let i = 0; i < area; i++) {
        const first = snow.data[2 * i], last = snow.data[2 * i + 1];
        known[i] = +(first !== NO_SNOW_DATA);
        snowy[i] = +(first <= band && band <= last);
    }
    return [snowy, known];
}

/** The four pages of a ground tile, north-west first; null where the ground has no data. */
export function groundPages(input: GroundInputs): (GroundPage | null)[] {
    const { z, x, y, ground, date } = input;
    if (!ground) return [null, null, null, null];
    const n = TILE * TILE, cells = new Uint8Array(4 * n), colour = new Uint8Array(4 * n), snow = new Uint8Array(4 * n);
    const regionAt = (t: number) => {
        const r = ground.data[4 * t + 3];
        return r === NO_REGION || r >= input.regionCount ? input.world : r;
    };
    for (let t = 0; t < n; t++) {
        const byte = ground.data[4 * t];
        cells[4 * t] = byte & NO_DATA_BIT ? 0 : byte & MATERIAL_BITS;
        cells[4 * t + 1] = ground.data[4 * t + 2];
        cells[4 * t + 2] = regionAt(t);
        cells[4 * t + 3] = ground.data[4 * t + 1];
    }
    const [a, b] = input.quarters ?? [];
    if (a || b) {
        const raster = (a ?? b)!, day = dateColour(a, b, date.weight), resample = (values: Float32Array) => bilinear(raster, values, z, x, y);
        const [r, g, bl] = day.rgb.map(resample), ndvi = resample(day.ndvi), seen = resample(day.seen), mark = resample(day.mark);
        for (let t = 0; t < n; t++) {
            colour[4 * t] = Math.round(255 * r[t]);
            colour[4 * t + 1] = Math.round(255 * g[t]);
            colour[4 * t + 2] = Math.round(255 * bl[t]);
            colour[4 * t + 3] = seen[t] < 0.5 ? UNSEEN : Math.min(255, Math.max(2, Math.round((ndvi[t] + 1) * 127 + 1)));
            snow[4 * t + 2] = Math.round(255 * mark[t]);
        }
    }
    if (input.snow) {
        const tile = input.snow, [snowy, known] = snowState(tile, date.band).map(values => bilinear(tile, values, z, x, y));
        for (let t = 0; t < n; t++) {
            snow[4 * t] = Math.round(255 * snowy[t]);
            snow[4 * t + 1] = Math.round(255 * known[t]);
        }
    }
    return [0, 1, 2, 3].map(q => {
        const page = (source: Uint8Array) => {
            const out = new Uint8Array(4 * PAGE * PAGE);
            for (let j = 0; j < PAGE; j++) {
                const from = 4 * ((j + (q >> 1) * PAGE) * TILE + (q & 1) * PAGE);
                out.set(source.subarray(from, from + 4 * PAGE), 4 * j * PAGE);
            }
            return out;
        };
        let any = false;
        for (let j = 0; j < PAGE && !any; j++) for (let i = 0; i < PAGE; i++) {
            if (!(ground.data[4 * ((j + (q >> 1) * PAGE) * TILE + i + (q & 1) * PAGE)] & NO_DATA_BIT)) { any = true; break; }
        }
        return any ? { cells: page(cells), colour: page(colour), snow: page(snow) } : null;
    });
}
