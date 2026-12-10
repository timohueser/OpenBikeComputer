// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import review from "../../../test-support/data/publish-review.json";
import example from "../../../test-support/data/status.json";
import { CliQuery } from "../../lib/data/query.svelte";
import { roadText } from "../../lib/data/releases";
import type { RunList, Status, Summary } from "../../lib/data/shapes";
import Releases from "./Releases.svelte";

afterEach(() => {
    vi.unstubAllGlobals();
    document.body.replaceChildren();
});

/** The server answers the review with the example; the commands that change something are kept. */
function server() {
    const fetch = vi.fn(async (_url: string, init: { body: string }) => {
        const args: string[] = JSON.parse(init.body).args;
        const output = args.includes("--dry-run") ? review : { run: "2026-10-12-120000", review: null };
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    return () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]).filter((args) => !args.includes("--dry-run"));
}

/** The screen of the example; `change` edits its status first. The lock of prod is free. */
function screen(change: (status: Status) => void = () => {}) {
    const status = new CliQuery<Status>([]);
    status.output = structuredClone(example) as Status;
    status.output.targets.find(({ target }) => target === "prod")!.lock = null;
    change(status.output);
    const runs = new CliQuery<RunList>(["runs"]);
    runs.output = { runs: [] };
    return mount(Releases, { target: document.body, props: { status, runs } });
}

const button = (label: string) => [...document.querySelectorAll("button")].find((button) => button.textContent === label)!;
const [local, prod] = example.targets;

it("production offers the release of this computer, reviews it in place, and publishes what the review showed", async () => {
    const posted = server();
    const releases = screen();
    try {
        expect(document.body.textContent).toContain("This computer serves 0d9e");
        button("Publish 0d9e…").click();
        await vi.waitFor(() => expect(document.body.textContent).toContain("They lose Austria, Switzerland, and Liechtenstein."));
        expect(document.body.textContent).toContain("planner/basemap (3 → 4) change format");
        expect(document.body.textContent).toContain("7f3a is kept for roll back");
        expect(posted()).toEqual([]);
        button("Publish 0d9e").click();
        await vi.waitFor(() => expect(posted()).toEqual([["publish", "prod", "--expect", "7c41e09a2b33", "--accept-format-change", "--yes"]]));
    } finally {
        await unmount(releases);
    }
});

it("the roll back of production asks once, and a release that it rolled back from is not offered again", async () => {
    const posted = server();
    const asked = screen();
    try {
        const back = prod.release.rollback!.id;
        button("Roll back to 2c91").click();
        flushSync();
        expect(document.body.textContent).toContain("Roll back production to 2c91? Riders get the road data of 1 Sept again within a minute.");
        expect(posted()).toEqual([]);
        button("Roll back to 2c91").click();
        await vi.waitFor(() => expect(posted()).toEqual([["rollback", "prod", "--expect", back, "--yes"]]));
    } finally {
        await unmount(asked);
    }

    // Production rolled back from the release of this computer: it keeps it, made later, for roll back.
    const rolled = screen((status) => {
        const target = status.targets.find(({ target }) => target === "prod")!;
        target.release!.rollback = { id: local.release.serving.id, since: "2026-10-12T08:00:00Z" };
        target.rollback = structuredClone(local.serving) as Summary;
    });
    try {
        expect(document.body.textContent).not.toContain("This computer serves 0d9e");
        expect(document.body.textContent).toContain("Rolled back from 0d9e");
        expect(button("Return to 0d9e").disabled).toBe(false);
    } finally {
        await unmount(rolled);
    }
});

it("this computer rolls back at once, and a running bake holds it", async () => {
    const posted = server();
    const free = screen();
    try {
        expect(document.body.textContent).toContain("Germany, Austria and Switzerland · road data 8 Oct 2026");
        button("Roll back to 7f3a").click();
        await vi.waitFor(() => expect(posted()).toEqual([["rollback", "local", "--expect", local.release.rollback!.id]]));
    } finally {
        await unmount(free);
    }
    const held = screen((status) => {
        status.targets.find(({ target }) => target === "local")!.lock = { machine: "laptop", run: "2026-10-12-101500", ended: false, died: false };
    });
    try {
        expect(button("Roll back to 7f3a").disabled).toBe(true);
    } finally {
        await unmount(held);
    }
});

it("names the road data day, and the older day of TrailView when a bake kept it", () => {
    const summary = structuredClone(prod.serving) as Summary;
    expect(roadText(summary)).toBe("road data 8 Oct 2026");
    summary.reads.push({ source: "geofabrik-extracts", version: "2026-09-01", layers: ["planner/trailview-features"] });
    expect(roadText(summary)).toBe("road data 8 Oct 2026, TrailView 1 Sept");
});
