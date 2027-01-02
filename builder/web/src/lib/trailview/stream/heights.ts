// The pages of a stored terrain tile: a 512 px terrain tile holds the 256 × 256 texel pages of its
// four nodes one level finer. Workers and the stamp bake use this module, so it imports nothing.

/** Texels along a page edge. */
export const PAGE = 256;
/** The raw texel of a height that is not known: the top code. */
export const UNKNOWN16 = 0xffff;

/**
 * One page: its texels as stored on the GPU, the range of its known heights, and whether it knows
 * every height. A height is offset + code × scale.
 */
export interface PageData { texels: Uint16Array<ArrayBuffer>; min: number; max: number; complete: boolean; offset: number; scale: number }

/**
 * The height in metres of pixel `p` of a tile's RGBA pixels, NaN unless it is opaque: R × 65536 + G × 256 + B − 100000
 * decimetres (specs/planner-release.md, Terrain tiles). It is an f32, as `height` of `obc-ground-plan` has it.
 */
export const heightOf = (rgba: ArrayLike<number>, p: number) =>
    rgba[p + 3] === 255 ? Math.fround((rgba[p] * 65536 + rgba[p + 1] * 256 + rgba[p + 2] - 100000) / 10) : NaN;

/** The pages of the north-west, north-east, south-west and south-east quadrants of a tile's RGBA pixels; null for a quadrant without a known height. */
export function tilePages(rgba: ArrayLike<number>, size: number): (PageData | null)[] {
    if (size !== 2 * PAGE) throw new Error(`A terrain tile has ${size} px, not ${2 * PAGE}.`);
    return [0, 1, 2, 3].map(q => {
        const heights = new Float32Array(PAGE * PAGE);
        let min = Infinity, max = -Infinity, known = 0;
        for (let j = 0; j < PAGE; j++) for (let i = 0; i < PAGE; i++) {
            const h = heightOf(rgba, 4 * ((j + (q >> 1) * PAGE) * size + i + (q & 1) * PAGE));
            heights[j * PAGE + i] = h;
            if (h < min) min = h;
            if (h > max) max = h;
            if (!Number.isNaN(h)) known++;
        }
        return known ? pageData(heights, min, max, known === PAGE * PAGE) : null;
    });
}

/** Heights (NaN where unknown) as the 16-bit codes of a page. */
export function pageData(heights: Float32Array<ArrayBuffer>, min: number, max: number, complete: boolean): PageData {
    const scale = Math.max((max - min) / (UNKNOWN16 - 1), 1e-4);
    // Not `Uint16Array.from`: it makes megabytes of garbage for each page, and iOS ends a page that reaches 1,536 MiB.
    const texels = new Uint16Array(heights.length);
    for (let i = 0; i < heights.length; i++) texels[i] = Number.isNaN(heights[i]) ? UNKNOWN16 : Math.round((heights[i] - min) / scale);
    return { texels, min, max, complete, offset: min, scale };
}
