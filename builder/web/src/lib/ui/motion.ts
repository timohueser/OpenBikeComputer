/** The motion tokens of `docs/assets/theme.css` for Svelte, and the transitions built on them. With reduced motion
 * nothing slides or grows: a transition only fades, in `tint` at most. */
import { cubicInOut, quintOut } from 'svelte/easing';
import { slide, type TransitionConfig } from 'svelte/transition';

/** The speeds in milliseconds; `open` leaves in `openOut`. A new route on the map draws itself in `draw`. */
export const speed = { press: 80, tint: 120, open: 160, openOut: 100, unfold: 240, flash: 1200, draw: 400 } as const;
/** The two curves: these easings are within 2 % of the cubic-bezier of `--arrive` and `--travel`. */
export const arrive = quintOut, travel = cubicInOut;

/** The curve of a token as CSS, for an animation that a script starts. */
export const curve = (node: Element, name: '--arrive' | '--travel') => getComputedStyle(node).getPropertyValue(name).trim() || 'ease-out';

/** The rider asks for less motion. */
export const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
const calm = (duration: number) => still() ? Math.min(duration, speed.tint) : duration;

/** A panel drops in under the bar; it leaves faster than it comes. */
export function drop(_node: Element, { leave = false } = {}): TransitionConfig {
    const shift = still() ? 0 : leave ? -2 : -4;
    return { duration: calm(leave ? speed.openOut : speed.open), easing: arrive, css: t => `opacity: ${t}; transform: translateY(${(1 - t) * shift}px)` };
}

/** A control opens under its row and closes again, and pushes the page below. */
export const unfold = (node: Element): TransitionConfig => slide(node, { duration: still() ? 0 : speed.unfold, easing: arrive });

/** A row under another unfolds with a fade, and folds back. */
export function reveal(node: Element): TransitionConfig {
    const { css, ...motion } = slide(node, { duration: calm(speed.unfold), easing: arrive });
    return { ...motion, css: (t, u) => `${still() ? '' : `${css!(t, u)};`}opacity: ${t}` };
}

/** A value that is new rises into its place, as a word that swaps. */
export function rise(_node: Element): TransitionConfig {
    const shift = still() ? 0 : 4;
    return { duration: speed.tint, easing: arrive, css: t => `opacity: ${0.2 + 0.8 * t}; transform: translateY(${(1 - t) * shift}px)` };
}

/** A small control appears in its place. */
export function pop(_node: Element): TransitionConfig {
    const from = still() ? 1 : 0.9;
    return { duration: calm(speed.open), easing: arrive, css: t => `opacity: ${t}; transform: scale(${from + (1 - from) * t})` };
}
