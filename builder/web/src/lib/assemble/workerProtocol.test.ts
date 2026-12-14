import { describe, expect, it } from "vitest";
import {
    isWorkerResponse,
    requestTransferList,
    responseTransferList,
    type AssembleWorkerRequest,
    type AssembleWorkerResponse,
    type WorkerCell,
} from "./workerProtocol";

function assembleReq(cells: WorkerCell[]): Extract<AssembleWorkerRequest, { type: "assemble" }> {
    return {
        type: "assemble", requireDisk: false, cells, knownEmpty: [], schemaJson: "{}",
        lightSkinJson: "{}", darkSkinJson: "{}", options: {},
    };
}

/** A structurally complete estimate, since the validator only checks the object's presence. */
function est(fits: boolean) {
    return {
        engineBytes: 1,
        inputBytes: 1,
        outputBytes: 1,
        peakBytes: 3,
        budgetBytes: 4,
        ceilingBytes: 5,
        headroomBytes: fits ? 1 : -1,
        fits,
    };
}

/** A structurally complete summary, since the validator only checks the object's presence. */
function summary() {
    return { cells: 1, bytes: 2, sha256: "e".repeat(64), verified: null };
}

describe("requestTransferList", () => {
    it("moves the buffer of every cell, terrain cell and article", () => {
        const [a, b, t, l, p] = [[1, 2, 3], [4], [5], [6], [7]].map((bytes) => new Uint8Array(bytes));
        const list = requestTransferList({
            ...assembleReq([
                { id: "18/0001/0001", band: "fine", partial: false, bytes: a },
                { id: "18/0001/0002", band: "fine", partial: false, bytes: b },
            ]),
            terrainCells: [{ id: "19/0001/0001", sha256: "t", bytes: t }],
            articles: { landmarks: [l], peaks: [p] },
        });
        expect(new Set(list)).toEqual(new Set([a, b, t, l, p].map((v) => v.buffer)));
    });

    it("lists a shared buffer once — transferring it twice would throw", () => {
        const pool = new ArrayBuffer(8);
        const list = requestTransferList(
            { ...assembleReq([
                { id: "18/0001/0001", band: "fine", partial: false, bytes: new Uint8Array(pool, 0, 4) },
                { id: "18/0001/0002", band: "fine", partial: false, bytes: new Uint8Array(pool, 4, 4) },
            ]), articles: { landmarks: [new Uint8Array(pool)], peaks: [new Uint8Array(pool)] } },
        );
        expect(list).toEqual([pool]);
    });

});

describe("responseTransferList", () => {
    it("moves the map's buffer and nothing else", () => {
        const bytes = new Uint8Array([9]);
        const file: AssembleWorkerResponse = {
            type: "file",
            sha256: "0".repeat(64),
            byteLength: 1,
            bytes,
        };
        expect(responseTransferList(file)).toEqual([bytes.buffer]);
        expect(responseTransferList({ type: "progress", phase: "nav", fraction: 0.5 })).toEqual([]);
    });

});

describe("isWorkerResponse", () => {
    it("accepts every message the worker actually sends", () => {
        const messages: AssembleWorkerResponse[] = [
            { type: "progress", phase: "verify", fraction: 0.9 },
            { type: "file", sha256: "a".repeat(64), byteLength: 128, bytes: new Uint8Array(1) },
            { type: "reading", mode: "streamed", cells: 412 },
            { type: "writing", mode: "disk" },
            // Past 2 GiB on purpose: a sunk map is the case this message exists for, and it is
            // routinely larger than anything that could have crossed the port.
            { type: "stored-map", sha256: "b".repeat(64), byteLength: 8_800_000_000 },
            { type: "done", warnings: [], summary: summary(), wasmMemoryBytes: 404_946_944 },
            { type: "estimate-result", estimateId: 1, onDisk: true, estimate: est(true) },
            { type: "error", code: "capacity", message: "too big" },
        ];
        for (const msg of messages) expect(isWorkerResponse(msg)).toBe(true);
    });

    it("rejects strays instead of letting them drive the download screen", () => {
        expect(isWorkerResponse(null)).toBe(false);
        expect(isWorkerResponse({})).toBe(false);
        expect(isWorkerResponse({ type: "progress", phase: "warp", fraction: 0.1 })).toBe(false);
        expect(isWorkerResponse({ type: "reading", mode: "telepathy", cells: 1 })).toBe(false);
        expect(isWorkerResponse({ type: "writing", mode: "telepathy" })).toBe(false);
        expect(isWorkerResponse({ type: "estimate-result", estimate: null })).toBe(false);
        expect(isWorkerResponse({ type: "estimate-result", onDisk: true, estimate: est(true) })).toBe(false);
        expect(isWorkerResponse({ type: "error", code: "not-a-code", message: "x" })).toBe(false);
        // A `done` with no memory figure is a worker older than the gate that reads it.
        expect(isWorkerResponse({ type: "done", warnings: [], summary: summary() })).toBe(false);
        // A `file` whose bytes are not bytes: the one field the download screen dereferences.
        expect(isWorkerResponse({ type: "file", sha256: "a".repeat(64), byteLength: 1, bytes: [1] })).toBe(false);
        expect(isWorkerResponse({ type: "planned", warnings: [], summary: summary() })).toBe(false);
    });

    /**
     * The map's identity is what both output messages are *for*, so a half-built one must be
     * dropped rather than shown. An empty digest or a fractional/negative length is a stale or
     * broken producer, and the screen would otherwise report a map that nothing can identify.
     */
    it("rejects an output message whose identity is not one", () => {
        const stored = { type: "stored-map", sha256: "c".repeat(64), byteLength: 4 };
        expect(isWorkerResponse(stored)).toBe(true);
        expect(isWorkerResponse({ ...stored, sha256: "" })).toBe(false);
        expect(isWorkerResponse({ ...stored, sha256: undefined })).toBe(false);
        expect(isWorkerResponse({ ...stored, byteLength: -1 })).toBe(false);
        expect(isWorkerResponse({ ...stored, byteLength: 1.5 })).toBe(false);
        expect(isWorkerResponse({ ...stored, byteLength: undefined })).toBe(false);
        // …and the same shape rules bind the buffered arm, which carries it too.
        const file = { type: "file", sha256: "c".repeat(64), byteLength: 4, bytes: new Uint8Array(4) };
        expect(isWorkerResponse(file)).toBe(true);
        expect(isWorkerResponse({ ...file, sha256: "" })).toBe(false);
        expect(isWorkerResponse({ ...file, byteLength: -1 })).toBe(false);
    });
});
