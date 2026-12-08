import type { Gpu } from '../gpu/device';

/**
 * The rock faces' settings. The address option `faces` changes them for the prototype: `faces=off`, or
 * `faces=key:value,…` with the keys below.
 */
export const DEFAULTS = {
    /** Units along a block of the finest octave, as a shift: 2^4 units are 0.4 m at 48° N. */
    shift: 4,
    /** The sizes of patches, each twice the one before: the mesh ends at `reach` × 2^(sizes - 1), 3 km. */
    sizes: 7,
    /** The coarsest octave: blocks of 2^top times the finest. */
    top: 6,
    /** The distance in metres where the finest octave ends. */
    reach: 48,
    /** A bed's thickness in widths of its blocks. */
    bed: 0.64,
    /** How far a bed stands upright: 1 for a wall with a ledge on top. */
    terrace: 0.12,
    /** How far a block stands out at most, in widths. */
    stand: 0.3,
    /** The slopes (rise per metre) where the relief begins and where it is whole. */
    from: 0.9,
    to: 1.3,
    /** How far the face stands off the ground under it, in widths of the finest block that draws. */
    off: 0.15,
    /** How far a bed begins off its place, in beds: 0 for beds of one thickness. */
    uneven: 0.7,
    /** How soon an octave's beds and blocks come in: 1 as soon as it draws, 0 once a block is eight vertices wide. */
    crisp: 0,
    /** How far a joint between two blocks stands past its place at most, in widths; with twice `bevel` at most 1. */
    ragged: 0.3,
    /** The rows of vertices up a bed from which the bed forms; it is whole at twice as many. */
    rows: 4,
    /** 1 draws the faces in one colour, without the ground's look. */
    debug: 0,
    /** The fine detail's light: the slope of its picture that turns the face's normal, 0 for none. */
    grain: 0.6,
    /** How dark the fine detail's hollows are, 0 to 1. */
    hollows: 0.5,
    /** How far the tones of the fine detail's faces differ, 0 to 1. */
    tones: 0.25,
    /** The render pixels across a texel of the finer of the two pictures of the fine detail, at its finest. */
    fine: 0.75,
    /** How fast the blocks of a wider octave stand out less: an octave's blocks stand out by 2^-fall of the one below. */
    fall: 0,
    /** The share of the fine detail that a face a few kilometres off keeps. */
    far: 0.4,
    /** -1 breaks each rock by its lithology's habit (habits.ts); 0 to 5 give all rock that habit. */
    habit: -1,
    /** How steep a block's face rises from the foot of its bed, as a share of upright: past 1 it hangs over. */
    lean: 1,
    /** The share of its distance from the eye that rock stands out at most. */
    clear: 0.4,
    /** The rise per metre of the ground at 50 m from which a block of 6 m forms. */
    tall: 0.3,
    /** How fast a bed's ledge falls back to the bed above: the metres that the rock stands out less per metre of the map. */
    tread: 2,
    /** The share of a block's width, to each side of a joint, over which two blocks meet in a slope, at the most. */
    bevel: 0.2,
    /** How far the rock's strata rise and fall along a wall, in metres: they dip by up to 0.04 per metre of it. */
    wavy: 7,
    /** A block twice as wide needs ground at 50 m that is 2^taller times as steep. */
    taller: 0.85,
    /** 1 moves the mesh's vertices onto shared altitudes, so a ledge's rim draws straight. */
    snaps: 1,
    /** How far bare rock and scree of the ground show the fine detail, 0 for none. */
    rough: 1,
    /** The frames from one search for patches to the next. */
    every: 2,
    /** The most patches that a frame draws, 0 for no end: past it the mesh grows coarser, so the faces' cost has a ceiling. */
    budget: 4000,
};

export function settings(): typeof DEFAULTS | undefined {
    const value = new URLSearchParams(globalThis.location?.search ?? '').get('faces');
    if (value === 'off') return undefined;
    const out = { ...DEFAULTS };
    for (const pair of (value ?? '').split(',')) {
        const [key, number] = pair.split(':');
        if (key in out && Number.isFinite(Number(number))) out[key as keyof typeof DEFAULTS] = Number(number);
    }
    return out;
}

/** Bytes of `Faces` in settings.wgsl, and the byte of its `reach`. */
const FACES_BYTES = 128;
export const REACH_BYTE = 16;

/**
 * The buffer of `Faces`, one per device: the ground's bind group holds it (gpu/layouts.ts), so the faces' mesh and the
 * producers of plants read the same settings. All zero where the faces are off.
 */
export function faceSettings(gpu: Gpu): GPUBuffer {
    const buffer = gpu.buffer('rock faces', FACES_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
    const s = settings();
    if (!s) return buffer;
    const bytes = new ArrayBuffer(FACES_BYTES), words = new Uint32Array(bytes), floats = new Float32Array(bytes);
    words.set([sideOf(s), s.sizes, s.shift, s.top]);
    floats.set([
        s.reach, s.bed, s.terrace, s.stand, s.from, s.to, s.off, s.uneven, s.crisp, s.ragged, s.rows, s.debug, s.grain, s.hollows, s.tones, s.fine,
        s.fall, s.far, s.habit, s.lean, s.clear, s.tall, s.tread, s.bevel, s.wavy, s.taller, s.snaps, s.rough,
    ], 4);
    gpu.device.queue.writeBuffer(buffer, 0, bytes);
    return buffer;
}

/** The patches along the window of each size: it holds the reach to each side, and a patch is two blocks of the size's finest octave. */
export function sideOf(s: typeof DEFAULTS): number {
    return Math.min(1024, 8 * Math.ceil((2 * s.reach / (2 ** (s.shift + 1) * 0.0166) + 4) / 8));
}
