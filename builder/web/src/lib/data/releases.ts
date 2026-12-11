// What Releases says of a release that a target keeps, and when production gets the release of
// this computer. No state is stored for it: the rules read what the targets serve.
import { cardOf, cardsOf, CONTENTS, titleOf } from "./contents";
import { ROAD_DATA } from "./screens";
import { changes, count, list, short, size, type Layer, type PublishReview, type ReleaseSummary, type RunSummary, type Target } from "./shapes";

/** `2026-12-01` as `1 Dec 2026`, as `1 Dec` without the year, or as `1 December 2026` with the
 *  long month. Another version stays as it is. */
export function day(version: string, year = true, month: "short" | "long" = "short"): string {
    const date = new Date(`${version}T00:00:00Z`);
    if (!/^\d{4}-\d\d-\d\d$/.test(version) || Number.isNaN(date.getTime())) return version;
    return date.toLocaleDateString("en-GB", { day: "numeric", month, year: year ? "numeric" : undefined, timeZone: "UTC" });
}

/** The countries of the ISO codes `codes` by name: `AT` is Austria. */
export function countries(codes: string[]): string {
    const names = new Intl.DisplayNames(["en"], { type: "region" });
    return list(codes.map((code) => names.of(code) ?? code));
}

/** `YYYY-MM-DDTHH:MM:SSZ` as the local day, `4 Dec`. */
export function date(time: string): string {
    return new Date(time).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** The day of the road data that `summary` reads, and the older day that TrailView reads when it
 *  lags: a bake that keeps TrailView keeps the road data that it read. */
export function roadDays(summary: ReleaseSummary): { road: string | null; trailview: string | null } {
    const reads = summary.reads.filter((read) => read.source === ROAD_DATA);
    const road = reads.map((read) => read.version).sort().at(-1) ?? null;
    const lagging = reads.filter((read) => read.version !== road && read.layers.some((layer) => layer.includes("trailview")));
    return { road, trailview: lagging.map((read) => read.version).sort()[0] ?? null };
}

/** `layers` of a release with `reads`, judged against the road data day `road` of a plan: a layer
 *  that reads the roads of another day is stale, and the refresh rule of the road data judges no
 *  layer, nor a layer that follows one that it alone made stale. With `""` the update picks the
 *  day, and the judgement of the overview stands. */
export function againstRoads(layers: Layer[], reads: ReleaseSummary["reads"], road: string): Layer[] {
    if (!road) return layers;
    const settled = new Set<string>();
    const judge = (layer: Layer): Layer => {
        const { cause } = layer;
        const aged = cause?.kind === "source" && cause.source === ROAD_DATA;
        const follows = cause?.kind === "input" && settled.has(cause.name ?? "");
        const own: Layer = aged || follows ? { ...layer, state: "ok", cause: null, text: null } : layer;
        const read = reads.find((at) => at.source === ROAD_DATA && at.layers.includes(layer.layer))?.version;
        if (!read || read === road || own.state === "off" || own.cause?.kind === "version") {
            if (own !== layer) settled.add(layer.layer);
            return own;
        }
        const stale = { kind: "source" as const, source: ROAD_DATA, from: read, to: road };
        return { ...own, state: "stale", cause: stale, text: `its roads are of ${day(read, false, "long")}` };
    };
    let judged = layers.map(judge);
    for (let size = 0; size !== settled.size; ) {
        size = settled.size;
        judged = layers.map(judge);
    }
    return judged;
}

/** `road data 1 Dec 2026, TrailView 1 Nov`; `null` without road data. */
export function roadText(summary: ReleaseSummary): string | null {
    const { road, trailview } = roadDays(summary);
    return road ? `road data ${day(road)}${trailview ? `, TrailView ${day(trailview, false)}` : ""}` : null;
}

/** `Europe · 8 contents · road data 1 Dec 2026`. */
export function contentsText(summary: ReleaseSummary): string {
    return [summary.area, heldText(summary)].join(" · ");
}

/** `8 contents · road data 1 Dec 2026`. */
export function heldText(summary: ReleaseSummary): string {
    return [count(cardsOf(summary.parts).length, "content"), roadText(summary)].filter(Boolean).join(" · ");
}

/** A short line of `summary`: its area when it is not `area`, and its road data. */
export function brief(summary: ReleaseSummary, area: string | null): string {
    const parts = [summary.area === area ? null : summary.area, roadText(summary)].filter(Boolean);
    return parts.length ? parts.join(" · ") : summary.area;
}

/** The release of this computer that production can get: one that production neither serves nor
 *  keeps for roll back, or the one that it serves while a pointer of it drifted, which a publish
 *  writes again. A release that production rolled back from is not offered again: a fixed release
 *  is a new bake. */
export function offered(local: Target | undefined, prod: Target | undefined): string | null {
    const id = local?.release?.serving.id;
    if (!id || !prod) return null;
    if (prod.release?.serving.id === id) return prod.drift.length ? id : null;
    return prod.release?.rollback?.id === id ? null : id;
}

/** Whether `target` rolled back: the newest run of this machine that changed it is a roll back, and
 *  it keeps for roll back a release made after the one that it serves. Without such a run, the
 *  times decide. */
export function rolledBack(target: Target, runs: RunSummary[] = []): boolean {
    const last = runs.find((run) => run.state === "ok" && changes(run.args) === target.target);
    const older = !!target.serving && !!target.rollback && target.rollback.time > target.serving.time;
    return older && (!last || last.args[0] === "rollback");
}

/** The content that a person knows `layer` by, such as `Planner map` for `planner/basemap`; `null`
 *  for a layer that only the apps read, such as the catalogue. */
export function contentOf(layer: string): string | null {
    const id = cardOf(layer);
    return id && titleOf(id);
}

const titles = (layers: string[]) => [...new Set(layers.flatMap((layer) => contentOf(layer) ?? []))];
const verb = (titles: string[], one: string, more: string) => `${list(titles)} ${titles.length === 1 ? one : more}`;

/** What riders get from a publish of `release`: the area, what they gain, the contents that change
 *  with the road data day, the older roads of TrailView, and the contents that stay; and, as a
 *  warning of its own, what they lose. */
export function riders(review: PublishReview, release: ReleaseSummary | null): { gets: string[]; loses: string[] } {
    const { from, to } = review.area;
    const moved = (change: string) => titles(review.layers.filter((layer) => layer.change === change).map((layer) => layer.layer));
    const [added, changed, gone] = [moved("new"), moved("changed"), moved("gone")];
    const gets = [from === null ? `${to}: production serves nothing yet.` : from !== to ? `${to} in place of ${from}.` : null];
    const gained = [...(review.countries.gained.length ? [countries(review.countries.gained)] : []), ...(from === null ? [] : added)];
    if (gained.length) gets.push(`They gain ${list(gained)}.`);
    const road = review.sources.find((source) => source.source === ROAD_DATA)?.to.at(-1);
    if (changed.length) gets.push(`${verb(changed, "changes", "change")}${road ? `, with the road data of ${day(road)}` : ""}.`);
    const trailview = release && roadDays(release).trailview;
    if (trailview) gets.push(`TrailView keeps the roads of ${day(trailview, false)}.`);
    const layers = release?.reads.flatMap((read) => read.layers) ?? [];
    const kept = trailview ? CONTENTS.find((content) => content.id === "trailview")?.title : null;
    const same = titles(layers).filter((title) => !changed.includes(title) && !added.includes(title) && title !== kept);
    if (same.length) gets.push(`${verb(same, "does", "do")} not change.`);
    const lost = [...(review.countries.lost.length ? [countries(review.countries.lost)] : []), ...gone];
    return { gets: gets.filter((line): line is string => !!line), loses: lost.length ? [`They lose ${list(lost)}.`] : [] };
}

/** The facts of the review of a publish, as label and text; `tone` marks what needs care. */
export function facts(review: PublishReview): { label: string; text: string; tone: "ready" | "stale" | "missing" | null }[] {
    const [release, serving] = [short(review.release), review.serving ? short(review.serving) : null];
    const formats = review.layers.flatMap(({ layer, format }) => (format ? [`${contentOf(layer) ?? layer} (${format.from} → ${format.to})`] : []));
    const { rollback, collects } = review.after;
    return [
        { label: "Upload", text: `${size(review.upload.bytes)} in ${review.upload.keys.toLocaleString("en")} files. Files that did not change stay in the bucket.`, tone: null },
        { label: "Bakes", text: `nothing: it copies ${release} as this computer serves it.`, tone: null },
        formats.length
            ? { label: "Formats", text: `${verb(formats, "changes", "change")} format: apps that read the old one keep what they have until they update.`, tone: "stale" }
            : { label: "Formats", text: serving ? `no change: every app that reads ${serving} reads ${release}` : "no change", tone: "ready" },
        review.services.length
            ? { label: "Server programs", text: review.services.join(" "), tone: "missing" }
            : { label: "Server programs", text: `the planner server and the tiles Worker can serve ${release}`, tone: "ready" },
        { label: "The way back", text: rollback ? `${short(rollback)} is kept for roll back: Roll back returns to it within a minute.` : "none: production serves nothing before it.", tone: null },
        { label: "Deleted", text: collects ? `${short(collects.release)}, the oldest kept release.` : "nothing.", tone: null },
    ];
}
