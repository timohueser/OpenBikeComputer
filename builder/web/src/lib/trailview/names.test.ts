// @vitest-environment happy-dom
import { expect, it } from 'vitest';
import { candidates, landmarkAt, prominence } from './names';
import { lakeCentre, type Landmark } from './landmarks';

function anchor(kind: Landmark['kind'], x: number, y: number) {
    return { place: { name: kind, kind, lon: 0, lat: 0 }, x, y, score: 0 };
}

it('keeps the displayed summit on the way to its name but allows a precise pick of its neighbour', () => {
    const main = anchor('summit', 100, 100), side = anchor('summit', 91, 101), peaks = [side, main];
    const shown = new Map([[main, new DOMRect(65, 54, 70, 22)]]);
    for (const y of [86, 80, 65]) expect(landmarkAt(peaks, shown, 88, y)).toBe(main);
    expect(landmarkAt(peaks, shown, 91, 100)).toBe(side);
    expect(landmarkAt(peaks, new Map(), 88, 86)).toBe(side);
});

it('leaves room for another summit when an intervening label could not fit', () => {
    const row = Array.from({ length: 9 }, (_, i) => anchor('village', 80 + 120 * i, 400));
    const main = anchor('summit', 100, 100), side = anchor('summit', 160, 100), next = anchor('summit', 220, 100);
    const all = [...row, main, side, next];
    const labels = all.map(a => ({
        anchor: { ...a, score: 2 }, node: document.createElement('div'), rect: new DOMRect(a.x - 30, a.y - 44, 60, 20),
    }));
    expect(candidates(labels, 650).map(item => item.anchor.x)).toEqual([...row.map(a => a.x), main.x, next.x]);
    expect(landmarkAt(all, new Map(), 160, 100)).toBe(side);
});

it('favours a distinct skyline and a foreground crest over a shoulder or a flat stretch of ridge', () => {
    const score = (depth: (x: number, y: number) => number) => prominence(200, 150, 1000, 800, depth);
    const peak = (background: number) => score((x, y) => y < 150 + Math.abs(x - 200) / 2 ? background : 1000);
    const ridge = score((_, y) => y < 150 ? Infinity : 1000);
    const shoulder = score((x, y) => y < 150 + (x - 200) / 2 ? Infinity : 1000);
    expect(peak(Infinity)).toBeGreaterThan(peak(2000));
    expect(peak(2000)).toBeGreaterThan(shoulder);
    expect(peak(2000)).toBeGreaterThan(ridge);
});

it('only picks mountains, even when the pointer is over a visible lake or village', () => {
    const lake = anchor('lake', 100, 100), village = anchor('village', 220, 100);
    const places = [lake, village];
    const shown = new Map(places.map(a => [a, new DOMRect(a.x - 30, 90, 60, 20)]));
    for (const a of places) expect(landmarkAt(places, shown, a.x, a.y)).toBeUndefined();
});

it('centres a cropped lake name on open water and skips a sliver at the edge', () => {
    const mask = [
        '.........###',
        '.......#####',
        '......######',
        '.......#####',
        '.........###',
    ];
    const cells = new Set<number>();
    mask.join(' ').split('').forEach((c, i) => { if (c === '#') cells.add(i); });
    const cols = mask[0].length;
    expect(lakeCentre(cells, cols, 2)).toBe(2 * (cols + 1) + 9);
    expect(lakeCentre(new Set([11, 24, 37, 50, 63]), cols, 2)).toBeUndefined();
});
