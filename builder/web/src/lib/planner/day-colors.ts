// Light colours carry white text and dark colours carry the dark panel colour at 4.5:1 or more.
const light = ['#cc2a93', '#2f6fb5', '#2e7d32', '#5b2fb0'];
const dark = ['#f175c5', '#6fa8e8', '#6cc070', '#a98bf0'];

/** Colours cycle over the days. */
export function dayColor(day: number, theme: 'light' | 'dark' = 'light'): string {
    return (theme === 'dark' ? dark : light)[(day - 1) % 4];
}
