// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import areasExample from "../../../test-support/data/areas.json";
import planned from "../../../test-support/data/run-planned.json";
import running from "../../../test-support/data/run-running.json";
import sourcesExample from "../../../test-support/data/sources.json";
import status from "../../../test-support/data/status.json";
import { flagsOf } from "../../lib/data/flags";
import { bakeOf, offeredDay } from "../../lib/data/screens";
import type { Status } from "../../lib/data/shapes";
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
// The Swiss terrain reference covers the area; no target has a version of climate.
const sources = sourcesExample;

/** The server answers the reads, starts a plan run and a bake; the posts that act are kept. */
function screen(hash: string, shown: Status = status as Status, plan: unknown = planned) {
    const fetch = vi.fn(async (_url: string, init: { body: string }) => {
        const args: string[] = JSON.parse(init.body).args;
        const runs: Record<string, unknown> = { [planned.id]: plan, [running.id]: running };
        const output =
            args[0] === "areas"
                ? areas
                : args[0] === "sources"
                  ? sources
                  : args[0] === "runs"
                    ? runs[args[1]]
                    : args.includes("--plan")
                      ? { run: planned.id, review: null }
                      : { run: running.id, review: planned.review.id };
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    const page = mount(Bake, { target: document.body, props: { hash, status: shown } });
    const posted = () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]).filter((args) => !["areas", "sources", "runs"].includes(args[0]));
    return { shown: page, posted };
}
const text = () => document.body.textContent ?? "";
const button = (label: string) => [...document.querySelectorAll("button")].find((button) => button.textContent?.trim().startsWith(label))!;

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
    expect(location.hash).toBe("#/bake?region=central-switzerland");
    await unmount(area.shown);

    const contents = screen("#/bake?region=central-switzerland&on=trailview");
    await vi.waitFor(() => expect(text()).toContain("2026-08-20 in the archive · covers central-switzerland"));
    expect(text()).toContain("Climate · not prepared. Prepare this area");
    expect(document.querySelector<HTMLInputElement>('input[type="checkbox"]:disabled')).not.toBeNull();
    button("Make the plan").click();
    await vi.waitFor(() => expect(location.hash).toBe(`#/bake?region=central-switzerland&on=trailview&plan=${planned.id}`));
    const plan = contents.posted()[0];
    expect(plan.slice(0, 4)).toEqual(["update", "local", "--region", "central-switzerland"]);
    expect(plan).toContain("trailview-ground");
    expect(plan.at(-1)).toBe("--plan");
    await unmount(contents.shown);

    const review = screen(`#/bake?region=central-switzerland&plan=${planned.id}`);
    await vi.waitFor(() => expect(text()).toContain("Peak memory"));
    expect(text()).toContain("Builds 2 steps (at least 5 min) · reuses 1 from earlier bakes · downloads 1.1 GB");
    expect(text()).toContain("map · build 1 · reuse 1 (built 2026-10-09) · format 19 → 20");
    expect(button("Bake on laptop").disabled, "a format change waits for its checkbox").toBe(true);
    document.querySelector<HTMLInputElement>(".gate input")!.click();
    flushSync();
    button("Bake on laptop").click();
    await vi.waitFor(() => expect(location.hash).toContain(`run=${running.id}`));
    expect(review.posted()).toEqual([planned.review.args]);
    await unmount(review.shown);

    const bake = screen(`#/bake?run=${running.id}`);
    await vi.waitFor(() => expect(text()).toContain("Steps, slowest first"));
    const first = document.querySelector("tbody tr code")!.textContent;
    const slowest = running.steps.filter((step) => step.wall_ms !== null).sort((a, b) => b.wall_ms! - a.wall_ms!)[0];
    expect(first).toBe(slowest.step);
    expect(text()).not.toContain("router ready");
    await unmount(bake.shown);
});

it("plans the offered road data day, a chosen one from the URL or its run, and none for an update of only some layers", async () => {
    const offered = screen("#/bake?region=central-switzerland&on=trailview");
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    const field = document.querySelector<HTMLInputElement>('input[type="date"]')!;
    expect(field.value).toBe(offeredDay(new Date()));
    expect(text()).toContain("This computer serves the road data of 2026-10-05.");
    button("Make the plan").click();
    await vi.waitFor(() => expect(offered.posted()).toHaveLength(1));
    expect(offered.posted()[0]).toContain(`geofabrik-extracts@${offeredDay(new Date())}`);
    field.value = "2026-11-01";
    field.dispatchEvent(new Event("change", { bubbles: true }));
    expect(location.hash).toContain("day=2026-11-01");
    await unmount(offered.shown);

    // The offered day never goes back from the served one, and a cleared field sends none.
    const later = structuredClone(status) as Status;
    later.targets[0].sources = [{ source: "geofabrik-extracts", version: "2099-01-07", retrieved: null }];
    const cleared = screen("#/bake?region=central-switzerland&on=trailview", later);
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    const served = document.querySelector<HTMLInputElement>('input[type="date"]')!;
    expect(served.value).toBe("2099-01-07");
    served.value = "";
    served.dispatchEvent(new Event("change", { bubbles: true }));
    expect(location.hash).toMatch(/[?&]day=($|&)/);
    await unmount(cleared.shown);
    const none = screen(location.hash, later);
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    expect(document.querySelector<HTMLInputElement>('input[type="date"]')!.value).toBe("");
    button("Make the plan").click();
    await vi.waitFor(() => expect(none.posted()).toHaveLength(1));
    expect(none.posted()[0]).not.toContain("--source");
    await unmount(none.shown);

    const chosen = screen("#/bake?region=central-switzerland&on=trailview&day=2026-11-01");
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    button("Make the plan").click();
    await vi.waitFor(() => expect(chosen.posted()).toHaveLength(1));
    expect(chosen.posted()[0]).toContain("geofabrik-extracts@2026-11-01");
    await unmount(chosen.shown);

    const only = screen("#/bake?region=central-switzerland&on=trailview&only=planner/basemap");
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    expect(document.querySelector('input[type="date"]')).toBeNull();
    button("Make the plan").click();
    await vi.waitFor(() => expect(only.posted()).toHaveLength(1));
    expect(only.posted()[0]).not.toContain("--source");
    await unmount(only.shown);

    const args = ["update", "prod", "--region", "dach", "--source", "geofabrik-extracts@2026-11-01", "--expect", "id"];
    expect(bakeOf("prod", flagsOf(args)).day, "a bake opened from its run").toBe("2026-11-01");
    expect(offeredDay(new Date("2026-12-01T12:00:00Z")), "on the 1st the day has no extract yet").toBe("2026-11-01");
    expect(offeredDay(new Date("2026-12-02T00:30:00Z"))).toBe("2026-12-01");
});

it("keeps the terrain and the 3D view when production takes new road data for the area that it serves", async () => {
    const swiss = structuredClone(status) as Status;
    swiss.targets.forEach((target) => Object.assign(target, { region: "central-switzerland", lock: null }));
    const keep = () => [...document.querySelectorAll("label")].find((label) => label.textContent?.includes("Leave the 3D view and terrain"))!.querySelector("input")!;
    const prod = screen("#/bake?to=prod&region=central-switzerland&on=trailview", swiss);
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    expect(keep().checked).toBe(true);
    button("Make the plan").click();
    await vi.waitFor(() => expect(prod.posted()).toHaveLength(1));
    const args = prod.posted()[0];
    expect(args[args.indexOf("--keep") + 1]).toBe("planner/terrain,planner/trailview-features,planner/trailview-rules,planner/trailview-ground,planner/trailview-colour");
    await unmount(prod.shown);

    const local = screen("#/bake?region=central-switzerland&on=trailview", swiss);
    await vi.waitFor(() => expect(button("Make the plan").disabled).toBe(false));
    expect(keep().checked, "this computer").toBe(false);
    button("Make the plan").click();
    await vi.waitFor(() => expect(local.posted()).toHaveLength(1));
    expect(local.posted()[0]).not.toContain("--keep");
    await unmount(local.shown);

    const keptLayers = [{ layer: "planner/terrain", text: "" }, { layer: "planner/trailview-features", text: "" }];
    const kept = { ...planned, review: { ...planned.review, keep: keptLayers } };
    screen(`#/bake?to=prod&region=central-switzerland&plan=${planned.id}`, swiss, kept);
    await vi.waitFor(() => expect(text()).toContain("Stays as baked: 3D view, terrain. They keep the road data of their last bake."));
});

it("bakes this computer and production only, never a folder of the tune", async () => {
    const tune = structuredClone(status) as Status;
    tune.targets.push({ ...structuredClone(tune.targets[0]), target: "tune-1" });
    const { shown } = screen("#/bake?to=tune-1", tune);
    const destinations = [...document.querySelectorAll('[role="radio"]')];
    expect(destinations.map((radio) => [radio.textContent?.trim(), radio.getAttribute("aria-checked")])).toEqual([
        ["This computer", "false"],
        ["Production", "false"],
    ]);
    await unmount(shown);
});
