// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import areas from "../../../test-support/data/areas.json";
import review from "../../../test-support/data/get-review.json";
import setup from "../../../test-support/data/setup.json";
import region from "../../../test-support/data/sources-region.json";
import status from "../../../test-support/data/status.json";
import type { Areas } from "../../lib/data/areas";
import { CliQuery } from "../../lib/data/query.svelte";
import { roadDay } from "../../lib/data/screens";
import type { RunList, RunSummary, Status } from "../../lib/data/shapes";
import Data from "./Data.svelte";

afterEach(() => {
    vi.unstubAllGlobals();
    document.body.replaceChildren();
});

// This computer serves the road data of 5 October, so the page judges the offered day.
const source = ["--source", `geofabrik-extracts@${roadDay("2026-10-05")}`];

// Java is too old: the notice copies only its install command.
const old = { tools: setup.tools.map((tool) => (tool.name.startsWith("Java") ? { ...tool, detail: "17.0.2; needs 21 or newer: brew install openjdk@21" } : tool)) };

/** The server answers the reads and starts a get; every command is kept. */
function screen(runs: RunSummary[] = []) {
    const fetch = vi.fn(async (_url: string, init: { body: string }) => {
        const args: string[] = JSON.parse(init.body).args;
        const answers: Record<string, unknown> = { areas, setup: old, runs: { runs }, sources: region };
        const output = answers[args[0]] ?? (args.at(-1) === "--dry-run" ? review : { run: "2026-12-10-101500", review: review.id });
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    const [areaQuery, runQuery] = [new CliQuery<Areas>(["areas"]), new CliQuery<RunList>(["runs"])];
    void areaQuery.refresh();
    void runQuery.refresh();
    const page = mount(Data, { target: document.body, props: { hash: "#/data?region=germany", status: status as Status, areas: areaQuery, runs: runQuery } });
    const asked = () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]).filter((args) => args[0] === "get");
    return { page, asked };
}
const text = () => document.body.textContent?.replace(/\s+/g, " ") ?? "";
const button = (label: string, within: ParentNode = document) => [...within.querySelectorAll("button")].find((at) => at.textContent?.trim() === label)!;
const row = (id: string) => [...document.querySelectorAll("tbody tr")].find((at) => at.querySelector(".id")?.textContent === id)!;

it("gets the missing sources that can start in one run, which starts only for the review that it lists", async () => {
    const { page, asked } = screen();
    await vi.waitFor(() => expect(text()).toContain("3 can start now: 6.7 GB to fetch and 1 to prepare, about 6 h."));
    expect(text()).toContain("Germany needs 16 sources. 12 are on disk (37 GB). 4 are missing.");
    expect(text()).toContain("Snow needs its access key.");
    const review = ["get", "geofabrik-extracts", "copernicus-glo-30", "terrain", "--region", "germany", ...source, "--dry-run"];
    expect(asked(), "the snow waits for its key").toEqual([review]);
    expect(row("snow").textContent).toContain("Needs its access key: see above");
    expect(text()).toContain("The access key of hr-wsi: Snow cannot be prepared without it.");
    expect(text()).toContain("obc data source credential hr-wsi");
    expect(text()).toContain("Java 21+: needed for planner/basemap; this computer has 17.0.2, it needs 21 or newer.");
    expect([...document.querySelectorAll(".notice code")].map((at) => at.textContent)).toContain("brew install openjdk@21");

    button("Get the 3 missing").click();
    flushSync();
    const card = document.querySelector<HTMLElement>(".get")!;
    expect(card.querySelector("h2")!.textContent).toBe("Get the 3 missing sources of Germany");
    await vi.waitFor(() => expect([...card.querySelectorAll("th")].map((at) => at.textContent)).toEqual(["Fetch", "Fetch", "Prepare"]));
    expect(card.textContent).toContain("downloads 196 GB, keeps 35 GB");
    expect(asked(), "the card reviews again, and nothing starts before Start").toEqual([review, review]);
    button("Start", card).click();
    await vi.waitFor(() => expect(asked()).toHaveLength(3));
    expect(asked()[2]).toEqual([...review.slice(0, -1), "--expect", "5b20c94e1a77"]);
    await vi.waitFor(() => expect(document.querySelector(".get")).toBeNull());
    await unmount(page);
});

it("a row reviews the get of its source, and a source whose last run stopped resumes it", async () => {
    const stopped = { id: "2026-12-09-080000", args: ["get", "copernicus-glo-30", "--region", "germany"], started: "2026-12-09T08:00:00Z", wall_ms: 3_600_000, state: "stopped", error: { message: "the run stopped" } };
    const { page, asked } = screen([stopped as RunSummary]);
    await vi.waitFor(() => expect(row("copernicus-glo-30").textContent).toContain("Resume"));
    expect(row("copernicus-glo-30").textContent).toMatch(/Stopped on 9 Dec, \d\d:00: the run stopped\. Log/);
    expect(row("copernicus-glo-30").querySelector('a[href="#/runs/2026-12-09-080000"]')!.textContent).toBe("Log");
    button("Resume", row("copernicus-glo-30")).click();
    await vi.waitFor(() => expect(asked()).toContainEqual(["get", "copernicus-glo-30", "--region", "germany", ...source, "--dry-run"]));
    expect(document.querySelector(".get h2")!.textContent).toBe("Get Terrain of the world at 30 m for Germany");
    button("Cancel").click();
    flushSync();
    expect(document.querySelector(".get")).toBeNull();

    button("Missing4").click();
    flushSync();
    expect(document.querySelectorAll("tbody tr")).toHaveLength(4);
    expect(text()).toContain("12 more under All.");
    await unmount(page);
});
