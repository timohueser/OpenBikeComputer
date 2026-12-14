// The browser grid boundary. `builder/wasm/src/browser.rs` does its own float arithmetic
// (floor, clamp, the enumeration ceiling, the id spelling) over `obc_formats::grid`, and has
// no Rust tests of its own, so its edges are pinned here. The shared lattice arithmetic is
// owned by the Rust tests of `host/obc-map-core/src/grid.rs`.

import { describe, expect, it } from "vitest";
import {
    axisCells,
    cellContaining,
    cellId,
    cellsIntersecting,
    cellSquare,
    coverageBbox,
    formatCellId,
    GRID_ORIGIN,
    GridError,
    idWidth,
    MAX_CELL_LOG2,
    MAX_ENUMERATED_CELLS,
    MIN_CELL_LOG2,
    parseCellId,
    WORLD_SIDE,
} from "../core/grid";

describe("cell identity", () => {
    it.each([
        ["18/2048/0", "2^18 has 2048 cells per axis, so 2048 is past the end"],
        ["9/0/0", "2^9 is below the grid's minimum size"],
        ["29/0/0", "2^29 is above the maximum"],
        ["18/-1/0", "a negative index is not an index"],
        ["18/0", "too few parts"],
        ["18/0/0/0", "too many parts"],
        ["18/0/0x1", "not a decimal"],
    ])("rejects %s (%s)", (id) => {
        expect(() => parseCellId(id)).toThrow(GridError);
    });
});

describe("cellContaining", () => {
    it("owns a square half-open and floors at and below the origin, where trunc differs", () => {
        const s = 2 ** 18;
        expect(cellContaining(18, GRID_ORIGIN, GRID_ORIGIN)).toEqual(cellId(18, 0, 0));
        expect(cellContaining(18, GRID_ORIGIN + s - 1, GRID_ORIGIN + s)).toEqual(cellId(18, 0, 1));
        expect(cellContaining(18, GRID_ORIGIN - 1, GRID_ORIGIN - 1)).toEqual({ log2: 18, i: -1, j: -1 });
        expect(cellContaining(18, GRID_ORIGIN - s - 1, GRID_ORIGIN - s)).toEqual({ log2: 18, i: -2, j: -1 });
        // A below-origin answer cannot be mistaken for a published square.
        expect(() => cellId(18, -1, 0)).toThrow(GridError);
    });
});

describe("cellsIntersecting", () => {
    it("covers the box and the cells its edges fall in", () => {
        const a = parseCellId("18/1204/1052");
        const { minLat, minLon, maxLat, maxLon } = cellSquare(a);
        const one = cellsIntersecting(18, {
            minLat: minLat + 1,
            minLon: minLon + 1,
            maxLat: maxLat - 1,
            maxLon: maxLon - 1,
        });
        expect(one).toEqual([a]);

        // Reaching the shared edge brings the neighbour along, because a vertex
        // exactly on the line belongs to it.
        const two = cellsIntersecting(18, {
            minLat: minLat + 1,
            minLon: minLon + 1,
            maxLat: maxLat - 1,
            maxLon,
        });
        expect(two).toEqual([a, cellId(18, a.i, a.j + 1)]);

        const four = cellsIntersecting(18, { minLat: minLat + 1, minLon: minLon + 1, maxLat, maxLon });
        expect(four).toHaveLength(4);
        for (let k = 1; k < four.length; k++) {
            const prev = four[k - 1];
            const next = four[k];
            expect(prev.i < next.i || (prev.i === next.i && prev.j < next.j)).toBe(true);
        }
    });

    it("returns nothing for an inverted box", () => {
        expect(cellsIntersecting(18, { minLat: 10, minLon: 10, maxLat: 0, maxLon: 20 })).toEqual([]);
        expect(cellsIntersecting(18, { minLat: 0, minLon: 20, maxLat: 10, maxLon: 10 })).toEqual([]);
    });

    it("enumerates up to the ceiling and refuses one row more", () => {
        const s = 2 ** 18;
        const side = Math.sqrt(MAX_ENUMERATED_CELLS);
        const rows = (n: number) => ({ minLat: GRID_ORIGIN, minLon: GRID_ORIGIN, maxLat: GRID_ORIGIN + (n - 1) * s, maxLon: GRID_ORIGIN + (side - 1) * s });
        expect(cellsIntersecting(18, rows(side))).toHaveLength(MAX_ENUMERATED_CELLS);
        expect(() => cellsIntersecting(18, rows(side + 1))).toThrow(/smaller area/);
    });

    it("covers nothing for a box wholly outside the world box", () => {
        // Clamping one of these would hand back a strip of edge cells covering
        // ground the box never touched — a selection the user did not draw.
        const s = 2 ** 18;
        const past = GRID_ORIGIN + WORLD_SIDE;
        expect(
            cellsIntersecting(18, { minLat: GRID_ORIGIN - 4 * s, minLon: 0, maxLat: GRID_ORIGIN - s, maxLon: s }),
        ).toEqual([]);
        expect(cellsIntersecting(18, { minLat: 0, minLon: past, maxLat: s, maxLon: past + 4 * s })).toEqual([]);
        // Touching the world box's own edge is still inside it.
        expect(cellsIntersecting(18, { minLat: GRID_ORIGIN - s, minLon: GRID_ORIGIN, maxLat: GRID_ORIGIN, maxLon: GRID_ORIGIN })).toEqual([
            { log2: 18, i: 0, j: 0 },
        ]);
    });
});

describe("coverageBbox", () => {
    it("is null for no cells, so a focus on nothing moves no map", () => {
        expect(coverageBbox([])).toBeNull();
    });

    // `obc_grid_coverage` of builder/wasm/src/browser.rs has no Rust test of its own.
    it("is the union's box", () => {
        const box = coverageBbox([parseCellId("18/1204/1052"), parseCellId("18/1205/1053")]);
        expect(box).toEqual({ minLat: 47_185_920, minLon: 7_340_032, maxLat: 47_710_208, maxLon: 7_864_320 });
    });
});

describe("properties", () => {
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

    it("round-trips every id through format and parse", () => {
            // The canonical spelling is this app's map key, so `parse ∘ format` not being
            // the identity would be two entries for one cell.
        const rnd = seededRandom(0x1203_1052);
        for (let n = 0; n < 500; n++) {
            const log2 = MIN_CELL_LOG2 + Math.floor(rnd() * (MAX_CELL_LOG2 - MIN_CELL_LOG2 + 1));
            const axis = axisCells(log2);
            const cell = cellId(log2, Math.floor(rnd() * axis), Math.floor(rnd() * axis));
            const spelling = formatCellId(cell);
            expect(parseCellId(spelling)).toEqual(cell);
            expect(formatCellId(parseCellId(spelling))).toBe(spelling);
            // …and the spelling is the width fixed for that size, which is
            // what makes a plain string sort the same as an (i, j) sort.
            expect(spelling.split("/")[1]).toHaveLength(idWidth(log2));
        }
    });

    it("puts every point's own cell inside the covering of any box around it", () => {
            // `cellContaining ⊆ cellsIntersecting`: the one relation a selection depends
            // on, since a box is resolved with the second and a route point is reasoned
            // about with the first. A drift between them is a hole exactly where the user
            // pointed.
        const rnd = seededRandom(0x4718_5920);
        const between = (lo: number, hi: number) => Math.round(lo + rnd() * (hi - lo));
        for (let n = 0; n < 500; n++) {
            const log2 = 10 + Math.floor(rnd() * 11);
            const lat = between(-85_000_000, 85_000_000);
            const lon = between(-179_000_000, 179_000_000);
            const box = {
                minLat: lat - between(0, 4 * 2 ** log2),
                minLon: lon - between(0, 4 * 2 ** log2),
                maxLat: lat + between(0, 4 * 2 ** log2),
                maxLon: lon + between(0, 4 * 2 ** log2),
            };
            const own = formatCellId(cellContaining(log2, lat, lon));
            expect(cellsIntersecting(log2, box).map(formatCellId)).toContain(own);
        }
    });
});
