import { expect, it } from "vitest";
import { prepareOf } from "./shapes";

it("a note that names a prepare gives its source, and its region unless the note has a placeholder", () => {
    const note = "terrain has no tile of dtm-de here. Fix: add this region to terrain: obc data source prepare terrain --region REGION";
    expect(prepareOf(note)).toEqual({ id: "terrain", region: null });
    expect(prepareOf("obc data source prepare forest --region europe/dach")).toEqual({ id: "forest", region: "europe/dach" });
    expect(prepareOf("terrain has no version yet")).toBeNull();
});
