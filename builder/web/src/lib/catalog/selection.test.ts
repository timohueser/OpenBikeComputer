// Composing a selection out of parts, and attributing its bytes back to them.
//
// The scenario is a small corner of the example catalog's grid: three fine cells
// around `18/1204/1052`, their two mid parents, the one coarse cell over all of
// it, and the network cells beside the fine ones. Small enough to state every
// expected id by hand, which is the point — a union computed by a test that
// computes it the same way proves nothing.

import { describe, expect, it } from "vitest";
import { cellSquare, parseCellId } from "../core/grid";
import { CatalogFormatError } from "./parse";
import { parseRegionCells } from "./satellites";
import {
    emptySelection,
    resolveSelection,
    SelectionResolver,
    withoutPart,
    withPart,
    type BoxPart,
    type RegionPart,
    type SelectionContext,
} from "./selection";
import { EXAMPLE_REGION_CELLS, exampleCatalog, exampleTerrainIndex, fixtureIndices } from "./testdata";

const indices = fixtureIndices(exampleCatalog, {
    coarse: [{ id: "20/0301/0263", bytes: 2088, partial: true }],
    mid: [
        { id: "19/0602/0526", bytes: 1064 },
        { id: "19/0602/0527", bytes: 900 },
    ],
    fine: [
        { id: "18/1204/1052", bytes: 552 },
        { id: "18/1204/1053", bytes: 424, partial: true },
        { id: "18/1205/1052", bytes: 600 },
    ],
    network: [
        { id: "18/1204/1052", bytes: 296 },
        { id: "18/1204/1053", bytes: 168 },
        { id: "18/1205/1052", bytes: 300 },
    ],
}, { fine: [{ start: "18/1204/1055", end: "18/1204/1055" }] });

const swissCells = parseRegionCells(
    EXAMPLE_REGION_CELLS,
    exampleCatalog,
    exampleCatalog.regions.find((r) => r.id === "europe/switzerland")!,
);

const ctx: SelectionContext = {
    catalog: exampleCatalog,
    indices,
    regionCells: new Map([["europe/switzerland", swissCells]]),
};

const A = cellSquare(parseCellId("18/1204/1052"));

/** A box strictly inside cell A, so it names exactly one fine cell. */
const insideA: BoxPart = {
    kind: "box",
    id: "box-1",
    name: "Drawn area",
    box: { minLat: A.minLat + 1000, minLon: A.minLon + 1000, maxLat: A.maxLat - 1000, maxLon: A.maxLon - 1000 },
};

const region: RegionPart = {
    kind: "region",
    id: "region-1",
    name: "Switzerland",
    regionId: "europe/switzerland",
};

describe("selection composition", () => {
    it("adds, replaces by id, and removes", () => {
        const before = withPart(withPart(emptySelection(), insideA), region);
        // An edit replaces the row where it is. A parts list that reordered
        // itself every time a box was nudged is a list nobody can read.
        const selection = withPart(before, { ...insideA, name: "Renamed" });
        expect(selection.parts.map((p) => [p.id, p.name])).toEqual([["box-1", "Renamed"], ["region-1", "Switzerland"]]);
        expect(withoutPart(selection, "region-1").parts.map((p) => p.id)).toEqual(["box-1"]);
        // Nothing mutates: a stale reference is still the selection it was.
        expect(before.parts.map((p) => p.name)).toEqual(["Drawn area", "Switzerland"]);
        expect(selection.parts).toHaveLength(2);
    });
});

describe("resolveSelection", () => {
    it("resolves a box per band, precisely at fine and generously at coarse", () => {
        const r = resolveSelection({ parts: [insideA] }, ctx);
        expect(r.cellsByBand.get("fine")).toEqual(["18/1204/1052"]);
        expect(r.cellsByBand.get("network")).toEqual(["18/1204/1052"]);
        expect(r.cellsByBand.get("mid")).toEqual(["19/0602/0526"]);
        expect(r.cellsByBand.get("coarse")).toEqual(["20/0301/0263"]);
        expect(r.missingByBand.size).toBe(0);
        expect(r.unresolvedBands).toEqual([]);
    });

    it("reads a region's stored cell list rather than deriving one", () => {
        const r = resolveSelection({ parts: [region] }, ctx);
        expect(r.cellsByBand.get("fine")).toEqual(["18/1204/1052", "18/1204/1053", "18/1204/1055"]);
        expect(r.parts[0].bytes).toBe(2088 + 1064 + 552 + 424 + 296 + 168);
    });

    it("refuses a region cell its band does not index — that is not a hole", () => {
        // The distinction the whole coverage drawing rests on. A hole is ground
        // nobody baked: legal, priced at nothing, drawn so the rider can accept
        // it. A region cell list naming a cell the band index does not carry is
        // a *broken publish* — a named cell with no bytes, size or digest — and
        // letting it fall into `missingByBand` would draw it as legal coverage
        // and price the download short.
        const broken: SelectionContext = {
            ...ctx,
            indices: fixtureIndices(exampleCatalog, {
                coarse: [{ id: "20/0301/0263", bytes: 2088, partial: true }],
                mid: [{ id: "19/0602/0526", bytes: 1064 }],
                // …but the region's list names 18/1204/1053 too.
                fine: [{ id: "18/1204/1052", bytes: 552 }],
                network: [
                    { id: "18/1204/1052", bytes: 296 },
                    { id: "18/1204/1053", bytes: 168 },
                ],
            }),
        };
        expect(() => resolveSelection({ parts: [region] }, broken)).toThrow(
            CatalogFormatError,
        );
        expect(() => resolveSelection({ parts: [region] }, broken)).toThrow(
            /18\/1204\/1053 is not in band "fine"'s index/,
        );
        // Composed with other parts, and with the region second: still refused,
        // rather than quietly counted once as a hole.
        expect(() => resolveSelection({ parts: [insideA, region] }, broken)).toThrow(
            CatalogFormatError,
        );
        // A band whose index has not loaded is not evidence of anything, so it
        // is not judged — the check runs again when it arrives.
        const stillLoading: SelectionContext = {
            ...broken,
            indices: new Map([["network", broken.indices.get("network")!]]),
        };
        expect(() => resolveSelection({ parts: [region] }, stillLoading)).not.toThrow();
    });

    it("resolves terrain by the same intersect rule, on the terrain grid (EL4, §13.3)", () => {
        const terrain = exampleTerrainIndex();
            // The example store is `2^13` squares; the box below is drawn over the first published
            // one, plus the void square beside it and one the store says nothing about — the three
            // answers the terrain model distinguishes.
        const first = cellSquare(parseCellId("13/38528/33664"));
        const wide: BoxPart = {
            kind: "box",
            id: "box-t",
            name: "Terrain box",
            box: { minLat: first.minLat + 1, minLon: first.minLon + 1, maxLat: first.maxLat - 1, maxLon: first.maxLon + 2 * 8192 },
        };
        const r = resolveSelection({ parts: [wide] }, { ...ctx, terrain });
        expect(r.terrain.cells).toEqual(["13/38528/33664", "13/38528/33665"]);
        expect(r.terrain.knownEmpty).toEqual(["13/38528/33667"]);
        expect(r.terrain.missing).toEqual(["13/38528/33666"]);
            // The example publishes 594 B per cell.
        expect(r.terrain.bytes).toBe(594 * 2);
    });

    it("takes a region's terrain from its published list, never from its outline", () => {
        const terrain = exampleTerrainIndex();
        const r = resolveSelection({ parts: [region] }, { ...ctx, terrain });
        // Exactly the region satellite's `terrain` array — two objects and the
        // one canonically void square.
        expect([...r.terrain.cells, ...r.terrain.knownEmpty].sort()).toEqual(swissCells.terrain);
        expect(r.terrain.missing).toEqual([]);
    });
});

describe("SelectionResolver", () => {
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

    /** Every list in a resolution, so two answers compare without caring which objects they are. */
    function shape(r: ReturnType<typeof resolveSelection>) {
        return {
            union: [...r.cellsByBand],
            missing: [...r.missingByBand],
            parts: r.parts.map((p) => [p.part.id, p.bytes, p.marginalBytes, [...p.cellsByBand], [...p.missingByBand], p.pending]),
            terrain: r.terrain,
            unresolvedBands: r.unresolvedBands,
            unresolvedParts: r.unresolvedParts,
        };
    }

    /** {@link indices} re-published: other sizes, and one cell fewer outside the region. */
    const republished = fixtureIndices(exampleCatalog, {
        coarse: [{ id: "20/0301/0263", bytes: 2000 }],
        mid: [{ id: "19/0602/0526", bytes: 1000 }],
        fine: [{ id: "18/1204/1052", bytes: 999 }, { id: "18/1204/1053", bytes: 424, partial: true }],
        network: [{ id: "18/1204/1052", bytes: 7 }, { id: "18/1204/1053", bytes: 8 }],
    }, { fine: [{ start: "18/1204/1055", end: "18/1204/1055" }] });
    const terrain = exampleTerrainIndex();
    const S = 2 ** 18;

    it("answers as resolving from scratch, through any sequence of edits, and reuses what did not change", () => {
        for (const seed of [1, 2, 3, 4]) {
            const rnd = seededRandom(seed);
            const pick = <T,>(list: readonly T[]): T => list[Math.floor(rnd() * list.length)];
            const resolver = new SelectionResolver();
            let selection = emptySelection();
            let context: SelectionContext = ctx;
            for (let step = 0; step < 40; step++) {
                const roll = rnd();
                const [before, beforeContext] = [selection, context];
                if (roll < 0.35) {
                    const minLat = A.minLat + Math.round((rnd() * 4 - 2) * S);
                    const minLon = A.minLon + Math.round((rnd() * 4 - 2) * S);
                    const box = { minLat, minLon, maxLat: minLat + Math.round(rnd() * 2 * S), maxLon: minLon + Math.round(rnd() * 2 * S) };
                    selection = withPart(selection, { kind: "box", id: `box-${Math.floor(rnd() * 4)}`, name: "Box", box });
                } else if (roll < 0.45) {
                    selection = withPart(selection, { kind: "region", id: "region-1", name: "Region", regionId: pick(["europe/switzerland", "europe/switzerland/basel-stadt"]) });
                } else if (roll < 0.6 && selection.parts.length) {
                    selection = withoutPart(selection, pick(selection.parts).id);
                } else {
                    // A band index arrives, is re-fetched or is missing; a region list arrives or not; terrain or none.
                    const band = pick(exampleCatalog.schema.bands).id;
                    const next = new Map(context.indices);
                    const source = pick([indices, republished, null]);
                    if (source) next.set(band, source.get(band)!);
                    else next.delete(band);
                    context = {
                        ...context,
                        indices: next,
                        regionCells: rnd() < 0.8 ? ctx.regionCells : new Map(),
                        terrain: rnd() < 0.5 ? terrain : null,
                    };
                }
                const start = resolver.stats.computed;
                expect(shape(resolver.resolve(selection, context))).toEqual(shape(resolveSelection(selection, context)));
                // An edit of the selection alone computes only the parts it made; the others are answered from the cache.
                if (context === beforeContext) {
                    const made = selection.parts.filter((part) => !before.parts.includes(part)).length;
                    expect(resolver.stats.computed - start).toBeLessThanOrEqual(made * context.indices.size);
                }
                // Nothing changed, so nothing is computed again, and no removed part is remembered.
                const computed = resolver.stats.computed;
                resolver.resolve(selection, context);
                expect(resolver.stats.computed).toBe(computed);
                expect(resolver.size).toBe(selection.parts.length * context.indices.size);
            }
        }
    });
});
