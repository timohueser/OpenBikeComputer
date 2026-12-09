import type { Gpu } from '../gpu/device';
import { ROCK_MODE } from '../gpu/rock-mode';

/** What the rock faces' shaders and their host share (`Faces` of settings.wgsl). */
export const FACES = {
    /** Units along a block of the finest octave, as a shift: 2^4 units are 0.4 m at 48° N. */
    shift: 4,
    /** The sizes of patches, each twice the one before: the mesh ends at `reach` × 2^(sizes - 1), 3 km. */
    sizes: 7,
    /** The distance in metres where the finest octave ends. */
    reach: 48,
};

/** The frames from one search for patches to the next. */
export const EVERY = 2;
/** The most patches that a frame draws: past it the mesh grows coarser, so the faces' cost has a ceiling. */
export const BUDGET = 4000;

/** The metres of a unit of the map at 72° N: a unit shrinks toward the pole, and the window holds the reach there too. */
const LEAST_UNIT_M = 0.0115;
/** The patches along the window of each size: it holds the reach to each side, and a patch is two blocks of the size's finest octave. */
export const SIDE = 8 * Math.ceil((2 * FACES.reach / (2 ** (FACES.shift + 1) * LEAST_UNIT_M) + 4) / 8);

/** False with `faces=off` in the address: a flight without the faces measures what they cost. */
export function facesOn(): boolean {
    return ROCK_MODE === 1 && new URLSearchParams(globalThis.location?.search ?? '').get('faces') !== 'off';
}

/** Bytes of `Faces` in settings.wgsl, and the byte of its `reach`. */
const FACES_BYTES = 16;
export const REACH_BYTE = 12;

const buffers = new WeakMap<Gpu, GPUBuffer>();

/**
 * The buffer of `Faces` of an engine, by the engine's Gpu: the ground's bind group holds it (gpu/layouts.ts), so the
 * faces' mesh, the ground's look and the producers of plants read the same settings, and the faces write into it the
 * reach that fits their budget. All zero where the faces are off.
 */
export function faceSettings(gpu: Gpu): GPUBuffer {
    const held = buffers.get(gpu);
    if (held) return held;
    const buffer = gpu.buffer('rock faces', FACES_BYTES, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
    buffers.set(gpu, buffer);
    if (!facesOn()) return buffer;
    const bytes = new ArrayBuffer(FACES_BYTES);
    new Uint32Array(bytes).set([SIDE, FACES.sizes, FACES.shift]);
    new Float32Array(bytes).set([FACES.reach], 3);
    gpu.device.queue.writeBuffer(buffer, 0, bytes);
    return buffer;
}
