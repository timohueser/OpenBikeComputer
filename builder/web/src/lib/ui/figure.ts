import { clock } from '../settings/format';

/** A figure, such as "6.3 km" with its name "Distance". A climb and a descent have their arrow. */
export type Figure = { text: string; label: string; climb?: boolean; descent?: boolean };

/** "6.3 km" as "6.3" and its unit "km", split at the last no-break space; a figure with no unit has none. */
export function split(text: string): [value: string, unit: string] {
    const at = text.lastIndexOf(' ');
    return at < 0 ? [text, ''] : [text.slice(0, at), text.slice(at + 1)];
}

/** A time as a figure: the hours on a clock, "1:30 h". */
export const hours = (seconds: number): string => `${clock(seconds / 3600)}\u00a0h`;
