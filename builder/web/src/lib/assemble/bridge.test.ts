/**
 * The drift guard between the browser assembly path and the native one: the fixture cells are
 * assembled here and compared with what `cargo run -p obcm-assemble` wrote from the same input. It
 * proves the wasm build agrees with the native build, not that either is correct. Regenerate the
 * fixture with the two commands in `builder/wasm/tests/fixture.rs`.
 */

import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";

import {
    ASSEMBLE_ERROR_CODES,
    ASSEMBLE_PHASES,
    AssembleError,
    assembleCells as assemblePairedCells,
    estimateMemory,
} from "./bridge";
import type {
    AssembleCell,
    AssemblePhase,
    AssembleSources,
    AssembleTerrain,
    AssembleTerrainCell,
} from "./bridge";

function assembleCells(
    cells: Parameters<typeof assemblePairedCells>[0],
    schemaJson: string,
    skinJson: string,
    options?: Parameters<typeof assemblePairedCells>[4],
    ...rest: [
        Parameters<typeof assemblePairedCells>[5]?,
        Parameters<typeof assemblePairedCells>[6]?,
        Parameters<typeof assemblePairedCells>[7]?,
        Parameters<typeof assemblePairedCells>[8]?,
        Parameters<typeof assemblePairedCells>[9]?,
        Parameters<typeof assemblePairedCells>[10]?,
        Parameters<typeof assemblePairedCells>[11]?,
    ]
) {
    return assemblePairedCells(cells, schemaJson, skinJson, darkSkin, options, ...rest);
}

/** Walk up from this file to the repo root (the directory holding the fixture). */
function repoRoot(): string {
    let dir = dirname(fileURLToPath(import.meta.url));
    for (let up = 0; up < 12; up++) {
        if (existsSync(join(dir, "builder/wasm/tests/fixture/cells.json"))) return dir;
        dir = dirname(dir);
    }
    throw new Error("could not locate the repo root from " + import.meta.url);
}

const FIXTURE = join(repoRoot(), "builder/wasm/tests/fixture");

/** The cutter's provenance sidecar, verbatim. It is also the schema document the engine parses. */
const sidecar = readFileSync(join(FIXTURE, "cells.json"), "utf8");
const skin = readFileSync(join(FIXTURE, "skin.json"), "utf8");
const darkSkin = readFileSync(join(FIXTURE, "dark-skin.json"), "utf8");

/** Every cell the sidecar lists, in the order it lists them. */
function cells(): AssembleCell[] {
    const doc = JSON.parse(sidecar) as { cells: { id: string; band: string; path: string; partial?: boolean }[] };
    return doc.cells.map((c) => ({
        id: c.id,
        band: c.band,
        partial: c.partial ?? false,
        bytes: new Uint8Array(readFileSync(join(FIXTURE, c.path))),
    }));
}

/** The fixture's terrain sidecar — the catalog's lattice and its published cells. */
const terrainSidecar = JSON.parse(readFileSync(join(FIXTURE, "terrain.json"), "utf8")) as {
    posting_log2: number;
    cell_log2: number;
    cells: { id: string; path: string; sha256: string }[];
};

/** The fixture's fourth square is canonically void, so it has no object at all. */
function terrain(): { lattice: AssembleTerrain; cells: AssembleTerrainCell[] } {
    return {
        lattice: { postingLog2: terrainSidecar.posting_log2, cellLog2: terrainSidecar.cell_log2 },
        cells: terrainSidecar.cells.map((c) => ({
            id: c.id,
            sha256: c.sha256,
            bytes: new Uint8Array(readFileSync(join(FIXTURE, c.path))),
        })),
    };
}

/** `map.obcm` carries the spliced raster; `flat.obcm` is the same selection without terrain. */
function expectedMap(variant: "map" | "flat"): Uint8Array {
    const path = join(FIXTURE, "expected", `${variant}.obcm`);
    expect(existsSync(path), `${path} is missing — see builder/wasm/tests/fixture.rs`).toBe(true);
    return new Uint8Array(readFileSync(path));
}

/** Fail on the first differing byte with its index and both values, instead of dumping two
 *  multi-KB arrays. */
function expectSameBytes(actual: Uint8Array, want: Uint8Array, what: string): void {
    const n = Math.min(actual.length, want.length);
    for (let i = 0; i < n; i++) {
        if (actual[i] !== want[i]) {
            throw new Error(
                `${what}: first difference at byte ${i} — wasm produced 0x${actual[i].toString(16)}, ` +
                    `the native CLI has 0x${want[i].toString(16)} (lengths ${actual.length} vs ${want.length})`,
            );
        }
    }
    expect(actual.length, `${what}: length`).toBe(want.length);
}

const OPTIONS = { acceptPartial: true };

/**
 * The fixture's cells as the browser has them: identities here, bytes behind a synchronous read
 * callback. That callback is `FileSystemSyncAccessHandle.read()` in the browser, which Node lacks.
 */
class Reads {
    readonly blobs = cells().map((c) => c.bytes);
    /** Every call, so the block cache's effect can be counted rather than assumed. */
    readonly calls: { slot: number; offset: number; length: number }[] = [];
    /** Refuse every read of this slot, as a closed handle does. */
    refuse: number | null = null;
    /** …and throw on this one, which a broken handle does instead. */
    throwAt: number | null = null;

    sources(): AssembleSources {
        return {
            cells: cells().map((c, i) => ({
                id: c.id,
                band: c.band,
                partial: c.partial,
                byteLength: this.blobs[i].length,
                key: `cell-${i}`,
            })),
            read: (slot, offset, into) => {
                this.calls.push({ slot, offset, length: into.byteLength });
                if (slot === this.throwAt) throw new Error("the sync access handle is closed");
                if (slot === this.refuse) return false;
                into.set(this.blobs[slot].subarray(offset, offset + into.byteLength));
                return true;
            },
        };
    }
}

describe("assembleCells", () => {
    it("passes detached peaks through the wasm boundary without losing content", async () => {
        const input = cells();
        const peaks: Uint8Array[] = [];
        for (const cell of input) {
            const view = new DataView(cell.bytes.buffer, cell.bytes.byteOffset, cell.bytes.byteLength);
            const start = view.getUint32(57, true) * 16;
            if (start) {
                const length = view.getUint32(start + 16, true);
                peaks.push(cell.bytes.slice(start, start + length));
                cell.bytes.fill(0, 57, 65);
            }
        }
        expect(peaks.length).toBeGreaterThan(0);
        const out = await assembleCells(input, sidecar, skin, OPTIONS, undefined, [], terrain(), undefined,
            undefined, undefined, { landmarks: [], peaks });
        try {
            expectSameBytes(out.take(), expectedMap("map"), "detached peak bridge");
        } finally {
            out.release();
        }
    });

    it("reproduces the native CLI's bytes", async () => {
        const result = await assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [], terrain());
        expect(result.resident).toBe(true);
        const want = expectedMap("map");
        expect(result.byteLength).toBe(want.length);
        // The identity a device and the delivery check the map by.
        expect(result.sha256).toBe(createHash("sha256").update(want).digest("hex"));
        expect(result.summary.sha256).toBe(result.sha256);
        expectSameBytes(result.take(), want, "the assembled map");
        expect(result.warnings).toEqual([]);
        result.release();
    });

    it("keeps known-empty edge cells in bbox and coverage arithmetic without buffers", async () => {
        const base = await assembleCells(cells(), sidecar, skin, OPTIONS);
        const baseBox = base.summary.assembly_bbox_udeg as { span_log2: number };
        const baseCells = base.summary.cells;
        base.release();

        const result = await assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [
            { id: "20/0301/0264", band: "coarse" },
            { id: "18/1204/1056", band: "fine" },
            { id: "18/1204/1056", band: "network" },
        ]);
        const expanded = result.summary.assembly_bbox_udeg as { span_log2: number };
        expect(expanded.span_log2).toBeGreaterThan(baseBox.span_log2);
        expect(result.summary.cells).toBe(baseCells + 3);
        result.release();
    });

    it("rejects a known-empty identity that duplicates an artifact", async () => {
        await expect(
            assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [
                { id: "18/1204/1052", band: "fine" },
            ]),
        ).rejects.toMatchObject({ code: "input" });
    });

    /** Cells handed over as identities and read a block at a time, the way the browser reads them
     *  out of OPFS. The CLI's bytes prove the streamed path is not a different assembler. */
    it("reproduces the native CLI's bytes with the cells read from outside wasm memory", async () => {
        const store = new Reads();
        const result = await assembleCells(
            [],
            sidecar,
            skin,
            OPTIONS,
            undefined,
            [],
            terrain(),
            store.sources(),
        );
        expectSameBytes(result.take(), expectedMap("map"), "the assembled map, streamed in");
        // A path that found the bytes some other way would pass the comparison above and prove
        // nothing.
        expect(new Set(store.calls.map((c) => c.slot)).size).toBe(cells().length);
        result.release();
    });

    it("fails as io naming the cell when a read refuses", async () => {
        const store = new Reads();
        store.refuse = 1;
        await expect(
            assembleCells([], sidecar, skin, OPTIONS, undefined, [], undefined, store.sources()),
        ).rejects.toMatchObject({ code: "io" });
        await expect(
            assembleCells([], sidecar, skin, OPTIONS, undefined, [], undefined, store.sources()),
        ).rejects.toThrow(new RegExp(cells()[1].id.replace(/\//g, "/")));
    });

    /** It must not escape as an unclassified wasm exception: the run's cleanup branches on the code. */
    it("fails as io when a read throws", async () => {
        const store = new Reads();
        store.throwAt = 0;
        await expect(
            assembleCells([], sidecar, skin, OPTIONS, undefined, [], undefined, store.sources()),
        ).rejects.toMatchObject({ code: "io" });
    });

    /** The phases cross as bare strings, and the worker drops a progress message whose phase it
     *  does not know. */
    it("reports every phase by the names ASSEMBLE_PHASES lists, in order, ending at 1", async () => {
        const seen: { phase: AssemblePhase; fraction: number }[] = [];
        await assembleCells(cells(), sidecar, skin, OPTIONS, (phase, fraction) => {
            seen.push({ phase, fraction });
        });
        const order = seen.filter((s, i) => i === 0 || seen[i - 1].phase !== s.phase).map((s) => s.phase);
        expect(order).toEqual([...ASSEMBLE_PHASES]);
        expect(seen.at(-1)?.fraction).toBe(1);
    });

    it("aborts when the progress callback asks it to, as a cancellation", async () => {
        const attempt = assembleCells(cells(), sidecar, skin, OPTIONS, (phase) => phase === "write");
        await expect(attempt).rejects.toBeInstanceOf(AssembleError);
        await expect(attempt).rejects.toMatchObject({ code: "aborted" });
    });

    /** Losing a twenty-minute assembly to a typo in a progress bar would be worse than a dead bar,
     *  but a dead bar looks exactly like a hung assembler, so it warns once. */
    it("survives a progress callback that throws, and says so once", async () => {
        const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
        try {
            let calls = 0;
            const result = await assembleCells(cells(), sidecar, skin, OPTIONS, () => {
                calls++;
                throw new Error("the progress bar is broken");
            });
            expect(calls).toBeGreaterThan(5); // it kept being called
            expect(result.byteLength).toBeGreaterThan(0); // …and the assembly still finished
            expect(warn).toHaveBeenCalledTimes(1);
            expect(warn.mock.calls[0][0]).toMatch(/progress callback threw/);
            result.release();
        } finally {
            warn.mockRestore();
        }
    });

    /** The read-back is a precondition of writing a map. The Rust side pins that the option is
     *  parsed leniently; this pins that it is ignored rather than honoured. */
    it("ignores a skipVerify that a caller smuggles in", async () => {
        const sneaky = { ...OPTIONS, skipVerify: true, skip_verify: true } as Parameters<typeof assembleCells>[3];
        const result = await assembleCells(cells(), sidecar, skin, sneaky);
        expect(result.summary.verified?.chunks).toBeGreaterThan(0);
        result.release();
    });

    /** Returning an empty array the second time writes a 0-byte file to a card and reports success. */
    it("refuses a second take() instead of handing back an empty file", async () => {
        const result = await assembleCells(cells(), sidecar, skin, OPTIONS);
        expect(result.take().length).toBe(result.byteLength);
        expect(() => result.take()).toThrow(AssembleError);
        try {
            result.take();
        } catch (e) {
            expect((e as AssembleError).code).toBe("internal");
            expect((e as AssembleError).message).toMatch(/already taken/);
        }
        // …and the size and digest it reported before the take still read true.
        expect(result.byteLength).toBeGreaterThan(0);
        expect(result.sha256).toMatch(/^[0-9a-f]{64}$/);
        result.release();
    });

    /** Releasing twice is not an error: a `finally` block may well do both. */
    it("makes the map unavailable after a release", async () => {
        const result = await assembleCells(cells(), sidecar, skin, OPTIONS);
        result.release();
        expect(() => result.take()).toThrow(AssembleError);
        expect(() => result.release()).not.toThrow();
        // The identity survives the release — it is a snapshot, not a live reading.
        expect(result.sha256).toMatch(/^[0-9a-f]{64}$/);
        expect(result.byteLength).toBeGreaterThan(0);
    });

    /** The failure would not be a catchable exception but the module aborting, so the second caller
     *  is refused synchronously, before the first `await`, or the guard would never see the overlap. */
    it("refuses a second assembly while one is in flight", async () => {
        const first = assembleCells(cells(), sidecar, skin, OPTIONS);
        const second = assembleCells(cells(), sidecar, skin, OPTIONS);
        await expect(second).rejects.toMatchObject({ code: "internal" });
        await expect(second).rejects.toThrow(/already running/);
        (await first).release();
        // …and the guard clears: the next one runs.
        (await assembleCells(cells(), sidecar, skin, OPTIONS)).release();
    });

});

/**
 * The vocabularies that cross the wasm boundary as bare strings. The error codes are pinned against
 * the Rust source, because provoking all seven is not practical. A code renamed on one side only
 * would turn every `catch` that branches on it into a silent fall-through to `internal`.
 */
describe("the wire contract with driver.rs", () => {
    it("lists exactly the codes ErrorCode::as_str emits", () => {
        const driver = readFileSync(join(repoRoot(), "builder/wasm/src/driver.rs"), "utf8");
        const arms = driver.match(/ErrorCode::\w+ => "([a-z-]+)"/g);
        expect(arms, "ErrorCode::as_str no longer looks the way this test reads it").toBeTruthy();
        const codes = arms!.map((a) => a.replace(/.*"([a-z-]+)"/, "$1"));
        expect(codes.slice().sort()).toEqual([...ASSEMBLE_ERROR_CODES].sort());
    });
});

describe("estimateMemory", () => {
    const MB = 1_000_000;
    /** The builder's sort budget (`DownloadStep.svelte`). */
    const SORT = 256 * 1024 * 1024;
    /** An OPFS host with both escapes: cells streamed in, the map sunk straight out. */
    const ON_DISK = { inputOnDisk: true, outputSunk: true };

    /** The model is `estimate.rs`'s and tested there; this holds each argument to its place. */
    it("passes each argument to the estimator in its place", async () => {
        const sunk = await estimateMemory(271 * MB, 717 * MB, 0, SORT, ON_DISK);
        const kept = await estimateMemory(271 * MB, 717 * MB, 0, SORT, { inputOnDisk: true, outputSunk: false });
        expect(sunk.outputBytes).toBe(0);
        expect(kept.outputBytes).toBeGreaterThan(0);
        expect(kept.inputBytes).toBe(sunk.inputBytes);

        const buffered = await estimateMemory(271 * MB, 717 * MB, 0, SORT, { inputOnDisk: false, outputSunk: true });
        expect(buffered.inputBytes).toBe(717 * MB);
        // Terrain is handed over as buffers, so it stays resident when the cells stream.
        const terrain = await estimateMemory(271 * MB, 717 * MB, 450 * MB, SORT, ON_DISK);
        expect(terrain.inputBytes).toBe(sunk.inputBytes + 450 * MB);

        const tighter = await estimateMemory(271 * MB, 717 * MB, 0, 64 * 1024 * 1024, ON_DISK);
        expect(tighter.engineBytes).toBeLessThan(sunk.engineBytes);
        const phone = await estimateMemory(271 * MB, 717 * MB, 0, SORT, ON_DISK, 1024 ** 3);
        expect(phone.budgetBytes).toBe(1024 ** 3);
        expect(phone.peakBytes).toBe(sunk.peakBytes);
    });
});

/**
 * The host's own storage, as the wasm sink seam sees it. In the browser these five methods are one
 * OPFS `FileSystemSyncAccessHandle`; Node has neither, which is why the seam takes functions.
 */
class Sink {
    bytes = new Uint8Array(0);
    isSealed = false;
    readonly sealed: { sha256: string; byteLength: number }[] = [];
    /** Flip one byte at `seal`, behind the assembler's back. */
    corrupt: number | null = null;
    /** Refuse every `readAt`, as a closed handle does. */
    refuseReads = false;
    /** How many times the host was asked for bytes, so the read-back's cache can be counted. */
    reads = 0;

    create(): boolean {
        this.bytes = new Uint8Array(0);
        this.isSealed = false;
        return true;
    }

    write(bytes: Uint8Array): boolean {
        if (this.isSealed) return false;
        const grown = new Uint8Array(this.bytes.length + bytes.byteLength);
        grown.set(this.bytes);
        grown.set(bytes, this.bytes.length);
        this.bytes = grown;
        return true;
    }

    readAt(offset: number, into: Uint8Array): boolean {
        this.reads++;
        if (this.refuseReads) return false;
        if (!this.isSealed || offset + into.byteLength > this.bytes.length) return false;
        into.set(this.bytes.subarray(offset, offset + into.byteLength));
        return true;
    }

    seal(): boolean {
        this.isSealed = true;
        if (this.corrupt !== null) this.bytes[this.corrupt] ^= 0xff;
        return true;
    }

    /** The seam as `assembleCells` takes it. */
    seam() {
        return {
            create: () => this.create(),
            write: (bytes: Uint8Array) => this.write(bytes),
            readAt: (offset: number, into: Uint8Array) => this.readAt(offset, into),
            seal: () => this.seal(),
            sealed: (map: { sha256: string; byteLength: number }) => void this.sealed.push(map),
        };
    }
}

describe("the map sink", () => {
    /** If the sunk path produces the CLI's bytes, it is not a different assembler. */
    it("writes the native CLI's map without it ever entering wasm memory", async () => {
        const sink = new Sink();
        const result = await assembleCells(
            cells(),
            sidecar,
            skin,
            OPTIONS,
            undefined,
            [],
            terrain(),
            undefined,
            sink.seam(),
        );
        // The bytes are the host's, and asking for them says so rather than handing back an empty
        // file.
        expect(result.resident).toBe(false);
        expect(() => result.take()).toThrow(AssembleError);

        expectSameBytes(sink.bytes, expectedMap("map"), "the sunk map");

        // The host wrote these bytes without ever seeing them, so what it was told is all there is.
        expect(sink.sealed).toHaveLength(1);
        expect(sink.sealed[0].sha256).toBe(result.sha256);
        expect(sink.sealed[0].byteLength).toBe(result.byteLength);
        expect(sink.sealed[0].byteLength).toBe(sink.bytes.length);
        result.release();
    });

    /** With the bytes in a `Vec`, "read the map back" and "look at the map" are the same operation.
     *  With a sink the medium is the thing that can lie, and a read-back answering out of an
     *  in-memory copy would ship a corrupt map with a clean verdict. */
    it("fails verify when the sink corrupts a byte on the way to disk", async () => {
        const sink = new Sink();
        sink.corrupt = 0; // the OBCM magic, so what refuses is unmistakably the reader
        await expect(
            assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [], undefined, undefined, sink.seam()),
        ).rejects.toMatchObject({ code: "verify" });
        expect(sink.reads).toBeGreaterThan(0);
        // Verification is a precondition, so the corrupt file was never announced to the caller.
        expect(sink.sealed).toEqual([]);
    });

    /** The file exists and nobody knows which bytes are in it. */
    it("fails the run when the sealed report throws", async () => {
        const sink = new Sink();
        const seam = { ...sink.seam(), sealed: () => { throw new Error("the browser's storage went away"); } };
        await expect(
            assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [], undefined, undefined, seam),
        ).rejects.toMatchObject({ code: "io" });
    });
});

describe("the scratch store", () => {
    /** The browser's spill pool, modelled over buffers: minted ids, append-only streams, refusals
     *  where the real pool refuses. `failAppendAfter` is the disk filling mid-run. */
    class Scratch {
        readonly files = new Map<number, Uint8Array>();
        next = 0;
        created = 0;
        failAppendAfter = Infinity;
        appends = 0;

        seam() {
            return {
                create: () => {
                    this.created += 1;
                    const id = this.next++;
                    this.files.set(id, new Uint8Array(0));
                    return id;
                },
                append: (id: number, bytes: Uint8Array) => {
                    const have = this.files.get(id);
                    if (!have || ++this.appends > this.failAppendAfter) return false;
                    const grown = new Uint8Array(have.length + bytes.byteLength);
                    grown.set(have);
                    grown.set(bytes, have.length);
                    this.files.set(id, grown);
                    return true;
                },
                readAt: (id: number, offset: number, into: Uint8Array) => {
                    const have = this.files.get(id);
                    if (!have || offset + into.byteLength > have.length) return false;
                    into.set(have.subarray(offset, offset + into.byteLength));
                    return true;
                },
                len: (id: number) => this.files.get(id)?.length ?? -1,
                remove: (id: number) => this.files.delete(id),
            };
        }
    }

    /** The engine promises to remove what it creates, and a leak here is country-scale quota held
     *  for nothing in a real run. */
    it("spills through a wired scratch store, produces the same bytes, and removes what it made", async () => {
        const scratch = new Scratch();
        const result = await assembleCells(
            cells(),
            sidecar,
            skin,
            OPTIONS,
            undefined,
            [],
            terrain(),
            undefined,
            undefined,
            scratch.seam(),
        );
        expect(scratch.created).toBeGreaterThan(0); // the seam was genuinely exercised
        expect([...scratch.files.keys()]).toEqual([]); // …and the engine cleaned up after itself
        expectSameBytes(result.take(), expectedMap("map"), "the map, spilled through the pool");
        result.release();
    });

    it("reports a failing scratch store as io, naming the working area", async () => {
        const scratch = new Scratch();
        scratch.failAppendAfter = 0;
        await expect(
            assembleCells(cells(), sidecar, skin, OPTIONS, undefined, [], undefined, undefined, undefined, scratch.seam()),
        ).rejects.toMatchObject({ code: "io" });
    });

});
