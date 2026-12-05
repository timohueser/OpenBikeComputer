import { describe, expect, it } from "vitest";
import { refusalError } from "./errors";
import { Detail, ErrorCode, Opcode } from "./protocol";

describe("a busy install request", () => {
    it("says when the last update is still on trial, and keeps the general text otherwise", () => {
        const busy = (detail: number) =>
            refusalError({ code: ErrorCode.Busy, detail, context: 0n }, Opcode.RequestInstall).message;
        expect(busy(Detail.busy.unkept)).toBe(
            "The device is still checking its last update. Try again in a few minutes.",
        );
        expect(busy(0)).toBe("The device is using that right now. Try again in a moment.");
    });
});
