import type { Bbox } from "./areas";
import type { CliError } from "./cli";

// The JSON of the commands that the page reads. `test-support/data/` has an example of each.

/** What `obc data --json` writes about this machine and each target. The header shows it and
 *  polls it. */
export interface Status {
    machine: Machine;
    targets: Target[];
}

/** A target as `obc data --json` gives it. */
export interface Target {
    target: string;
    kind: "dir" | "r2";
    /** The folder of a dir target, or the public URL of an R2 bucket. */
    at: string;
    /** `null` while it serves nothing. */
    release: { serving: Role; rollback: Role | null } | null;
    /** The machine that made the serving release, and when. */
    made: { machine: string; time: string } | null;
    /** How `obc data serve` gives a dir target to each app; `null` for an R2 target. */
    serve: Listening | null;
    lock: Holder | null;
    lock_error: string | null;
    region: string | null;
    /** The parts that the serving release has on, as `--add` names them. */
    parts: string[];
    /** The area of the serving release as boxes: a box region, and the bounds of Geofabrik areas. */
    area: { name: string; boxes: Bbox[]; missing: string | null } | null;
    /** Each source version that the serving release read; `retrieved` is when a machine first
     *  fetched it. */
    sources: { source: string; version: string; retrieved: string | null }[];
    /** `null` while the target serves nothing or its steps cannot be listed. */
    layers: Layer[] | null;
    blocked: { layer: string; step: string; reason: string }[];
    notes: Note[];
    /** The pointer keys whose bytes are not those of the serving release. */
    drift: string[];
    error: string | null;
    fix: string | null;
    /** The command to run next, or the run to wait for. */
    next: string | null;
}

/** Where `obc data serve` listens, and the command that opens each app. */
export interface Listening {
    target: string;
    url: string;
    network: string | null;
    links: { app: string; how: string }[];
}

/** What `obc data router TARGET --json` writes: the answer of the follower of an R2 target for
 *  each release; `reason` is `null` when it serves it. */
export interface Router {
    target: string;
    serving: Answer | null;
    rollback: Answer | null;
    next: Role | null;
}

export interface Answer {
    release: string;
    reason: string | null;
}

/** What a layer bakes without, such as a prepared source that no target lists yet. */
export interface Note {
    layer: string;
    text: string;
}

/** A release and the time that the target took it. */
export interface Role {
    id: string;
    since: string;
}

/** A layer of a target: its state against the serving release, and what a picture of the layers
 *  needs. `reads` names layers and sources. */
export interface Layer {
    layer: string;
    state: "ok" | "stale" | "off";
    /** Why a stale layer is stale: `source` names a source that has a newer version. */
    cause: { kind: string; source?: string } | null;
    /** Why a stale layer is stale, in a few words. */
    text: string | null;
    shape: "tiled" | "whole" | null;
    /** The version of its steps, in the code. */
    format: number | null;
    revision: number | null;
    /** The version in the serving release. */
    served_format: number | null;
    served_revision: number | null;
    readers: string[];
    reads: string[];
    /** The grid leaves of a tiled layer, `I-J`, and those that a build changes. */
    leaves: string[];
    stale_leaves: string[];
}

export const LAYER_MARK: Record<Layer["state"], string> = { ok: "✓", stale: "●", off: "○" };

/** Why a layer is in its state, in a few words. */
export function layerText(layer: Layer): string {
    return layer.text ?? (layer.state === "off" ? "off" : "up to date");
}

/** The causes of the stale layers of a target, each once. */
export function causes(layers: Layer[]): string {
    return [...new Set(layers.flatMap((layer) => (layer.state === "stale" && layer.text ? [layer.text] : [])))].join(" · ");
}

/** `19.3`, or `null` without a version. */
export function version(format: number | null, revision: number | null): string | null {
    return format === null ? null : `${format}.${revision}`;
}

/** The error of a target that cannot be read, as the CLI writes an error. */
export function failure(target: Target): CliError | null {
    return target.error === null ? null : { code: "failed", message: target.error, fix: target.fix ?? "" };
}

/** `a, b, and c`, or `nothing`. */
export function list(items: string[]): string {
    return items.length ? new Intl.ListFormat("en").format(items) : "nothing";
}

/** What `obc data update TARGET --dry-run --json` writes. */
export interface Review {
    /** Start the update with `--expect ID`: it starts only when the decisions are these. */
    id: string;
    target: string;
    base: string | null;
    settings: { region: string; layers: string[]; refresh: Record<string, number | "manual"> };
    layers: {
        layer: string;
        text: string;
        steps: string[];
        /** The grid leaves of a tiled layer that bake. */
        leaves: string[];
        drops: string[];
        /** The grid leaves of `drops`. */
        dropped_leaves: string[];
        readers: string[];
        /** What the new format means for each reader. */
        format: { from: number; to: number; readers: { reader: string; effect: string }[] } | null;
    }[];
    notes: Note[];
    /** For prod: why its follower or its tiles Worker cannot serve the release, with the fix. */
    services: string[];
    sources: { source: string; from: string | null; to: string }[];
    /** Each layer of `--keep` that a bake would change, with the first change that it does not take. */
    keep: { layer: string; text: string }[];
    /** The outputs that the release keeps by reference. */
    kept: number;
    fetches: { source: string; version: string; params: [string, string][]; bytes: number | null }[];
    /** The steps that build, and those whose output the store has from an earlier build, `built`. */
    bakes: Build[];
    reused: Build[];
    downloads: { files: number; bytes: number };
    cost: {
        wall_ms: number;
        peak_rss_bytes: number | null;
        store_bytes: number;
        upload_bytes: number;
        unknown: { estimate: string[]; peak: string[]; guess: string[]; size: string[] };
    };
    machine: { refusals: string[] };
    after: { rollback: string | null; collects: { release: string; keys: number; bytes: number } | null };
    /** The arguments that start the update of this review. */
    args: string[];
    /** The names that `--add` and `--remove` take; `settings.layers` holds those that are on. */
    optional: string[];
}

/** A step of a review; `built` is `YYYY-MM-DDTHH:MM:SSZ`. */
export interface Build {
    step: string;
    estimate: { wall_ms: number; client_bytes: number } | null;
    built: string | null;
}

/** What `update --json` writes: the run that it started. */
export interface Started {
    run: string;
    /** `null` for `--plan`, whose run makes the review. */
    review: string | null;
}

/** The run that holds the lock of a target, from its `lock.json`. A run on another machine shows
 *  only this, read only. */
export interface Holder {
    machine: string;
    run: string;
    /** The review that the run does; `null` until the run has it. */
    review: string | null;
    phase: Phase;
    /** `YYYY-MM-DDTHH:MM:SSZ`; the run writes it each minute. */
    heartbeat: string;
    /** Each layer that the run bakes, at the last heartbeat. */
    progress: { layer: string; done: number; total: number }[];
    /** Why the run waits in `router-ready`: the last answer of the follower of the target. */
    waiting?: string;
    /** Whether the heartbeat is old enough for `unlock`: the run likely ended without freeing the lock. */
    stale: boolean;
    /** Whether the run ran on this machine and its process ended: the next update takes the lock over. */
    died: boolean;
}

/** The runs of other machines, from the locks of the targets that they change. */
export function elsewhere(status: Status | null): { target: string; holder: Holder }[] {
    const here = status?.machine.name;
    return (status?.targets ?? []).flatMap(({ target, lock }) => (lock && lock.machine !== here ? [{ target, holder: lock }] : []));
}

/** Whether run `run`, which held the lock of `target`, ended: the lock is free or another run holds
 *  it. A lock that cannot be read says nothing about the run. */
export function ended(status: Status | null, target: string, run: string): boolean {
    const now = status?.targets.find((at) => at.target === target);
    return !!now && now.lock_error === null && now.lock?.run !== run;
}

export const PHASES = ["prepare", "build", "verify", "upload", "router-ready", "switch", "collect"] as const;
export type Phase = (typeof PHASES)[number];

/** `starting` is a run that no process took yet. `failed` is also a run whose process ended before
 *  it finished. */
export type RunState = "starting" | "running" | "ok" | "failed" | "stopped";

export const MARK: Record<RunState, string> = { starting: "◌", running: "◐", ok: "✓", failed: "✗", stopped: "■" };

/** A run as `obc data runs --json` lists it, newest first. */
export interface RunSummary {
    id: string;
    /** The arguments after `obc data` that started it. */
    args: string[];
    started: string;
    state: RunState;
    /** `null` until it ends. */
    wall_ms: number | null;
    bytes_fetched: number;
    bytes_built: number;
}

/** What `obc data runs --json` writes. */
export interface RunList {
    runs: RunSummary[];
}

/** What `obc data runs RUN --json` writes, and `runs RUN --stop`. */
export interface RunView extends RunSummary {
    /** Each phase that it entered, in order. `waiting` says why it waits, as `Holder` does. */
    phases: { phase: Phase; state: RunState; started: string; waiting?: string }[];
    /** Each layer that it bakes. A tiled layer names its leaves `<i>-<j>`. */
    layers: { layer: string; total: number; done: number; leaves_done: string[]; leaves_baking: string[]; started: string | null }[];
    /** The releases that it switched its target to. */
    switched: string[];
    /** Each fetch that it started; `bytes` is `null` while it runs and when it failed. */
    fetches: {
        source: string;
        version: string;
        params: [string, string][];
        /** When it started and ended, in milliseconds after the start of the run. */
        start_ms?: number | null;
        end_ms?: number | null;
        bytes: number | null;
        wall_ms: number | null;
        error: string | null;
    }[];
    /** Each step that it started or kept. */
    steps: RunStep[];
    /** `kept` names the steps whose layers the store keeps for the next update. */
    error: { code: string; message: string; fix: string; kept: string[] } | null;
    /** The last lines of its log. */
    log: string[];
    /** The path of the log on the machine of the run. */
    log_path: string;
    /** The review that a run of `update --plan` wrote; `null` for another run and until the plan is done. */
    review: Review | null;
}

/** A step of a run. `layer` is empty until it finishes; `wall_ms` is `null` while it runs, when it
 *  failed and when it is unchanged. A reused step has the wall time of the run that built it. */
export interface RunStep {
    step: string;
    layer: string;
    reused: boolean;
    unchanged: boolean;
    /** When it started and when it finished or failed, in milliseconds after the start of the run.
     *  An unchanged step does not start. */
    start_ms?: number | null;
    end_ms?: number | null;
    wall_ms: number | null;
    /** User plus system CPU time; `null` as `wall_ms` is. */
    cpu_ms?: number | null;
    peak_rss_bytes: number | null;
    bytes_out: number | null;
    error: string | null;
    /** Its wall time in the newest earlier run that built it. */
    last_wall_ms?: number | null;
}

/** `colour` is the header background, behind white text. `os` is `linux` or `macos`. A size is
 *  `null` where the system does not tell. */
export interface Machine {
    name: string;
    colour: string;
    os: string;
    cores: number;
    memory_bytes: number | null;
    store_free_bytes: number | null;
    /** The load average of the last minute. */
    load: number | null;
    memory_available_bytes: number | null;
}

/** `optional` is a missing thing that no main job needs. */
export type Readiness = "ready" | "missing" | "optional";

/** What `obc data setup --json` writes. It exits 0 also when tools or credentials are missing, so
 *  missing things are output, not an error. It walks the store for `used_bytes`, so it runs only
 *  when the Machine screen opens and on Check again. */
export interface Setup {
    store: { path: string; used_bytes: number; free_bytes: number | null };
    /** What this machine can do, and the reason when it cannot. */
    jobs: { name: string; state: Readiness; reason: string }[];
    /** `detail` is the version found, or the command that installs the tool. */
    tools: { name: string; needed_for: string; state: Readiness; detail: string }[];
    /** Only whether each credential is set; never its value. */
    credentials: CredentialState[];
}

export interface CredentialState {
    name: string;
    needed_for: string;
    state: Readiness;
    /** The arguments of the command that sets it from standard input, such as
     *  `source credential SOURCE`; null for the R2 key, which the page does not set. */
    set: string[] | null;
    /** The values that the command reads, in this order. */
    fields: string[];
    /** The `use` of each source that it serves. */
    uses: string[];
    register: string | null;
    hint: string | null;
}

/** What `obc data source credential SOURCE --json` writes. It never holds a value. */
export interface CredentialSet {
    file: string;
    names: string[];
    sources: string[];
    /** Names that the environment of the page sets: they win over the file. */
    overridden: string[];
}

const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];

export function size(bytes: number): string {
    let unit = 0;
    while (bytes >= 1024 && unit < UNITS.length - 1) {
        bytes /= 1024;
        unit++;
    }
    return `${bytes < 10 && unit > 0 ? bytes.toFixed(1) : Math.round(bytes)} ${UNITS[unit]}`;
}

/** `1 cell`, `2 cells`. */
export const count = (n: number, one: string): string => `${n} ${one}${n === 1 ? "" : "s"}`;

export function free(bytes: number | null): string {
    return bytes === null ? "free space unknown" : `${size(bytes)} free`;
}

const OS: Record<string, string> = { linux: "Linux", macos: "macOS" };

export function hardware(machine: Machine): string {
    const memory = machine.memory_bytes === null ? [] : [`${size(machine.memory_bytes)} RAM`];
    return [OS[machine.os] ?? machine.os, `${machine.cores} cores`, ...memory].join(" · ");
}

/** `YYYY-MM-DDTHH:MM:SSZ` as the local time of day, `09:31`. */
export function clock(time: string): string {
    return new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
}

/** `YYYY-MM-DDTHH:MM:SSZ` as the local day and time, `12 Oct, 09:31`. */
export function when(time: string): string {
    return `${new Date(time).toLocaleDateString([], { day: "numeric", month: "short" })}, ${clock(time)}`;
}

/** How long ago `time` was, coarsely: `40 min`, `5 h`, `12 d`. */
export function age(time: string, now = Date.now()): string {
    const minutes = Math.max(0, Math.round((now - Date.parse(time)) / 60_000));
    if (minutes < 60) return `${minutes} min`;
    return minutes < 48 * 60 ? `${Math.round(minutes / 60)} h` : `${Math.round(minutes / 1440)} d`;
}

/** `2 h 5 min`, `44 min`, `40 s`. */
export function span(ms: number): string {
    const seconds = Math.max(0, Math.round(ms / 1000));
    if (seconds < 60) return `${seconds} s`;
    const minutes = Math.round(seconds / 60);
    return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** The first 4 hex digits of a release id, as a person reads it. */
export function short(id: string): string {
    return id.slice(0, 4);
}

/** What a person calls a run: `update local` of `update local --region freiburg --expect ID`. */
export function title(args: readonly string[]): string {
    if (args[0] === "update" && args.includes("--plan")) return `plan ${args[1]}`;
    return args.filter((arg) => !arg.startsWith("-")).slice(0, 2).join(" ");
}

/** The target that a run changes: `update` and `rollback` name it first. */
export function changes(args: readonly string[]): string | null {
    return ["update", "rollback"].includes(args[0]) && args[1] ? args[1] : null;
}

/** One thing that a prod action needs, checked now, with its fix. */
export interface Check {
    name: string;
    /** Why it fails; null when it passes. */
    problem: string | null;
    /** What to do about the problem, and where the commands run. */
    fix: string | null;
    commands: string[];
    /** The arguments of the command that applies the fix, which the page runs after a confirm. */
    action: string[] | null;
    /** Whether the action waits for it. */
    blocks: boolean;
}

/** What the follower or the tiles Worker runs, and what a deploy of it needs. */
export interface Running {
    url: string;
    commit: string | null;
    /** Why it cannot serve a release of `obc data`; null when it answers. */
    reason: string | null;
    checks: Check[];
    credential: CredentialState;
}

/** What `obc data deploy --json` writes. */
export interface Deployed {
    /** The commit of this checkout: what a deploy puts in place. */
    checkout: string;
    /** What `update prod` and the delete of its old data need. */
    publish: Check[];
    services: Running;
    tiles: Running;
}

/** The first check that fails and that the action waits for. */
export function blocking(checks: Check[]): Check | null {
    return checks.find((check) => check.problem !== null && check.blocks) ?? null;
}

/** What `obc data deploy WHAT --dry-run --json` writes. */
export interface DeployPlan {
    what: "services" | "tiles";
    commit: string;
    text: string;
    commands: string[];
    /** The arguments that start it; the page adds `--yes`. */
    args: string[];
}

/** What `obc data r2 legacy TARGET --json` writes: the keys of the legacy pipelines that the target
 *  does not use, and the digest that a delete expects. */
export interface Legacy {
    target: string;
    folders: Record<string, { key: string; bytes: number }[]>;
    digest: string;
}

/** The prepared source and its region that a note names with `obc data source prepare ID --region R`. */
export function prepareOf(text: string): { id: string; region: string | null } | null {
    const found = /obc data source prepare ([\w-]+)(?: --region (\S+))?/.exec(text);
    return found ? { id: found[1], region: found[2] === "REGION" ? null : (found[2] ?? null) } : null;
}

/** What `obc data clean --json` writes: the plan, or with `--apply` what it removed. */
export interface CleanPlan {
    store: {
        kept: { entry: string; bytes: number; because: string[] }[];
        snapshots: string[];
        objects: [string, number][];
        remove_bytes: number;
        keep_objects: number;
        keep_copies: number;
        keep_bytes: number;
        partial_bytes: number;
        /** The SHA-256 of the archive file and the size of each unpacked copy that goes. */
        unpacked: [string, number][];
    };
}
