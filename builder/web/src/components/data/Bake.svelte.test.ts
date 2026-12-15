// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import areasExample from "../../../test-support/data/areas.json";
import regionExample from "../../../test-support/data/sources-region.json";
import planned from "../../../test-support/data/run-planned.json";
import running from "../../../test-support/data/run-running.json";
import status from "../../../test-support/data/status.json";
import type { Areas } from "../../lib/data/areas";
import { CliQuery } from "../../lib/data/query.svelte";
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
/** The server answers the reads, starts a plan run and a bake; the posts that act are kept. */
function screen(hash: string, shown: Status = status as Status, plan: unknown = planned, region = regionExample) {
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
                    : args.includes("--dry-run")
                      ? { run: planned.id, review: null }
                      : { run: running.id, review: planned.review.id };
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    const query = new CliQuery<Areas>(["areas"]);
    void query.refresh();
    const page = mount(Bake, { target: document.body, props: { hash, status: shown, areas: query } });
    const calls = () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]);
    const posted = () => calls().filter((args) => !["areas", "sources", "runs"].includes(args[0]));
    const read = () => calls().filter((args) => args[0] === "sources");
    return { shown: page, posted, read };
}
const text = () => document.body.textContent ?? "";
const button = (label: string, within: ParentNode = document) => [...within.querySelectorAll("button")].find((button) => button.textContent?.trim().startsWith(label))!;
it("reviews a local preview with no core flags, then starts the exact reviewed command", async () => {
    const empty = structuredClone(status) as Status;
    empty.targets[0].serving = null;
    empty.targets[0].release = null;
    const area = screen("#/", empty);
    await vi.waitFor(() => expect(document.querySelector<HTMLInputElement>('input[type="search"]')!.disabled).toBe(false));
    const search = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    search.value = "central";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    button("Use this area").click();
    expect(location.hash).toBe("#/bake?region=central-switzerland");
    await unmount(area.shown);

    const contents = screen(location.hash, empty);
    await vi.waitFor(() => expect(text()).toContain("Local preview only"));
    expect(text()).toContain("Planner map, Routing, and Search");
    expect(document.querySelector('a[href$="source=snow"]')).toBeTruthy();
    expect([...document.querySelectorAll("label")].find((label) => label.textContent?.includes("Forest"))?.querySelector("input")?.disabled).toBe(true);
    button("Review local bake").click();
    await vi.waitFor(() => expect(location.hash).toContain(`plan=${planned.id}`));
    expect(contents.posted()).toEqual([["update", "local", "--region", "central-switzerland", "--source", "geofabrik-extracts@2026-12-01", "--dry-run"]]);
    await unmount(contents.shown);

    const plan = screen(location.hash);
    await vi.waitFor(() => expect(button("Start local bake")).toBeTruthy());
    button("Start local bake").click();
    await vi.waitFor(() => expect(plan.posted()).toEqual([planned.review.args]));
    await unmount(plan.shown);
});

it("keeps a partial selection until completion is requested and posts only the edit", async () => {
    const region = structuredClone(regionExample);
    const tv = region.choices.additions.find((item) => item.name === "trailview")!;
    Object.assign(tv, { selected: ["trailview-features"], partial: true });
    const first = screen("#/bake?region=europe", status as Status, planned, region);
    await vi.waitFor(() => expect(text()).toContain("Partial TrailView"));
    button("Complete TrailView").click();
    expect(location.hash).toBe("#/bake?region=europe&add=trailview");
    await unmount(first.shown);
    const next = screen(location.hash);
    await vi.waitFor(() => expect(button("Review local bake")).toBeDefined());
    button("Review local bake").click();
    await vi.waitFor(() => expect(next.posted()).toEqual([["update", "local", "--region", "europe", "--add", "trailview", "--dry-run"]]));
    await unmount(next.shown);
});

it("uses the offered actions unchanged, with separate reviews against served roads", async () => {
    const shown = structuredClone(status) as Status;
    for (const name of ["terrain", "trailview"]) shown.targets[0].actions.push({ name, args: ["update", "local", "--refresh", name, "--dry-run"] });
    const page = screen("#/", shown);
    for (const label of ["Review road update", "Review terrain", "Review TrailView"]) button(label).click();
    await vi.waitFor(() => expect(page.posted()).toEqual(shown.targets[0].actions.map((action) => action.args)));
    await unmount(page.shown);
});

it("shows retained work, replacement and drift before a new approval", async () => {
    const plan = {
        ...planned,
        review: {
            ...planned.review,
            base: "older",
            keep: [{ layer: "planner/trailview-features", text: "keeps its previous input" }],
            coverage: { ...planned.review.coverage, from: "Europe", changed: true },
        },
    };
    const page = screen(`#/bake?plan=${plan.id}`, status as Status, plan);
    await vi.waitFor(() => expect(text()).toContain("Freiburg replaces Europe"));
    expect(text()).toContain("keeps its previous input");
    expect(button("Start local bake")).toBeUndefined();
    button("Review again").click();
    await vi.waitFor(() => expect(page.posted()).toEqual([plan.intent.review_args]));
    await unmount(page.shown);
});
