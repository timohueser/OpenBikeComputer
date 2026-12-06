import { describe, expect, it } from "vitest";
import { refusalError } from "./errors";
import { Detail, ErrorCode, Opcode } from "./protocol";

describe("a busy install request", () => {
    it("says when the last update is still on trial, and keeps the general text otherwise", () => {
        const busy = (detail: number) =>
            refusalError({ code: ErrorCode.Busy, detail, context: 0n }, Opcode.RequestInstall).message;
        expect(busy(Detail.busy.unkept)).toBe(
            "The device is still trying out its last update. Leave it on for 10 minutes, then try again.",
        );
        expect(busy(0)).toBe("The device is using that right now. Try again in a moment.");
    });
});
