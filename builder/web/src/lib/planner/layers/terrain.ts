// Terrain heights from the terrain tiles of the map's terrain source. Workers use this module too.
import { decodedTiles, type TileGetter, type Tiles } from './archive';

/** A height that is not known: a pixel that is not opaque. */
export const UNKNOWN_HEIGHT = 32767;
/** A 512 px tile of whole metres takes 512 KiB. */
const BUDGET = 16 * 2 ** 20;

/** The RGBA pixels of an image tile as stored: colour conversion or premultiplied alpha would change the heights. */
export async function imagePixels(body: Uint8Array<ArrayBuffer>): Promise<ImageData> {
    const bitmap = await createImageBitmap(new Blob([body]), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });
    try {
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d', { willReadFrequently: true })!;
        context.drawImage(bitmap, 0, 0);
        return context.getImageData(0, 0, bitmap.width, bitmap.height);
    } finally {
        bitmap.close();
    }
}

/**
 * The height in metres of pixel `p` of a tile's RGBA pixels, NaN unless it is opaque: R × 65536 + G × 256 + B − 100000
 * decimetres (specs/planner-release.md, Terrain tiles). It is an f32, as the Rust port in `obc-ground-plan` has it.
 */
export const heightOf = (rgba: ArrayLike<number>, p: number) =>
    rgba[p + 3] === 255 ? Math.fround((rgba[p] * 65536 + rgba[p + 1] * 256 + rgba[p + 2] - 100000) / 10) : NaN;

/** Whole metres of the first `count` pixels, rounded down. */
export function heights(rgba: ArrayLike<number>, count: number): Int16Array {
    const out = new Int16Array(count);
    for (let i = 0; i < count; i++) {
        const height = heightOf(rgba, 4 * i);
        out[i] = Number.isNaN(height) ? UNKNOWN_HEIGHT : Math.floor(height);
    }
    return out;
}

/** The heights of each terrain tile, decoded once into a bounded cache. */
export function terrainHeights(get: TileGetter): Tiles<Int16Array> {
    return decodedTiles(get, async body => {
        const rgba = await imagePixels(body);
        return heights(rgba.data, rgba.width * rgba.height);
    }, BUDGET, tile => tile.byteLength);
}
