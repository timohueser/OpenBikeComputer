import { linear, VARIEGATED } from '../ground/rules';
import type { EyeLook, Light } from './light';

/** Bytes of `Look` in shade.wgsl, and the offset of its `codes`. */
export const LOOK_BYTES = 320, LOOK_CODES = 240;

export interface LookInput {
    /** Toward the light in render space, and its bearing in turns clockwise from true north: the sun, or the moon at night. */
    sun: number[];
    /** Toward the sun in render space, which the sky's glow follows. */
    skySun: number[];
    light: Light;
    eye: EyeLook;
    /** The eye: metres above sea level, and metres east and north in the frame. */
    altitude: number;
    place: [number, number];
    /** The view ray of clip point (x, y) is forward + x right + y up. */
    camera: { right: number[]; up: number[]; forward: number[] };
    /** The finest ground level, the materials and lithologies of the vocabulary, and 0. */
    codes: [number, number, number, number];
    debug: number;
    /** PROTOTYPE (#4054): the switches of the water's look (water-look.wgsl). */
    water?: number;
    /** The jittered frame's sample. */
    sample: number;
    /** This frame's jitter in clip space, and the render scale. */
    jitter: [number, number];
    scale: number;
    /** The instances' detail this frame (Instances.detail), where the ground's rock paint starts (rocks.wgsl). */
    detail: number;
}

/** `Look` of shade.wgsl. */
export function lookUniform(input: LookInput): ArrayBuffer {
    const data = new ArrayBuffer(LOOK_BYTES), floats = new Float32Array(data), words = new Uint32Array(data);
    const { light, eye } = input;
    floats.set(input.sun, 0);
    floats.set([...light.sunColour, light.rise], 4);
    floats.set([...light.ambient, light.night], 8);
    floats.set([...light.zenith, eye.softness], 12);
    floats.set([...light.horizon, eye.gradient], 16);
    floats.set([...eye.shadow, eye.saturation], 20);
    floats.set([...eye.light, eye.weather.wet], 24);
    floats.set([eye.hazeKm * 1000 * eye.weather.haze, eye.hazeHeight, eye.mistTop, input.altitude], 28);
    floats.set([...input.place, 0, 0], 32);
    VARIEGATED.forEach((hex, i) => floats.set([...linear(hex), 0], 36 + 4 * i));
    floats.set([...input.camera.right, 0, ...input.camera.up, 0, ...input.camera.forward, 0], 48);
    words.set(input.codes, LOOK_CODES / 4);
    words.set([input.debug, input.sample, input.water ?? 0, 0], 64);
    floats.set([...input.jitter, input.scale, input.detail], 68);
    floats.set([...input.skySun, light.glow], 72);
    floats.set([...eye.sea, 0], 76);
    return data;
}
