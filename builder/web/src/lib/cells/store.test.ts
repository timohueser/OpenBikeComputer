/**
 * The downloaded-cell store, against a modelled origin private file system.
 *
 * Node has no OPFS, so the platform is stood up here, deliberately with the two behaviours that make
 * the real one hard rather than only the ones that make it work:
 *
 *   * A sync access handle is an exclusive lock. Opening one twice on the same file throws, which is
 *     what turns "close the handles when the run ends" into a correctness rule: the *second* run is
 *     where a leak shows up.
 *   * A file's size is what a torn write leaves. The store's identity check is name plus size, so a
 *     short file has to read as absent.
 *
 * What this cannot prove is that a browser's OPFS behaves like the model. That is what the write and
 * sync-read probes are for.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

import { exampleCatalog } from "../catalog/testdata";
import type { Catalog } from "../catalog/manifest";

class FakeFile {
    bytes = new Uint8Array(0);
    /** Open sync handles. The real thing allows exactly one. */
    locked = false;
    writeError: unknown = null;
    truncateError: unknown = null;
}

class FakeSyncHandle {
    constructor(
        private readonly file: FakeFile,
        readonly onClose: () => void,
    ) {}
    closed = false;
    read(into: Uint8Array, { at }: { at: number }): number {
        if (this.closed) throw new Error("the handle is closed");
        const from = this.file.bytes.subarray(at, at + into.byteLength);
        into.set(from);
        return from.byteLength;
    }
    write(from: Uint8Array, { at }: { at: number }): number {
        if (this.closed) throw new Error("the handle is closed");
        if (this.file.writeError) throw this.file.writeError;
        const end = at + from.byteLength;
        if (end > this.file.bytes.length) {
            const grown = new Uint8Array(end);
            grown.set(this.file.bytes);
            this.file.bytes = grown;
        }
        this.file.bytes.set(from, at);
        return from.byteLength;
    }
    truncate(size: number) {
        if (this.file.truncateError) throw this.file.truncateError;
        this.file.bytes = this.file.bytes.slice(0, size);
    }
    flush() {}
    close() {
        this.closed = true;
        this.onClose();
    }
}

class FakeDir {
    readonly files = new Map<string, FakeFile>();
    readonly dirs = new Map<string, FakeDir>();
    /** Every sync handle ever opened here, so a test can assert they were closed. */
    static handles: FakeSyncHandle[] = [];

    async getDirectoryHandle(name: string, options?: { create?: boolean }): Promise<FakeDir> {
        const existing = this.dirs.get(name);
        if (existing) return existing;
        if (!options?.create) throw new Error(`NotFoundError: ${name}`);
        const made = new FakeDir();
        this.dirs.set(name, made);
        return made;
    }

    async getFileHandle(name: string, options?: { create?: boolean }) {
        let file = this.files.get(name);
        if (!file) {
            if (!options?.create) throw new Error(`NotFoundError: ${name}`);
            file = new FakeFile();
            this.files.set(name, file);
        }
        const entry = file;
        return {
            // A real `getFile()` answers with a `File`, which is a `Blob` — the property
            // `readMapOutput` rests on, since it lets the page hand a gigabyte-scale map to a
            // download without reading it.
            async getFile() {
                return new Blob([entry.bytes.slice() as unknown as BlobPart]);
            },
            async createWritable() {
                let staged = new Uint8Array(0);
                return {
                    async write(data: Uint8Array) {
                        const grown = new Uint8Array(staged.length + data.byteLength);
                        grown.set(staged);
                        grown.set(data, staged.length);
                        staged = grown;
                    },
                    async close() {
                        entry.bytes = staged;
                    },
                };
            },
            async createSyncAccessHandle() {
                if (entry.locked) throw new Error(`NoModificationAllowedError: ${name} is already open`);
                entry.locked = true;
                const handle = new FakeSyncHandle(entry, () => (entry.locked = false));
                FakeDir.handles.push(handle);
                return handle;
            },
        };
    }

    async removeEntry(name: string, options?: { recursive?: boolean }): Promise<void> {
        void options;
        // A file another agent holds a sync handle on cannot be removed, exactly as in the browser.
        // That is what makes a sweep best-effort rather than a guarantee.
        if (this.files.get(name)?.locked) throw new Error(`NoModificationAllowedError: ${name} is open`);
        this.files.delete(name);
        this.dirs.delete(name);
    }

    async *entries(): AsyncIterableIterator<[string, { kind: string }]> {
        for (const name of this.dirs.keys()) yield [name, { kind: "directory" }];
        for (const name of this.files.keys()) yield [name, { kind: "file" }];
    }
}

/** Install a fresh OPFS and load the module against it. The store memoizes both
 *  probes, so every test gets its own module instance. */
async function withOpfs(root: FakeDir | null, quota?: { quota: number; usage: number }) {
    FakeDir.handles = [];
    vi.resetModules();
    vi.stubGlobal("navigator", {
        storage: root
            ? {
                  getDirectory: async () => root,
                  ...(quota ? { estimate: async () => quota } : {}),
              }
            : undefined,
    });
    return import("./store");
}

const opfs = () => new FakeDir();

/** What `obc-cells/<revision>/` holds, once something has been written there. */
function cellsIn(root: FakeDir, revision: string): FakeDir {
    return root.dirs.get("obc-cells")!.dirs.get(revision)!;
}

const KEY_A = "a".repeat(64);
const KEY_B = "b".repeat(64);

/** mulberry32: seeded, so a red run names its case. */
function seededRandom(seed: number): () => number {
    let a = seed >>> 0;
    return () => {
        a = (a + 0x6d2b79f5) >>> 0;
        let t = Math.imul(a ^ (a >>> 15), 1 | a);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
}
const SEEDS = [1, 2, 3, 0x1203_1052, 0xdead_beef];

function randomBytes(rnd: () => number, length: number): Uint8Array {
    return Uint8Array.from({ length }, () => Math.floor(rnd() * 256));
}

function concat(parts: readonly Uint8Array[]): Uint8Array {
    const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of parts) {
        out.set(p, at);
        at += p.length;
    }
    return out;
}

beforeEach(() => {
    vi.unstubAllGlobals();
});

describe("cellStoreRevision", () => {
    it("changes when the published cells could have, and not when the catalog is merely edited", async () => {
        const { cellStoreRevision } = await withOpfs(opfs());
        const base = cellStoreRevision(exampleCatalog);
        expect(base).toMatch(/^r[0-9a-f]{16}$/);
        expect(cellStoreRevision(exampleCatalog)).toBe(base);

        // A re-bake republishes the cell indices, so their pins move…
        const rebaked: Catalog = {
            ...exampleCatalog,
            cell_index: exampleCatalog.cell_index.map((c, i) => (i === 0 ? { ...c, sha256: KEY_A } : c)),
        };
        expect(cellStoreRevision(rebaked)).not.toBe(base);

        // …while a retouched skin or a renamed region does not republish a cell.
        const retouched: Catalog = { ...exampleCatalog, regions: [] };
        expect(cellStoreRevision(retouched)).toBe(base);
    });
});

describe("the write side", () => {
    it("keeps a cell under its digest and recognises it again", async () => {
        const root = opfs();
        const { openCellStore } = await withOpfs(root);
        const store = (await openCellStore("r1"))!;
        expect(store).not.toBeNull();

        expect(await store.has(KEY_A, 4)).toBe(false);
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        expect(await store.has(KEY_A, 4)).toBe(true);
        expect(cellsIn(root, "r1").files.get(KEY_A)!.bytes).toEqual(new Uint8Array([1, 2, 3, 4]));
    });

    /** The identity check is name plus size, and the size is the half that earns its keep: a write
     *  torn by a crash or a quota refusal leaves a short file, which must read as absent. */
    it("treats a short file as absent", async () => {
        const root = opfs();
        const { openCellStore } = await withOpfs(root);
        const store = (await openCellStore("r1"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        cellsIn(root, "r1").files.get(KEY_A)!.bytes = new Uint8Array([1, 2]);
        expect(await store.has(KEY_A, 4)).toBe(false);
        // …and re-fetching heals it, because `put` overwrites.
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        expect(await store.has(KEY_A, 4)).toBe(true);
    });

    /** A superseded bake's cells are dead weight, so opening the current revision is where they go.
     *  No timer, no setting, no growth. */
    it("sweeps the revisions it is not opening", async () => {
        const root = opfs();
        const { openCellStore } = await withOpfs(root);
        const old = (await openCellStore("r-old"))!;
        await old.put(KEY_A, new Uint8Array([1, 2, 3, 4]));

        const fresh = (await openCellStore("r-new"))!;
        await fresh.put(KEY_B, new Uint8Array([5, 6]));
        const home = root.dirs.get("obc-cells")!;
        expect([...home.dirs.keys()]).toEqual(["r-new"]);
        expect(await fresh.has(KEY_B, 2)).toBe(true);
    });

    it("discards one temporary revision without touching the store root", async () => {
        const root = opfs();
        const { discardCellStore, openCellStore } = await withOpfs(root);
        const store = (await openCellStore("r1"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));

        await discardCellStore("r1");
        expect(root.dirs.has("obc-cells")).toBe(true);
        expect(root.dirs.get("obc-cells")!.dirs.has("r1")).toBe(false);
        await expect(discardCellStore("missing")).resolves.toBeUndefined();
    });

    it("clears all downloaded cells on request", async () => {
        const root = opfs();
        const { clearCellStores, openCellStore } = await withOpfs(root);
        const store = (await openCellStore("r1"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));

        await clearCellStores();
        expect(root.dirs.has("obc-cells")).toBe(false);
        await expect(clearCellStores()).resolves.toBeUndefined();
    });

    it("clears every map-working directory on request", async () => {
        const root = opfs();
        const { clearMapWorkStorage, openCellStore } = await withOpfs(root);
        const store = (await openCellStore("r1"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        await root.getDirectoryHandle("obc-out", { create: true });
        await root.getDirectoryHandle("obc-scratch", { create: true });

        await clearMapWorkStorage();
        expect([...root.dirs.keys()]).toEqual([]);
    });

    it("counts and clears prior output and scratch without touching the cells", async () => {
        const root = opfs();
        const { clearAssemblyStorage, openCellStore, reclaimableAssemblyBytes } = await withOpfs(root);
        const store = (await openCellStore("kept"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        for (const [directory, size] of [["obc-out", 5], ["obc-scratch", 7]] as const) {
            const dir = await root.getDirectoryHandle(directory, { create: true });
            const writable = await (await dir.getFileHandle("old", { create: true })).createWritable();
            await writable.write(new Uint8Array(size));
            await writable.close();
        }

        expect(await reclaimableAssemblyBytes()).toBe(12);
        await clearAssemblyStorage();
        expect(root.dirs.has("obc-cells")).toBe(true);
        expect(root.dirs.has("obc-out")).toBe(false);
        expect(root.dirs.has("obc-scratch")).toBe(false);
    });

    it("discards only assembled output after direct delivery", async () => {
        const root = opfs();
        const { discardMapOutput, openCellStore } = await withOpfs(root);
        const store = (await openCellStore("kept"))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4]));
        await root.getDirectoryHandle("obc-out", { create: true });
        await root.getDirectoryHandle("obc-scratch", { create: true });

        await discardMapOutput();

        expect(root.dirs.has("obc-out")).toBe(false);
        expect(root.dirs.has("obc-cells")).toBe(true);
        expect(root.dirs.has("obc-scratch")).toBe(true);
        await expect(discardMapOutput()).resolves.toBeUndefined();
    });

    it("offers no store, sink, pool or sync reads where the browser has no OPFS", async () => {
        const mod = await withOpfs(null);
        expect(await mod.openCellStore("r1")).toBeNull();
        expect(await mod.cellStoreWritable()).toBe(false);
        expect(await mod.openMapSink()).toBeNull();
        expect(await mod.openScratchStore()).toBeNull();
        expect(await mod.syncReadsAvailable()).toBe(false);
    });

    /** Probed by writing and reading back, not by looking for a method: the fallback has to be
     *  chosen on what the browser does. */
    it("probes the write side for real", async () => {
        const root = opfs();
        const { cellStoreWritable } = await withOpfs(root);
        expect(await cellStoreWritable()).toBe(true);
        expect(root.dirs.get("obc-cells")!.files.has(".probe")).toBe(true);
    });

    it("admits only above the projected bytes plus margin, and believes a browser that will not say", async () => {
        const { hasRoomFor } = await withOpfs(opfs(), { quota: 1000, usage: 120 });
        expect(await hasRoomFor(800)).toBe(false);
        expect(await hasRoomFor(800, 1)).toBe(true);
        const { hasRoomFor: unmeasured } = await withOpfs(opfs());
        expect(await unmeasured(1e12)).toBe(true);
    });
});

describe("the read side", () => {
    async function seeded(revision = "r1") {
        const root = opfs();
        const mod = await withOpfs(root);
        const store = (await mod.openCellStore(revision))!;
        await store.put(KEY_A, new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]));
        await store.put(KEY_B, new Uint8Array([9, 10]));
        return { root, mod };
    }

    /** Keys repeat — a key is a content digest — and the real handle is an exclusive lock, so a
     *  reader that opened a file once per slot would throw here. */
    it.each(SEEDS)("reads every in-range slice of every slot and refuses every read past the end (seed %i)", async (seed) => {
        const rnd = seededRandom(seed);
        const root = opfs();
        const mod = await withOpfs(root);
        const store = (await mod.openCellStore("r1"))!;
        const files = new Map<string, Uint8Array>();
        for (let f = 0, n = 1 + Math.floor(rnd() * 4); f < n; f++) {
            const key = f.toString(16).padStart(64, "0");
            files.set(key, randomBytes(rnd, Math.floor(rnd() * 40)));
            await store.put(key, files.get(key)!);
        }
        const names = [...files.keys()];
        const keys = Array.from({ length: 1 + Math.floor(rnd() * 8) }, () => names[Math.floor(rnd() * names.length)]);
        const reader = await mod.openCellReader("r1", keys);
        try {
            for (let op = 0; op < 60; op++) {
                const slot = Math.floor(rnd() * keys.length);
                const want = files.get(keys[slot])!;
                const offset = Math.floor(rnd() * (want.length + 3));
                const into = new Uint8Array(1 + Math.floor(rnd() * 12));
                const fits = offset + into.length <= want.length;
                expect(reader.read(slot, offset, into)).toBe(fits);
                if (fits) expect(into).toEqual(want.subarray(offset, offset + into.length));
            }
        } finally {
            reader.close();
        }
    });

    /**
     * A sync access handle is an exclusive lock, so a run that leaks one does not fail — the *next*
     * run does, when it cannot open the same cell. Two sequential runs is the shape a rider produces
     * by pressing the button twice.
     */
    it("releases every handle, so a second run over the same cells succeeds", async () => {
        const { mod } = await seeded();
        for (let run = 0; run < 2; run++) {
            const reader = await mod.openCellReader("r1", [KEY_A, KEY_B]);
            expect(reader.read(0, 0, new Uint8Array(4))).toBe(true);
            reader.close();
            expect(reader.open).toBe(0);
            // The caller's `finally` may close again.
            expect(() => reader.close()).not.toThrow();
        }
        // Every handle the module opened for the cells was closed — the probe's own is closed too.
        expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([]);
    });

    /** A missing or locked cell rejects *before* the assembly starts, naming the key — and lets go
     *  of whatever it had already opened, or the retry would fail on a lock this failure created. */
    it("names the cell it could not open, and strands no lock doing it", async () => {
        const { mod } = await seeded();
        await expect(mod.openCellReader("r1", [KEY_A, "c".repeat(64)])).rejects.toThrow(/c{64}/);
        expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([]);
        // …so the same cells open cleanly on the next attempt.
        const reader = await mod.openCellReader("r1", [KEY_A]);
        reader.close();
    });

    /** The fallback for a browser with OPFS but no sync handles: the download still resumed, and
     *  the memory profile is what it was before. */
    it("reads whole cells back for a browser without sync handles", async () => {
        const { mod } = await seeded();
        expect(await mod.readCellBytes("r1", [KEY_B, KEY_A])).toEqual([
            new Uint8Array([9, 10]),
            new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]),
        ]);
    });

    it("probes the sync-read side for real, and releases the probe's handle", async () => {
        const { mod } = await seeded();
        expect(await mod.syncReadsAvailable()).toBe(true);
        expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([]);
    });
});

describe("the map sink", () => {
    /** What `obc-out/` holds. */
    function outIn(root: FakeDir): FakeDir {
        return root.dirs.get("obc-out")!;
    }

    /** The one entry the sink writes through, which both sides know as a constant. */
    const ENTRY = "map.part";

    /** Runs of different lengths through one entry: a longer run's tail must not survive past the end
     *  of a shorter one, and the read-back must refuse half a read. */
    it.each(SEEDS)("keeps exactly what each run wrote and reads it back by any range (seed %i)", async (seed) => {
        const rnd = seededRandom(seed);
        const root = opfs();
        const { openMapSink } = await withOpfs(root);
        const sink = (await openMapSink())!;
        try {
            for (let run = 0; run < 3; run++) {
                expect(sink.create()).toBe(true);
                const parts = Array.from({ length: Math.floor(rnd() * 6) }, () => randomBytes(rnd, Math.floor(rnd() * 30)));
                for (const part of parts) expect(sink.write(part)).toBe(true);
                expect(sink.seal()).toBe(true);
                const want = concat(parts);
                expect(outIn(root).files.get(ENTRY)!.bytes).toEqual(want);
                for (let op = 0; op < 20; op++) {
                    const offset = Math.floor(rnd() * (want.length + 3));
                    const into = new Uint8Array(1 + Math.floor(rnd() * 12));
                    const fits = offset + into.length <= want.length;
                    expect(sink.readAt(offset, into)).toBe(fits);
                    if (fits) expect(into).toEqual(want.subarray(offset, offset + into.length));
                }
            }
        } finally {
            sink.close();
        }
    });

    /** Every method answers `false` rather than throwing once the handle is gone, so a run that
     *  raced a close fails as `io` instead of trapping the worker. */
    it("refuses every operation on a closed sink", async () => {
        const { openMapSink } = await withOpfs(opfs());
        const sink = (await openMapSink())!;
        sink.close();
        expect(sink.open).toBe(false);
        expect(sink.create()).toBe(false);
        expect(sink.write(new Uint8Array(1))).toBe(false);
        expect(sink.readAt(0, new Uint8Array(1))).toBe(false);
        expect(sink.seal()).toBe(false);
    });

    it("records quota provenance for a map write without relabelling other I/O", async () => {
        const root = opfs();
        const { openMapSink } = await withOpfs(root);
        const sink = (await openMapSink())!;
        try {
            outIn(root).files.get(ENTRY)!.writeError = new DOMException("full", "QuotaExceededError");
            expect(sink.write(new Uint8Array(1))).toBe(false);
            expect(sink.quotaExceeded).toBe(true);
        } finally {
            sink.close();
        }

        const ordinaryRoot = opfs();
        const { openMapSink: openOrdinary } = await withOpfs(ordinaryRoot);
        const ordinary = (await openOrdinary())!;
        try {
            outIn(ordinaryRoot).files.get(ENTRY)!.writeError = new Error("closed");
            expect(ordinary.write(new Uint8Array(1))).toBe(false);
            expect(ordinary.quotaExceeded).toBe(false);
        } finally {
            ordinary.close();
        }
    });

    /**
     * A cancelled or crashed run leaves most of a map on disk. It is nothing to anyone — a partial
     * `.obcm` fails its own header checks — but it is not nothing to the quota, and opening the sink
     * is the one moment nothing is reading it. The directory belongs to one run at a time, so every
     * entry in it goes, used or not.
     */
    it("sweeps what a cancelled run left before opening the next one", async () => {
        const root = opfs();
        const { openMapSink } = await withOpfs(root);
        const cancelled = (await openMapSink())!;
        cancelled.create();
        cancelled.write(new Uint8Array([9, 9, 9, 9]));
        // No seal: the shape a `worker.terminate()` leaves behind.
        cancelled.close();
        expect(outIn(root).files.get(ENTRY)!.bytes).toHaveLength(4);
        await (await root.getDirectoryHandle("obc-out")).getFileHandle("s00.part", { create: true });

        const fresh = (await openMapSink())!;
        try {
            expect([...outIn(root).files.keys()]).toEqual([ENTRY]);
            expect(outIn(root).files.get(ENTRY)!.bytes).toHaveLength(0);
        } finally {
            fresh.close();
        }
    });

    /**
     * One handle left open makes the next run fail to open the sink *and* stops the page from ever
     * reading the map it is holding. Both endings are the same `close()`.
     */
    it("releases the handle, so the next run opens the same entry", async () => {
        const { openMapSink } = await withOpfs(opfs());
        for (let run = 0; run < 2; run++) {
            const sink = (await openMapSink())!;
            expect(sink.open).toBe(true);
            sink.close();
            expect(sink.open).toBe(false);
            expect(() => sink.close()).not.toThrow();
        }
        expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([]);
    });

    /**
     * The page's side: a `Blob` of exactly what the assembler wrote, opened once the worker has let
     * go. Nothing is read to produce it, which is what keeps a multi-gigabyte map out of the heap.
     */
    it("hands the page a Blob of exactly what was written", async () => {
        const root = opfs();
        const { openMapSink, readMapOutput } = await withOpfs(root);
        const sink = (await openMapSink())!;
        sink.create();
        sink.write(new Uint8Array([1, 2, 3, 4, 5]));
        sink.seal();
        sink.close();

        const blob = await readMapOutput();
        expect(blob.size).toBe(5);
        expect(new Uint8Array(await blob.arrayBuffer())).toEqual(new Uint8Array([1, 2, 3, 4, 5]));
    });

    /** Handing back a sink whose handle could not be opened would fail the run at the first write
     *  instead of falling back to memory before it starts. */
    it("refuses a sink it could not open, and strands no lock doing it", async () => {
        const root = opfs();
        const { openMapSink } = await withOpfs(root);
        const home = await root.getDirectoryHandle("obc-out", { create: true });
        const blocked = await home.getFileHandle(ENTRY, { create: true });
        const held = await blocked.createSyncAccessHandle();
        try {
            expect(await openMapSink()).toBeNull();
            // Nothing this attempt opened was left behind — only the lock the test itself holds.
            expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([held]);
        } finally {
            held.close();
        }
    });
});

describe("the scratch store", () => {
    /** What `obc-scratch/` holds. */
    function scratchIn(root: FakeDir): FakeDir {
        return root.dirs.get("obc-scratch")!;
    }

    /**
     * Differential against a map of live streams. A removed id must refuse and never resolve to a
     * later stream's bytes, which would corrupt a merge silently; a removed stream's bytes leave the
     * disk at once, not when its slot is reused; an exhausted pool answers -1.
     */
    it.each(SEEDS)("behaves as a map of append-only streams over a fixed pool (seed %i)", async (seed) => {
        const rnd = seededRandom(seed);
        const root = opfs();
        const { openScratchStore } = await withOpfs(root);
        const slots = 1 + Math.floor(rnd() * 4);
        const scratch = (await openScratchStore(slots))!;
        const live = new Map<number, Uint8Array[]>();
        const dead: number[] = [];
        const minted = new Set<number>();
        const anyId = () => {
            const ids = [...live.keys(), ...dead, 9999];
            return ids[Math.floor(rnd() * ids.length)];
        };
        try {
            for (let op = 0; op < 200; op++) {
                const pick = rnd();
                if (pick < 0.2) {
                    const id = scratch.create();
                    if (live.size === slots) {
                        expect(id).toBe(-1);
                    } else {
                        expect(id).toBeGreaterThanOrEqual(0);
                        expect(minted.has(id)).toBe(false);
                        minted.add(id);
                        live.set(id, []);
                    }
                } else if (pick < 0.5) {
                    const id = anyId();
                    const bytes = randomBytes(rnd, Math.floor(rnd() * 16));
                    expect(scratch.append(id, bytes)).toBe(live.has(id));
                    live.get(id)?.push(bytes);
                } else if (pick < 0.8) {
                    const id = anyId();
                    const want = live.has(id) ? concat(live.get(id)!) : null;
                    const offset = Math.floor(rnd() * ((want?.length ?? 4) + 3));
                    const into = new Uint8Array(1 + Math.floor(rnd() * 12));
                    const fits = want !== null && offset + into.length <= want.length;
                    expect(scratch.readAt(id, offset, into)).toBe(fits);
                    if (fits) expect(into).toEqual(want!.subarray(offset, offset + into.length));
                    expect(scratch.len(id)).toBe(want?.length ?? -1);
                } else {
                    const id = anyId();
                    expect(scratch.remove(id)).toBe(live.has(id));
                    if (live.delete(id)) dead.push(id);
                }
                const onDisk = [...scratchIn(root).files.values()].reduce((n, f) => n + f.bytes.length, 0);
                expect(onDisk).toBe([...live.values()].reduce((n, parts) => n + concat(parts).length, 0));
            }
        } finally {
            await scratch.discard();
        }
    });

    it("does not free a slot whose retained bytes could not be truncated", async () => {
        const root = opfs();
        const { openScratchStore } = await withOpfs(root);
        const scratch = (await openScratchStore(1))!;
        try {
            const id = scratch.create();
            scratch.append(id, new Uint8Array(5));
            scratchIn(root).files.get("x000.spill")!.truncateError = new Error("storage went away");
            expect(scratch.remove(id)).toBe(false);
            expect(scratch.len(id)).toBe(5);
            expect(scratch.create()).toBe(-1);
            expect(scratch.quotaExceeded).toBe(false);
        } finally {
            await scratch.discard();
        }
    });

    it("records only a quota exception as quota provenance", async () => {
        const root = opfs();
        const { openScratchStore } = await withOpfs(root);
        const scratch = (await openScratchStore(1))!;
        try {
            const id = scratch.create();
            scratchIn(root).files.get("x000.spill")!.writeError = new DOMException("full", "QuotaExceededError");
            expect(scratch.append(id, new Uint8Array(1))).toBe(false);
            expect(scratch.quotaExceeded).toBe(true);
        } finally {
            await scratch.discard();
        }

        const ordinaryRoot = opfs();
        const { openScratchStore: openOrdinary } = await withOpfs(ordinaryRoot);
        const ordinary = (await openOrdinary(1))!;
        try {
            const id = ordinary.create();
            scratchIn(ordinaryRoot).files.get("x000.spill")!.writeError = new Error("closed");
            expect(ordinary.append(id, new Uint8Array(1))).toBe(false);
            expect(ordinary.quotaExceeded).toBe(false);
        } finally {
            await ordinary.discard();
        }
    });

    it("discard releases every handle and deletes the spill — quota is not held between runs", async () => {
        const root = opfs();
        const { openScratchStore } = await withOpfs(root);
        const scratch = (await openScratchStore(2))!;
        const id = scratch.create();
        scratch.append(id, new Uint8Array(1024));
        await scratch.discard();
        expect(scratch.open).toBe(0);
        expect(FakeDir.handles.filter((h) => !h.closed)).toEqual([]);
        expect(scratchIn(root).files.size).toBe(0);
        // Idempotent, as the seam promises.
        await scratch.discard();
    });

    it("sweeps a crashed run's spill at open", async () => {
        const root = opfs();
        const { openScratchStore } = await withOpfs(root);
        const home = await root.getDirectoryHandle("obc-scratch", { create: true });
        // The pool of this run opens x000 again, so only the sweep removes x001.
        for (const name of ["x000.spill", "x001.spill"]) (await (await home.getFileHandle(name, { create: true })).createSyncAccessHandle()).close();
        const scratch = (await openScratchStore(1))!;
        try {
            expect([...scratchIn(root).files.keys()]).toEqual(["x000.spill"]);
            const id = scratch.create();
            expect(scratch.len(id)).toBe(0);
        } finally {
            await scratch.discard();
        }
    });

});
