// Hash routes, so that the page works behind any SSH tunnel port with no server rewrites.
import { cardOf, cardsOf, refreshKeeps } from "./contents";
import { flagsOf, type Flags } from "./flags";
import type { Target } from "./shapes";

export const SCREENS = [
    { id: "bake", label: "Bake", hash: "#/" },
    { id: "overview", label: "Overview", hash: "#/overview" },
    { id: "releases", label: "Releases", hash: "#/releases" },
    { id: "sources", label: "Sources", hash: "#/sources" },
    { id: "machine", label: "Machine", hash: "#/machine" },
    // The view of one run, `#/runs/ID`, which Past bakes and other screens link to.
    { id: "runs", label: "Run", hash: "#/runs", nav: false },
] as const;

export type Screen = (typeof SCREENS)[number];

const MOVED: Record<string, Screen["id"]> = { downloads: "sources", references: "sources", local: "releases", prod: "releases" };

/** The screen of a hash such as `#/runs/ID`: its first segment names the screen. The links of
 *  screens that moved open the screen that has them now. */
export function screenAt(hash: string): Screen {
    const first = hash.replace(/^#\/?/, "").split(/[/?]/)[0];
    const id = MOVED[first] ?? first;
    return SCREENS.find((screen) => screen.id === id) ?? SCREENS[0];
}

/** The run of a hash such as `#/runs/ID`, or null on the list of runs. */
export function runAt(hash: string): string | null {
    const [first, id] = hash.replace(/^#\/?/, "").split("/");
    return first === "runs" && id ? id : null;
}

export type SourceView = "source" | "layer" | "region";

/** What the Sources screen shows: a view of every source `#/sources?by=source|layer|region` (with
 *  `&region=ID` for a region), a source `#/sources/ID`, or the review of a prepare
 *  `#/sources/ID/prepare?region=ID|box=W,S,E,N`. An id can hold `/`, so it is encoded. */
export function sourceAt(hash: string): {
    id: string | null;
    prepare: boolean;
    by: SourceView;
    area: { flag: "--region" | "--box"; value: string } | null;
} {
    const [path, query = ""] = hash.replace(/^#\/?/, "").split("?");
    const [, id, prepare] = path.split("/");
    const params = new URLSearchParams(query);
    const [region, box, by] = [params.get("region"), params.get("box"), params.get("by")];
    return {
        id: id ? decodeURIComponent(id) : null,
        prepare: prepare === "prepare",
        by: by === "layer" || by === "region" ? by : "source",
        area: region ? { flag: "--region", value: region } : box ? { flag: "--box", value: box } : null,
    };
}

const encoded = (value: string) => encodeURIComponent(value).replaceAll("%2F", "/").replaceAll("%2C", ",");

export function prepareHash(id: string, area: { flag: "--region" | "--box"; value: string } | null = null): string {
    const at = area ? `?${area.flag === "--region" ? "region" : "box"}=${encoded(area.value)}` : "";
    return `#/sources/${encodeURIComponent(id)}/prepare${at}`;
}

export function viewHash(by: SourceView, region: string | null = null): string {
    if (by === "source") return "#/sources";
    return `#/sources?by=${by}${region ? `&region=${encoded(region)}` : ""}`;
}

/** What the Bake screen of this computer shows, from
 *  `#/bake?region=ID|box=W,S,E,N&on=CARD,…&day=DAY&keep=CARD,…&only=LAYER,…&refresh=SOURCE=DAYS&plan=RUN&run=RUN`:
 *  the URL keeps each choice, so that a reload or a link opens the same step. `only` and `refresh`
 *  come from a link of another screen and go to the plan as `--only` and `--refresh`. `day` is the
 *  road data day that the person chose, `""` for none: the update then picks it by its own rules.
 *  Without `day`, the page offers one. `keep` holds the cards that stay as this computer serves
 *  them, also the terrain. */
export interface BakeRoute {
    area: { flag: "--region" | "--box"; value: string } | null;
    on: string[];
    day: string | null;
    keep: string[];
    only: string | null;
    refresh: string | null;
    plan: string | null;
    run: string | null;
}

/** The source of the road data, whose day a plan names with `--source`. */
export const ROAD_DATA = "geofabrik-extracts";

/** The road data day that a bake offers: the newest first of a month, which Geofabrik keeps. A
 *  day's extract comes after the day ends, so on the 1st it is the first of the month before. */
export function offeredDay(today: Date): string {
    const back = today.getUTCDate() === 1 ? 1 : 0;
    return new Date(Date.UTC(today.getUTCFullYear(), today.getUTCMonth() - back, 1)).toISOString().slice(0, 10);
}

export function bakeAt(hash: string): BakeRoute {
    const params = new URLSearchParams(hash.split("?")[1] ?? "");
    const region = params.get("region");
    const box = params.get("box");
    return {
        area: region ? { flag: "--region", value: region } : box ? { flag: "--box", value: box } : null,
        on: params.get("on")?.split(",").filter(Boolean) ?? [],
        day: params.get("day"),
        keep: params.get("keep")?.split(",").filter(Boolean) ?? [],
        only: params.get("only"),
        refresh: params.get("refresh"),
        plan: params.get("plan"),
        run: params.get("run"),
    };
}

export function bakeHash({ area, on, day, keep, only, refresh, plan, run }: BakeRoute): string {
    const params = new URLSearchParams();
    if (area) params.set(area.flag === "--region" ? "region" : "box", area.value);
    if (on.length) params.set("on", on.join(","));
    if (day !== null) params.set("day", day);
    if (keep.length) params.set("keep", keep.join(","));
    if (only) params.set("only", only);
    if (refresh) params.set("refresh", refresh);
    if (plan) params.set("plan", plan);
    if (run) params.set("run", run);
    const query = params.toString().replaceAll("%2C", ",").replaceAll("%2F", "/");
    return `#/bake${query ? `?${query}` : ""}`;
}

/** The Bake route that plans an update of this computer with the settings `flags`. A later flag
 *  wins, as when `obc data update` applies the flags of a run to the settings that it serves. */
export function bakeOf(flags: Flags): BakeRoute {
    const route: BakeRoute = { area: null, on: [], day: null, keep: [], only: null, refresh: null, plan: null, run: null };
    const parts = new Set<string>();
    for (const [flag, value] of flags) {
        if (flag === "--region" || flag === "--box") route.area = { flag, value };
        else if (flag === "--add") parts.add(value);
        else if (flag === "--remove") parts.delete(value);
        else if (flag === "--only") route.only = value;
        else if (flag === "--keep") route.keep = [...new Set(value.split(",").flatMap((layer) => cardOf(layer) ?? []))];
        else if (flag === "--refresh") route.refresh = value;
        else if (flag === "--source" && value.startsWith(`${ROAD_DATA}@`)) route.day = value.slice(ROAD_DATA.length + 1);
    }
    return { ...route, on: cardsOf([...parts]) };
}

/** The settings of what `target` serves: its area and its parts. `--box` names its region `box`. */
export function served(target: Target): Flags {
    const region = target.serving?.region;
    const box = region === "box" ? target.area?.boxes[0] : undefined;
    const area: Flags = box ? [["--box", `${box.west},${box.south},${box.east},${box.north}`]] : region ? [["--region", region]] : [];
    return [...area, ...(target.serving?.parts ?? []).map((part): [string, string] => ["--add", part])];
}

/** The road data day of the update `args` with `parts` when it is a refresh of the road data, as
 *  the road data line of Bake starts it: it names the day and keeps what a refresh keeps. */
export function refreshOf(args: readonly string[], parts: string[]): string | null {
    const { day, keep } = bakeOf(flagsOf(args));
    const kept = refreshKeeps(cardsOf(parts));
    const same = keep.length === kept.length && kept.every((id) => keep.includes(id));
    return day && args.includes("--keep") && same ? day : null;
}
