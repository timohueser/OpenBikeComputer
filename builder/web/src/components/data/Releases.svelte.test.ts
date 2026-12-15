// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import review from "../../../test-support/data/publish-review.json";
import example from "../../../test-support/data/status.json";
import { CliQuery } from "../../lib/data/query.svelte";
import { roadText } from "../../lib/data/releases";
import type { RunList, Status, ReleaseSummary } from "../../lib/data/shapes";
import Releases from "./Releases.svelte";

afterEach(() => {
    vi.unstubAllGlobals();
    document.body.replaceChildren();
});

/** The server answers the review with `answer`; the commands that change something are kept. */
function server(answer: unknown = review) {
    const fetch = vi.fn(async (_url: string, init: { body: string }) => {
        const args: string[] = JSON.parse(init.body).args;
        const failed = { id: args[1], state: "failed", phases: [], error: { code: "failed", message: "the follower does not serve it", fix: "", kept: [] } };
        const output = args.includes("--dry-run") ? answer : args[0] === "runs" ? failed : { run: "2026-10-12-120000", review: null };
        return new Response(JSON.stringify({ exit: 0, output }));
    });
    vi.stubGlobal("fetch", fetch);
    const reads = (args: string[]) => args.includes("--dry-run") || args[0] === "runs";
    return () => fetch.mock.calls.map(([, init]) => JSON.parse(init.body).args as string[]).filter((args) => !reads(args));
}

/** The screen of the example; `change` edits its status first. The lock of prod is free. */
function screen(change: (status: Status) => void = () => {}, list: RunList = { runs: [] }) {
    const status = new CliQuery<Status>([]);
    status.output = structuredClone(example) as Status;
    status.output.targets.find(({ target }) => target === "prod")!.lock = null;
    change(status.output);
    const runs = new CliQuery<RunList>(["runs"]);
    runs.output = list;
    return mount(Releases, { target: document.body, props: { status, runs } });
}

const button = (label: string) => [...document.querySelectorAll("button")].find((button) => button.textContent === label)!;
const [local, prod] = example.targets;

it("explains a blocked preview without offering publication", async () => {
    const posted = server();
    const page = screen(({ targets }) => {
        targets[1].publish = null;
        targets[1].publish_blocked = ["Include device maps before publishing."];
    });
    expect(document.body.textContent).toContain("Include device maps before publishing.");
    expect(button("Publish 0d9e…")).toBeUndefined();
    expect(posted()).toEqual([]);
    await unmount(page);
});

it("production offers the release of this computer, reviews it in place, and publishes what the review showed", async () => {
    const posted = server();
    const releases = screen();
    try {
        expect(document.body.textContent).toContain("This computer serves 0d9e");
        button("Publish 0d9e…").click();
        await vi.waitFor(() => expect(document.body.textContent).toContain("They lose Austria, Switzerland, and Liechtenstein."));
        expect(document.body.textContent).toContain("Planner map (3 → 4) changes format");
        expect(document.body.textContent).toContain("7f3a is kept for roll back");
        expect(posted()).toEqual([]);
        button("Publish 0d9e").click();
        await vi.waitFor(() => expect(posted()).toEqual([["publish", "prod", "--expect", "7c41e09a2b33", "--accept-format-change", "--yes"]]));
    } finally {
        await unmount(releases);
    }
});

it("production publishes nothing while its review refuses or another machine holds its lock", async () => {
    let posted = server({ ...review, refusals: ["The follower is behind."] });
    const refused = screen();
    try {
        button("Publish 0d9e…").click();
        await vi.waitFor(() => expect(document.body.textContent).toContain("The follower is behind."));
        button("Publish 0d9e").click();
        expect(button("Publish 0d9e").disabled).toBe(true);
        expect(posted()).toEqual([]);
    } finally {
        await unmount(refused);
    }
    // A lock before the offer, and a lock that comes while the review is open.
    const held = () => structuredClone(prod.lock);
    const locked = screen((status) => { status.targets.find(({ target }) => target === "prod")!.lock = held(); });
    try {
        expect(button("Publish 0d9e…").disabled).toBe(true);
    } finally {
        await unmount(locked);
    }
    posted = server();
    const status = new CliQuery<Status>([]);
    status.output = structuredClone(example) as Status;
    const target = () => status.output!.targets.find(({ target }) => target === "prod")!;
    target().lock = null;
    const runs = new CliQuery<RunList>(["runs"]);
    runs.output = { runs: [] };
    const reviewing = mount(Releases, { target: document.body, props: { status, runs } });
    try {
        button("Publish 0d9e…").click();
        await vi.waitFor(() => expect(button("Publish 0d9e")).toBeTruthy());
        target().lock = held();
        flushSync();
        button("Publish 0d9e").click();
        expect(button("Publish 0d9e").disabled).toBe(true);
        expect(posted()).toEqual([]);
    } finally {
        await unmount(reviewing);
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
        target.publish = null;
        target.release!.rollback = { id: local.release.serving.id, since: "2026-10-12T08:00:00Z" };
        target.rollback = structuredClone(local.serving) as ReleaseSummary;
    });
    try {
        expect(document.body.textContent).not.toContain("This computer serves 0d9e");
        expect(document.body.textContent).toContain("Rolled back from 0d9e");
        expect(button("Return to 0d9e").disabled).toBe(false);
    } finally {
        await unmount(rolled);
    }
});

it("a failed publish shows under the release that it copied, and a publish of an older release is no roll back", async () => {
    server();
    const run = (id: string, args: string[], state: RunList["runs"][number]["state"]) => ({
        id,
        args,
        started: `${id.slice(0, 10)}T12:00:00Z`,
        state,
        wall_ms: 1,
        bytes_fetched: 0,
        bytes_built: 0,
        target: args[1],
        region: null,
        parts: [],
        switched: [],
        error: null,
    });
    const publish = ["publish", "prod", "--expect", "7c41e09a2b33", "--yes"];
    // Run 2026-10-10 started before this computer baked 0d9e; run 2026-10-12 after.
    const before = screen(() => {}, { runs: [run("2026-10-10-120000", publish, "failed")] });
    try {
        expect(document.body.textContent).toContain("This computer serves 0d9e");
        expect(document.body.textContent).not.toContain("failed");
    } finally {
        await unmount(before);
    }
    const after = screen(() => {}, { runs: [run("2026-10-12-120000", publish, "failed")] });
    try {
        await vi.waitFor(() => expect(document.body.textContent).toContain("The publish 0d9e failed: the follower does not serve it."));
    } finally {
        await unmount(after);
    }
    // Production serves the older 7f3a and keeps 0d9e, made later, because the newest run published 7f3a.
    const published = screen(
        (status) => {
            const target = status.targets.find(({ target }) => target === "prod")!;
            target.publish = null;
            target.release!.rollback = { id: local.release.serving.id, since: "2026-10-12T08:00:00Z" };
            target.rollback = structuredClone(local.serving) as ReleaseSummary;
        },
        { runs: [run("2026-10-12-080000", publish, "ok")] },
    );
    try {
        expect(document.body.textContent).not.toContain("rolled back");
        expect(button("Roll back to 0d9e").disabled).toBe(false);
    } finally {
        await unmount(published);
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
    const summary = structuredClone(prod.serving) as ReleaseSummary;
    expect(roadText(summary)).toBe("road data 8 Oct 2026");
    summary.reads.push({ source: "geofabrik-extracts", version: "2026-09-01", layers: ["planner/trailview-features"] });
    expect(roadText(summary)).toBe("road data 8 Oct 2026, TrailView 1 Sept");
});
