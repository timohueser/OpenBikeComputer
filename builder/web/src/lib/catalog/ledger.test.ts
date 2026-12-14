// The size ledger: what deserves a warning, and when a price is final. A coverage
// warning must not hatch an entire country because its coarse cells are — normally,
// unavoidably — partial.

import { describe, expect, it } from "vitest";
import { ledgerFor, ledgerForRegion } from "./ledger";
import { resolveSelection, type BoxPart, type RegionPart, type SelectionContext } from "./selection";
import { cellSquare, parseCellId } from "../core/grid";
import { exampleCatalog, fixtureIndices } from "./testdata";

const indices = fixtureIndices(exampleCatalog, {
    // Partial coarse cells are the normal state at country scale: a 2^20 cell is
    // ≈ 9 100 km², and no such cell is fully interior to Switzerland.
    coarse: [{ id: "20/0301/0263", bytes: 2088, partial: true }],
    mid: [{ id: "19/0602/0526", bytes: 1064 }],
    fine: [
        { id: "18/1204/1052", bytes: 552 },
        { id: "18/1204/1053", bytes: 424, partial: true },
    ],
    network: [
        { id: "18/1204/1052", bytes: 296 },
        { id: "18/1204/1053", bytes: 168 },
    ],
});
const ctx: SelectionContext = { catalog: exampleCatalog, indices, regionCells: new Map() };
const A = cellSquare(parseCellId("18/1204/1052"));
const B = cellSquare(parseCellId("18/1204/1053"));

function box(id: string, span: { minLat: number; minLon: number; maxLat: number; maxLon: number }): BoxPart {
    return { kind: "box", id, name: id, box: span };
}

const overA = box("a", { minLat: A.minLat + 1, minLon: A.minLon + 1, maxLat: A.maxLat - 1, maxLon: A.maxLon - 1 });
const overAB = box("ab", { minLat: A.minLat + 1, minLon: A.minLon + 1, maxLat: A.maxLat - 1, maxLon: B.maxLon - 1 });

function ledgerOf(...parts: BoxPart[]) {
    return ledgerFor(resolveSelection({ parts }, ctx), exampleCatalog, indices);
}

describe("ledgerFor", () => {
    it("names the core band's line, which sizes the assembly scratch", () => {
        expect(ledgerOf(overA).core).toMatchObject({ band: "network", bytes: 296 });
    });

    it("does not warn about a partial coarse cell — that is context, and normal", () => {
        // Selection A: coarse partial, nothing else partial, no holes.
        const ledger = ledgerOf(overA);
        expect(ledger.coverage.partialContextCount).toBe(1);
        expect(ledger.coverage.partialDetailCount).toBe(0);
        expect(ledger.coverage.hasWarnings).toBe(false);
    });

    it("does warn about a partial cell in a band a rider reads detail from", () => {
        const ledger = ledgerOf(overAB);
        expect(ledger.coverage.partialDetailByBand.get("fine")).toEqual(["18/1204/1053"]);
        expect(ledger.coverage.partialDetailCount).toBe(1);
        expect(ledger.coverage.partialContextCount).toBe(1);
        expect(ledger.coverage.hasWarnings).toBe(true);
    });

    it("says nothing is final while a band's index is missing", () => {
        const partial = { ...ctx, indices: new Map([["fine", indices.get("fine")!]]) };
        const ledger = ledgerFor(
            resolveSelection({ parts: [overA] }, partial),
            exampleCatalog,
            partial.indices,
        );
        expect(ledger.unresolvedBands).toEqual(["coarse", "mid", "network"]);
        expect(ledger.isFinal).toBe(false);
    });

    it("says nothing is final while a region's cell list is still arriving", () => {
        // The half-second in which the card would otherwise state, with total
        // confidence and no holes, that DACH costs 0 B.
        const region: RegionPart = {
            kind: "region",
            id: "region-1",
            name: "Switzerland",
            regionId: "europe/switzerland",
        };
        const ledger = ledgerFor(
            resolveSelection({ parts: [region] }, ctx),
            exampleCatalog,
            indices,
        );
        expect(ledger.totalBytes).toBe(0);
        expect(ledger.unresolvedParts).toEqual(["region-1"]);
        expect(ledger.unresolvedBands).toEqual([]);
        expect(ledger.isFinal).toBe(false);
        // A selection of things that *are* resolved is final, so the flag means
        // something rather than being permanently lit.
        expect(ledgerOf(overA).isFinal).toBe(true);
    });
});

describe("pricing a region from the root (OBCC §6)", () => {
    it("prices a named region from the root alone, terrain on top when the catalog has it", () => {
        const entry = exampleCatalog.regions[0];
        expect(ledgerForRegion(exampleCatalog, entry).totalBytes).toBe(entry.bytes + entry.terrain!.bytes + entry.article_bytes);
        expect(ledgerForRegion({ ...exampleCatalog, terrain: null }, entry).totalBytes).toBe(entry.bytes + entry.article_bytes);
    });
});
