// What `obc data sources --region|--box --json` writes: the sources that a bake of an area reads,
// and `obc data get --dry-run --json`, the review of what a get of some of them starts.
import type { Area, Bbox } from "./areas";
import { day } from "./releases";
import type { RunSummary } from "./shapes";

export type Need = "held" | "download" | "prepare" | "unknown";

export type SourceState = "on_disk" | "missing" | "running";

export interface Choice {
    name: string;
    partial: boolean;
    selected: string[];
    add_blocked: string | null;
    remove_blocked: string | null;
    missing: string | null;
}

export interface RegionSources {
    can_get: string[];
    prerequisite: string | null;
    choices: { included: string[]; additions: Choice[]; preview: boolean };
    region: string;
    name: string;
    boxes: Bbox[];
    countries: string[];
    /** An `incomplete` product: its step list stopped, for `reason`. */
    products: { product: string; incomplete: boolean; reason: string | null }[];
    layers: { layer: string; need: Need; sources: string[]; reason: string | null }[];
    sources: RegionSource[];
}

export interface RegionSource {
    source: string;
    /** What it is, in a few words. */
    use: string | null;
    state: SourceState;
    /** The run that gets it while it is `running`. */
    run: string | null;
    /** Why its need is `unknown`. */
    why: string | null;
    credential_missing: boolean;
    for_region: {
        need: Need;
        /** The version that a bake reads: of a prepared source, the newest in its home. */
        version: string | null;
        requests: number;
        held_requests: number;
        /** The bytes on disk that a bake reads. */
        held_bytes: number;
        download_bytes: number;
        unknown_requests: number;
        /** For a source that only a prepare reads: the prepared source whose need it has. */
        read_by: string | null;
        after_stop: boolean;
    };
}

export interface GetReview {
    id: string;
    region: string;
    name: string;
    /** The fetches, then the prepares. */
    work: Work[];
    store_bytes: number;
    machine: { store_free_bytes: number | null; refusals: string[] };
    /** The arguments that start the get of this review. */
    args: string[];
}

export interface Work {
    source: string;
    action: "fetch" | "prepare";
    version: string | null;
    fetches: number;
    /** The known bytes into the store; `null` when a fetch has no known size. */
    bytes: number | null;
    /** What the page reads of the review of a prepare. */
    prepare: { cost: { wall_ms: number | null; store_bytes: number; archive_bytes: number | null } } | null;
}

/** The prepared sources whose versions a bake reads, as the page names them. A reference of
 *  national models, the downloads `<prefix><country>`, adds its area to the version before. */
const REFERENCES: { id: string; title: string; models?: { prefix: string; noun: string } }[] = [
    { id: "wiki", title: "Wiki" },
    { id: "terrain", title: "Terrain", models: { prefix: "dtm-", noun: "national terrain model" } },
    { id: "forest", title: "Forest", models: { prefix: "canopy-", noun: "canopy model" } },
    { id: "climate", title: "Climate" },
    { id: "snow", title: "Snow" },
    { id: "colour", title: "Colour" },
];

export const referenceOf = (id: string) => REFERENCES.find((reference) => reference.id === id);

/** The name of `source` in a sentence: the short title of a reference, else its `use`. */
export const named = (source: RegionSource): string => referenceOf(source.source)?.title ?? source.use ?? source.source;

/** The national models of the reference `id` that `region` reads. */
export const modelsOf = (region: RegionSources, id: string): RegionSource[] => {
    const prefix = referenceOf(id)?.models?.prefix;
    return prefix ? region.sources.filter((at) => at.for_region.read_by === id && at.source.startsWith(prefix) && !at.source.endsWith("global")) : [];
};

const ORDER: Record<SourceState, number> = { running: 0, missing: 1, on_disk: 2 };

/** The rows of the table: each source that a bake reads itself, what runs and what is missing first. */
export const rowsOf = (region: RegionSources): RegionSource[] =>
    region.sources.filter((at) => !at.for_region.read_by).sort((a, b) => ORDER[a.state] - ORDER[b.state]);

/** The sources whose access key a bake of `region` still needs, with the row that waits for it. */
export const keysOf = (region: RegionSources): { source: string; row: string }[] =>
    region.sources
        .filter((at) => at.credential_missing && at.for_region.need !== "held")
        .map((at) => ({ source: at.source, row: at.for_region.read_by ?? at.source }));

/** Whether `row` can start now: missing, with a known need and every access key. */
export const startable = (region: RegionSources, row: RegionSource): boolean =>
    region.can_get.includes(row.source);

/** The road data day of a bake, which `--source` names to `sources` and `get` as Bake names it. */
const day_ = (road: string | null): string[] => (road ? ["--source", `geofabrik-extracts@${road}`] : []);

export const regionArgs = (area: Area, road: string | null): string[] => ["sources", area.flag, area.value, ...day_(road)];

/** The review of a get of `ids` in `area`. */
export const getArgs = (ids: string[], area: Area, road: string | null): string[] => ["get", ...ids, area.flag, area.value, ...day_(road), "--dry-run"];

/** The sources that the run of `args` gets, as the engine reads them. */
export function getsOf(args: readonly string[]): string[] {
    if (args[0] === "get") return args.slice(1, args.findIndex((arg, i) => i > 0 && arg.startsWith("-")) >>> 0);
    return args[0] === "source" && (args[1] === "prepare" || args[1] === "refresh") && args[2] ? [args[2]] : [];
}

/** The last run of `runs` (newest first) that got `source`, when it failed or stopped. */
export function stoppedIn(source: string, runs: RunSummary[]): RunSummary | null {
    const last = runs.find((run) => getsOf(run.args).includes(source));
    return last && (last.state === "failed" || last.state === "stopped") ? last : null;
}

/** A time ahead, coarsely: `about 40 min`, `about 6 h`. */
export const about = (ms: number): string => (ms < 3_600_000 ? `about ${Math.max(1, Math.round(ms / 60_000))} min` : `about ${Math.round(ms / 3_600_000)} h`);

/** A version as a person reads it: a day, a digest by its first 8 digits, else as it is. */
export function versionText(version: string | null): string {
    if (!version) return "—";
    if (/^[0-9a-f]{64}$/.test(version)) return version.slice(0, 8);
    return day(version.slice(0, 10)) === version.slice(0, 10) ? version : day(version.slice(0, 10));
}
