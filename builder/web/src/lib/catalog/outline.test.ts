// The coverage drawing, checked by the invariants every cell set must keep rather than by
// the shapes one walk happens to produce: the rectangles tile the cells exactly, and the
// rings enclose exactly the cells' area, each ring closed and free of collinear
// vertices. A ring may touch itself where one patch pinches against itself. The random sets vary in count (empty included), density and footprint, so
// they contain blocks, staircases, holes and diagonal pinches.

import { describe, expect, it } from "vitest";
import { cellSize, cellSquare, GridError, onGridLine, type CellId } from "../core/grid";
import { coverageRings, mergeCellRects, type RingPoint } from "./outline";

const LOG2 = 18;
const S = cellSize(LOG2);

/** mulberry32: seeded, so a red run names a case. */
function seededRandom(seed: number): () => number {
    let s = seed;
    return () => {
        s = (s + 0x6d2b_79f5) | 0;
        let t = Math.imul(s ^ (s >>> 15), 1 | s);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
    };
}

/** A random set inside a `side × side` window, duplicates included. */
function randomCells(rnd: () => number): CellId[] {
    const side = 1 + Math.floor(rnd() * 8);
    const density = rnd();
    const out: CellId[] = [];
    for (let i = 0; i < side; i++) {
        for (let j = 0; j < side; j++) if (rnd() < density) out.push({ log2: LOG2, i: 1000 + i, j: 1000 + j });
    }
    if (out.length && rnd() < 0.2) out.push(out[0]);
    return out;
}

const distinct = (cells: CellId[]) => new Set(cells.map((c) => `${c.i}/${c.j}`)).size;

/** Signed area in (lon, lat): positive is counter-clockwise. */
function signedArea(ring: RingPoint[]): number {
    let sum = 0;
    for (let k = 1; k < ring.length; k++) sum += ring[k - 1][1] * ring[k][0] - ring[k][1] * ring[k - 1][0];
    return sum / 2;
}

/** Runs `check` over 100 random sets for each of several seeds. */
function forRandomSets(check: (set: CellId[]) => void): void {
    for (const seed of [1, 2, 3, 0x1204_1052]) {
        const rnd = seededRandom(seed);
        for (let n = 0; n < 100; n++) check(randomCells(rnd));
    }
}

describe("mergeCellRects", () => {
    it("tiles exactly the cells: every cell in one rectangle, no rectangle beyond them", () => {
        forRandomSets((set) => {
            const rects = mergeCellRects(set);
            const area = rects.reduce((sum, r) => sum + ((r.maxLat - r.minLat) / S) * ((r.maxLon - r.minLon) / S), 0);
            expect(area).toBe(distinct(set));
            for (const cell of set) {
                const sq = cellSquare(cell);
                const holding = rects.filter((r) => r.minLat <= sq.minLat && sq.maxLat <= r.maxLat && r.minLon <= sq.minLon && sq.maxLon <= r.maxLon);
                expect(holding).toHaveLength(1);
            }
        });
    });

    it("collapses a solid block into one rectangle", () => {
        const block: CellId[] = [];
        for (let i = 0; i < 50; i++) for (let j = 0; j < 40; j++) block.push({ log2: LOG2, i: 100 + i, j: 200 + j });
        expect(mergeCellRects(block)).toHaveLength(1);
    });
});

describe("coverageRings", () => {
    it("encloses exactly the cells' area with closed rings that turn at every vertex", () => {
        forRandomSets((set) => {
            const rings = coverageRings(set);
            // Outer rings run counter-clockwise and holes clockwise, so only the right
            // winding sums to the area.
            expect(rings.reduce((sum, r) => sum + signedArea(r), 0)).toBe(distinct(set) * S * S);
            for (const ring of rings) {
                expect(ring[0]).toEqual(ring.at(-1));
                const open = ring.slice(0, -1);
                open.forEach((here, k) => {
                    const before = open[(k - 1 + open.length) % open.length];
                    const after = open[(k + 1) % open.length];
                    expect(onGridLine(here[0], LOG2) && onGridLine(here[1], LOG2)).toBe(true);
                    const turn = (here[0] - before[0]) * (after[1] - here[1]) - (here[1] - before[1]) * (after[0] - here[0]);
                    expect(turn).not.toBe(0);
                });
            }
        });
    });

    it("splits a diagonal pinch of two patches into two rings rather than a figure-of-eight", () => {
        const rings = coverageRings([{ log2: LOG2, i: 0, j: 0 }, { log2: LOG2, i: 1, j: 1 }]);
        expect(rings.map((r) => [r.length, signedArea(r)])).toEqual([[5, S * S], [5, S * S]]);
    });
});

it("refuses a set of two cell sizes", () => {
    const mixed = [{ log2: 18, i: 1204, j: 1052 }, { log2: 20, i: 301, j: 263 }];
    expect(() => mergeCellRects(mixed)).toThrow(GridError);
    expect(() => coverageRings(mixed)).toThrow(GridError);
});
