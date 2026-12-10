// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import areasExample from "../../../test-support/data/areas.json";
import regionExample from "../../../test-support/data/sources-region.json";
import planned from "../../../test-support/data/run-planned.json";
import running from "../../../test-support/data/run-running.json";
import status from "../../../test-support/data/status.json";
import { flagsOf } from "../../lib/data/flags";
import { day } from "../../lib/data/releases";
import { bakeOf, offeredDay } from "../../lib/data/screens";
import type { Layer, Status } from "../../lib/data/shapes";
import Bake from "./Bake.svelte";

afterEach(() => {
    vi.unstubAllGlobals();
    document.body.replaceChildren();
    location.hash = "";
});

const areas = {
    ...areasExample,
    regions: [...areasExample.regions, { id: "central-switzerland", name: "Central Switzerland", countries: ["CH"], kind: "box", box: { west: 7.6, south: 46.46, east: 8.95, north: 47.25 } }],
};
// The colour covers the area, so TrailView can bake; no forest is prepared, and climate covers another box.
const colour = { ...regionExample.sources[2], source: "colour" };
const region = { ...regionExample, sources: [...regionExample.sources, colour] };

/** The server answers the reads, starts a plan run and a bake; the posts that act are kept. */
function screen(hash: string, shown: Status = status as Status, plan: unknown = planned) {
    const fetch = vi.fn(async (_url: string, init: { body: string }) => {
        const args: string[] = JSON.parse(init.body).args;
        const runs: Record<string, unknown> = { [planned.id]: plan, [running.id]: running };
        const output =
            args[0] === "areas"
                ? areas
                : args[0] === "sources"
                  ? region
                  : args[0] === "runs"
                    ? runs[args[1]]
                    : args.includes("--plan")
                      ? { run: planned.id, review: null }
                      : { run: running.id, review: planned.review.id };
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    const page = mount(Bake, { target: document.body, props: { hash, status: shown } });
    const calls = () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]);
    const posted = () => calls().filter((args) => !["areas", "sources", "runs"].includes(args[0]));
    const read = () => calls().filter((args) => args[0] === "sources");
    return { shown: page, posted, read };
}
const text = () => document.body.textContent ?? "";
const button = (label: string, within: ParentNode = document) => [...within.querySelectorAll("button")].find((button) => button.textContent?.trim().startsWith(label))!;
const card = (title: string) => [...document.querySelectorAll(".card-item")].find((card) => card.querySelector("b")?.textContent === title)!;
const ALL = "device,map,routing,search,trailview,trailview-canopy,snow,climate";

/** This computer serves Central Switzerland with the road data of 5 October and the layers `layers`. */
function swiss(layers: Layer[]): Status {
    const shown = structuredClone(status) as Status;
    const local = shown.targets[0];
    local.serving!.region = "central-switzerland";
    local.serving!.area = "Central Switzerland";
    local.serving!.parts = ["device", "map", "trailview-features", "trailview-rules", "trailview-ground", "trailview-colour"];
    local.serving!.reads = [{ source: "geofabrik-extracts", version: "2026-10-05", layers: ["device/map", "planner/basemap", "planner/trailview-features"] }];
    local.layers = layers;
    return shown;
}
const layer = (name: string, cause: Layer["cause"], text: string | null = null) => ({ layer: name, state: cause ? "stale" : "ok", cause, text }) as Layer;
const roads = { kind: "source", source: "geofabrik-extracts", from: "2026-10-05", to: "2026-12-01" } as const;

it("walks area, contents, review and bake, each step from its URL", async () => {
    const area = screen("#/");
    await vi.waitFor(() => expect(document.querySelector<HTMLInputElement>('input[type="search"]')!.disabled).toBe(false));
    const search = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    search.value = "central";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    expect(location.hash, "Enter picks the first match, and the pick waits for its button").toBe("");
    expect(text()).toContain("Central Switzerland · 103 × 88 km");
    button("Use this area").click();
    expect(location.hash, "a new area starts with every content").toBe(`#/bake?region=central-switzerland&on=${ALL}`);
    await unmount(area.shown);

    const contents = screen("#/bake?region=central-switzerland&on=trailview");
    await vi.waitFor(() => expect(text()).toContain("Colour · 2026-10-28 in the archive · covers this area."));
    expect(contents.read()).toEqual([["sources", "--region", "central-switzerland"]]);
    expect(text()).toContain("Climate · 2026-10-28 in the archive · covers box. Add this area");
    expect(card("TrailView forest").querySelector("input")!.disabled).toBe(true);
    button("Review").click();
    await vi.waitFor(() => expect(location.hash).toBe(`#/bake?region=central-switzerland&on=trailview&plan=${planned.id}`));
    const plan = contents.posted()[0];
    expect(plan.slice(0, 4)).toEqual(["update", "local", "--region", "central-switzerland"]);
    expect(plan).toContain("trailview-ground");
    expect(plan.at(-1)).toBe("--plan");
    await unmount(contents.shown);

    const review = screen(`#/bake?region=central-switzerland&plan=${planned.id}`);
    await vi.waitFor(() => expect(text()).toContain("Peak memory"));
    expect(text()).toContain("Bakes Central Switzerland · 1 content · at least 5 min · done about");
    expect(text()).toContain("2.0 GB of 32 GB · Bike computer maps");
    expect(text()).toContain("osm · 11 Oct 2026 · 393 MB");
    expect(text()).toContain("serves Freiburg now, and Central Switzerland after the bake");
    expect(text(), "a bake only notes a format change").toContain("device/map (19 → 20) change format: the publish to production asks about it");
    button("Start the bake").click();
    await vi.waitFor(() => expect(location.hash).toContain(`run=${running.id}`));
    expect(review.posted()).toEqual([planned.review.args]);
    await unmount(review.shown);

    const bake = screen(`#/bake?run=${running.id}`);
    await vi.waitFor(() => expect(text()).toContain("Baking Freiburg"));
    expect(document.querySelector(".steps"), "the bake shows in place of the steps").toBeNull();
    expect(text()).toContain("4 of 8 steps");
    expect(text()).toContain("Now: memory 20 GB of 32 GB · disk 412 GB free");
    const first = document.querySelector("tbody tr code")!.textContent;
    const slowest = running.steps.filter((step) => step.wall_ms !== null).sort((a, b) => b.wall_ms! - a.wall_ms!)[0];
    expect(first).toBe(slowest.step);
    await unmount(bake.shown);

    const done = screen(`#/bake?run=${planned.id}`);
    await vi.waitFor(() => expect(text()).toContain("Freiburg is baked"));
    expect(document.querySelector('a[href="#/releases"]')).not.toBeNull();
    expect(document.querySelector(".steps"), "the next bake starts from the area").not.toBeNull();
    await unmount(done.shown);
});

it("plans the offered road data day, a chosen one from the URL or its run, and none for an update of only some layers", async () => {
    const offered = screen("#/bake?region=central-switzerland&on=trailview");
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(text()).toContain(`${day(offeredDay(new Date()), true, "long")}, the newest`);
    button("Change", document.querySelector(".field")!).click();
    flushSync();
    const field = document.querySelector<HTMLInputElement>('input[type="date"]')!;
    expect(field.value).toBe(offeredDay(new Date()));
    button("Review").click();
    await vi.waitFor(() => expect(offered.posted()).toHaveLength(1));
    expect(offered.posted()[0]).toContain(`geofabrik-extracts@${offeredDay(new Date())}`);
    field.value = "2026-11-01";
    field.dispatchEvent(new Event("change", { bubbles: true }));
    expect(location.hash).toContain("day=2026-11-01");
    await unmount(offered.shown);

    // The offered day never goes back from the served one, and a cleared field sends none.
    const later = structuredClone(status) as Status;
    later.targets[0].serving!.reads = [{ source: "geofabrik-extracts", version: "2099-01-07", layers: ["device/map"] }];
    const cleared = screen("#/bake?region=central-switzerland&on=trailview", later);
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(text()).toContain("7 January 2099, as this computer serves it");
    button("Change", document.querySelector(".field")!).click();
    flushSync();
    const served = document.querySelector<HTMLInputElement>('input[type="date"]')!;
    served.value = "";
    served.dispatchEvent(new Event("change", { bubbles: true }));
    expect(location.hash).toMatch(/[?&]day=($|&)/);
    await unmount(cleared.shown);
    const none = screen(location.hash, later);
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(text()).toContain("none: the update picks it");
    button("Review").click();
    await vi.waitFor(() => expect(none.posted()).toHaveLength(1));
    expect(none.posted()[0]).not.toContain("--source");
    await unmount(none.shown);

    const chosen = screen("#/bake?region=central-switzerland&on=trailview&day=2026-11-01");
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    button("Review").click();
    await vi.waitFor(() => expect(chosen.posted()).toHaveLength(1));
    expect(chosen.posted()[0]).toContain("geofabrik-extracts@2026-11-01");
    await unmount(chosen.shown);

    const only = screen("#/bake?region=central-switzerland&on=trailview&only=planner/basemap");
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(text()).not.toContain("Road data");
    button("Review").click();
    await vi.waitFor(() => expect(only.posted()).toHaveLength(1));
    expect(only.posted()[0]).not.toContain("--source");
    await unmount(only.shown);

    const args = ["update", "prod", "--region", "dach", "--source", "geofabrik-extracts@2026-11-01", "--keep", "planner/terrain", "--expect", "id"];
    expect(bakeOf(flagsOf(args)), "a bake opened from its run").toMatchObject({ day: "2026-11-01", keep: ["terrain"] });
    expect(offeredDay(new Date("2026-12-01T12:00:00Z")), "on the 1st the day has no extract yet").toBe("2026-11-01");
    expect(offeredDay(new Date("2026-12-02T00:30:00Z"))).toBe("2026-12-01");
});

it("keeps a card as baked only when keep holds its cause, and bakes this computer whatever the URL names", async () => {
    const shown = swiss([
        layer("device/map", { kind: "version", field: "format", from: 19, to: 20 }, "format 19 → 20: readers need new data"),
        layer("planner/basemap", null),
        layer("planner/terrain", null),
        layer("planner/trailview-features", roads, "geofabrik-extracts 2026-10-05 → 2026-12-01"),
        layer("planner/trailview-ground", { kind: "input", name: "planner/trailview-features" }, "follows planner/trailview-features"),
    ]);
    const local = screen("#/bake?to=prod&region=central-switzerland&on=device,map,trailview", shown);
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(text()).toContain("This computer serves Central Switzerland.");
    expect(card("Bike computer maps").textContent).toContain("Out of date: format 19 → 20: readers need new data · bakes again");
    expect(button("Keep as baked", card("Bike computer maps")), "a new format bakes again").toBeUndefined();
    expect(card("Planner map").textContent).toContain("Up to date · stays as baked");
    expect(card("TrailView").textContent).toContain("Out of date: geofabrik-extracts 2026-10-05 → 2026-12-01 · bakes again");
    button("Keep as baked", card("TrailView")).click();
    flushSync();
    await vi.waitFor(() => expect(location.hash).toContain("keep=trailview"));
    expect(location.hash, "the button keeps the tick").toContain("on=device,map,trailview");
    await unmount(local.shown);

    const kept = screen(location.hash, shown);
    await vi.waitFor(() => expect(button("Review").disabled).toBe(false));
    expect(card("TrailView").textContent).toContain("kept as baked");
    expect(button("Bake again", card("TrailView"))).toBeDefined();
    button("Review").click();
    await vi.waitFor(() => expect(kept.posted()).toHaveLength(1));
    const args = kept.posted()[0];
    expect(args[1]).toBe("local");
    expect(args[args.indexOf("--keep") + 1]).toBe("planner/trailview-features,planner/trailview-ground");
    await unmount(kept.shown);

    const keep = [{ layer: "planner/trailview-features", text: "stays as baked; does not take geofabrik-extracts 2026-12-01" }];
    const settings = { ...planned.review.settings, layers: ["device", "map", "trailview-features"] };
    screen(`#/bake?region=central-switzerland&plan=${planned.id}`, shown, { ...planned, review: { ...planned.review, settings, keep } });
    await vi.waitFor(() => expect(text()).toContain("Bakes Bike computer maps of Central Switzerland again with the data that this computer serves"));
    expect(text()).toContain("TrailView: stays as baked; does not take geofabrik-extracts 2026-12-01 · Planner map and Terrain: as in release 6a77");
});

it("offers new road data in one line that plans the refresh of what this computer serves", async () => {
    const newest = offeredDay(new Date());
    const shown = swiss([layer("device/map", roads), layer("planner/terrain", roads), layer("planner/trailview-features", roads), layer("planner/trailview-rules", null)]);
    const line = screen("#/", shown);
    await vi.waitFor(() => expect(text()).toContain(`New road data: ${day(newest, true, "long")}`));
    expect(text()).toContain(
        "This computer serves Central Switzerland with the road data of 5 October. A refresh bakes Bike computer maps and Planner map again. TrailView and Terrain stay as baked.",
    );
    button("Refresh road data").click();
    await vi.waitFor(() => expect(location.hash).toContain(`plan=${planned.id}`));
    const args = line.posted()[0];
    expect(args.slice(0, 4)).toEqual(["update", "local", "--region", "central-switzerland"]);
    expect(args).toContain(`geofabrik-extracts@${newest}`);
    expect(args[args.indexOf("--keep") + 1]).toBe("planner/terrain,planner/trailview-features,planner/trailview-rules");
    expect(location.hash).toBe(`#/bake?region=central-switzerland&on=device,map,trailview&day=${newest}&keep=terrain,trailview&plan=${planned.id}`);
});
