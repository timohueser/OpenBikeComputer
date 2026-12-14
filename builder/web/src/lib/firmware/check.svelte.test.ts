/**
 * The shared check: one request, made only when asked. **Nothing until `ensure`** is the privacy
 * rule: constructing the store and reading it must never reach the network, because the only thing
 * that licenses the request is a connected device.
 */

import { describe, expect, it } from "vitest";

import { FirmwareCheck } from "./check.svelte";

const MANIFEST = JSON.stringify({
    version: "1.4.0",
    size: 812_345,
    sha256: "a".repeat(64),
    url: "https://updates.openbikecomputer.com/fw/UPDATE.BIN",
});

/** A `fetch` that answers one canned response and counts how often it was called. */
function stubFetch(status: number, body = "") {
    const calls: string[] = [];
    const fetch = (async (input: RequestInfo | URL) => {
        calls.push(String(input));
        return { status, ok: status >= 200 && status < 300, text: async () => body } as Response;
    }) as typeof globalThis.fetch;
    return { fetch, calls };
}

describe("the check", () => {
    it("makes no request until it is asked to", async () => {
        const { calls } = stubFetch(200, MANIFEST);
        const check = new FirmwareCheck();
        expect(check.release).toBeNull();
        expect(calls).toEqual([]);
    });

    it("fetches once however many surfaces ask", async () => {
        const { fetch, calls } = stubFetch(200, MANIFEST);
        const check = new FirmwareCheck();
        await Promise.all([check.ensure({ fetch }), check.ensure({ fetch })]);
        await check.ensure({ fetch });
        expect(calls).toHaveLength(1);
        expect(check.release?.version).toBe("1.4.0");
        expect(check.failed).toBe(false);
    });

    it("treats nothing-published as an answer, not a failure", async () => {
        const { fetch } = stubFetch(404);
        const check = new FirmwareCheck();
        await check.ensure({ fetch });
        expect(check.release).toBeNull();
        expect(check.failed).toBe(false);
    });

    it("records a failed check without throwing at its callers", async () => {
        const { fetch } = stubFetch(500);
        const check = new FirmwareCheck();
        await expect(check.ensure({ fetch })).resolves.toBeUndefined();
        expect(check.failed).toBe(true);
    });
});
