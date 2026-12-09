/**
 * The rock prototype's mode, from `rock` in the address, read once: 0 with `rock=off` (no gullies in the heights, no
 * rock faces), 2 with `rock=new` (the prototype), else 1 (develop). The shaders read it as `ROCK_MODE`.
 */
const search = new URLSearchParams(globalThis.location?.search ?? '');
const rock = search.get('rock');
export const ROCK_MODE = rock === 'off' ? 0 : rock === 'new' ? 2 : 1;
/** Whether the prototype colours the terrain once per pixel (terrain/once.wgsl); `once=off` in the address draws it as develop does, to compare. */
export const ONCE = ROCK_MODE === 2 && search.get('once') !== 'off';

/** The prototype's settings from `rp=name:value,…` in the address: each replaces the shaders' `const RP_NAME: f32`. */
const SETTINGS = (search.get('rp') ?? '').split(',').map(pair => pair.split(':')).filter(pair => pair.length === 2 && Number.isFinite(Number(pair[1])));

/** A composed shader with the address's mode and settings written into its constants. */
export function withRock(code: string): string {
    let out = code.replace('const ROCK_MODE: u32 = 1u;', `const ROCK_MODE: u32 = ${ROCK_MODE}u;`);
    if (ROCK_MODE !== 2) out = out.replace(/const RP_SMOOTH: f32 = [^;]*;/, 'const RP_SMOOTH: f32 = 0.0;');
    for (const [name, value] of SETTINGS) {
        out = out.replace(new RegExp(`const RP_${name.toUpperCase()}: f32 = [^;]*;`), `const RP_${name.toUpperCase()}: f32 = ${Number(value).toFixed(6)};`);
    }
    return out;
}
