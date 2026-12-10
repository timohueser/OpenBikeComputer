// What Releases says of a release that a target keeps, and when production gets the release of
// this computer. No state is stored for it: the rules read what the targets serve.
import { cardsOf, CONTENTS, TERRAIN } from "./contents";
import { ROAD_DATA } from "./screens";
import { count, list, short, size, type PublishReview, type Summary, type Target } from "./shapes";

/** `2026-12-01` as `1 Dec 2026`, or as `1 Dec` without the year. Another version stays as it is. */
export function day(version: string, year = true): string {
    const date = new Date(`${version}T00:00:00Z`);
    if (!/^\d{4}-\d\d-\d\d$/.test(version) || Number.isNaN(date.getTime())) return version;
    return date.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: year ? "numeric" : undefined, timeZone: "UTC" });
}

/** The countries of the ISO codes `codes` by name: `AT` is Austria. */
export function countries(codes: string[]): string {
    const names = new Intl.DisplayNames(["en"], { type: "region" });
    return list(codes.map((code) => names.of(code) ?? code));
}

/** `YYYY-MM-DDTHH:MM:SSZ` as the local day, `4 Dec`. */
export function date(time: string): string {
    return new Date(time).toLocaleDateString([], { day: "numeric", month: "short" });
}

/** The day of the road data that `summary` reads, and the older day that TrailView reads when it
 *  lags: a bake that keeps TrailView keeps the road data that it read. */
export function roadDays(summary: Summary): { road: string | null; trailview: string | null } {
    const reads = summary.reads.filter((read) => read.source === ROAD_DATA);
    const road = reads.map((read) => read.version).sort().at(-1) ?? null;
    const lagging = reads.filter((read) => read.version !== road && read.layers.some((layer) => layer.includes("trailview")));
    return { road, trailview: lagging.map((read) => read.version).sort()[0] ?? null };
}

/** `road data 1 Dec 2026, TrailView 1 Nov`; `null` without road data. */
export function roadText(summary: Summary): string | null {
    const { road, trailview } = roadDays(summary);
    return road ? `road data ${day(road)}${trailview ? `, TrailView ${day(trailview, false)}` : ""}` : null;
}

/** `Europe · 8 contents · road data 1 Dec 2026`. */
export function contentsText(summary: Summary): string {
    return [summary.area, count(cardsOf(summary.parts).length, "content"), roadText(summary)].filter(Boolean).join(" · ");
}

/** A short line of `summary`: its area when it is not `area`, and its road data. */
export function brief(summary: Summary, area: string | null): string {
    const parts = [summary.area === area ? null : summary.area, roadText(summary)].filter(Boolean);
    return parts.length ? parts.join(" · ") : summary.area;
}

/** The release of this computer that production can get: one that production neither serves nor
 *  keeps for roll back. A release that production rolled back from is not offered again: a fixed
 *  release is a new bake. */
export function offered(local: Target | undefined, prod: Target | undefined): string | null {
    const id = local?.release?.serving.id;
    const kept = [prod?.release?.serving.id, prod?.release?.rollback?.id];
    return id && prod && !kept.includes(id) ? id : null;
}

/** Whether `target` rolled back: it keeps for roll back a release made after the one it serves. */
export function rolledBack(target: Target): boolean {
    return !!target.serving && !!target.rollback && target.rollback.time > target.serving.time;
}

/** The content that a person knows `layer` by, such as `Planner map` for `planner/basemap`; `null`
 *  for a layer that only the apps read, such as the catalogue. */
export function contentOf(layer: string): string | null {
    const [scope, name] = layer.split("/");
    const title = (id: string) => CONTENTS.find((content) => content.id === id)?.title ?? null;
    if (scope === "device") return title("device");
    if (name === "basemap" || name === "places") return title("map");
    if (name === "terrain") return TERRAIN.title;
    return CONTENTS.find((content) => content.layers.includes(name))?.title ?? null;
}

const titles = (layers: string[]) => [...new Set(layers.flatMap((layer) => contentOf(layer) ?? []))];

/** What riders get from a publish, as sentences: the area, the countries that they gain, the
 *  contents that change and the road data day. `all` is every layer of the release, for the
 *  contents that stay. The countries that they lose are a warning of their own. */
export function riders(review: PublishReview, all: string[]): string[] {
    const { from, to } = review.area;
    const lines = [from === null ? `${to}: production serves nothing yet.` : from !== to ? `${to} in place of ${from}.` : null];
    if (review.countries.gained.length) lines.push(`They gain ${countries(review.countries.gained)}.`);
    const changed = titles(review.layers.map((layer) => layer.layer));
    const road = review.sources.find((source) => source.source === ROAD_DATA)?.to.at(-1);
    const verb = (titles: string[], one: string, more: string) => `${list(titles)} ${titles.length === 1 ? one : more}`;
    if (changed.length) lines.push(`${verb(changed, "changes", "change")}${road ? `, with the road data of ${day(road)}` : ""}.`);
    const same = titles(all).filter((title) => !changed.includes(title));
    if (same.length) lines.push(`${verb(same, "does", "do")} not change.`);
    return lines.filter((line): line is string => !!line);
}

/** The facts of the review of a publish, as label and text; `tone` marks what needs care. */
export function facts(review: PublishReview): { label: string; text: string; tone: "ready" | "stale" | "missing" | null }[] {
    const [release, serving] = [short(review.release), review.serving ? short(review.serving) : null];
    const formats = review.layers.flatMap(({ layer, format }) => (format ? [`${layer} (${format.from} → ${format.to})`] : []));
    const { rollback, collects } = review.after;
    return [
        { label: "Upload", text: `${size(review.upload.bytes)} in ${review.upload.keys.toLocaleString("en")} files. Files that did not change stay in the bucket.`, tone: null },
        { label: "Bakes", text: `nothing: it copies ${release} as this computer serves it.`, tone: null },
        formats.length
            ? { label: "Formats", text: `${list(formats)} change format: apps that read the old one keep what they have until they update.`, tone: "stale" }
            : { label: "Formats", text: serving ? `no change: every app that reads ${serving} reads ${release}` : "no change", tone: "ready" },
        review.services.length
            ? { label: "Server programs", text: review.services.join(" "), tone: "missing" }
            : { label: "Server programs", text: `the planner server and the tiles Worker can serve ${release}`, tone: "ready" },
        { label: "The way back", text: rollback ? `${short(rollback)} is kept for roll back: Roll back returns to it within a minute.` : "none: production serves nothing before it.", tone: null },
        { label: "Deleted", text: collects ? `${short(collects.release)}, the oldest kept release.` : "nothing.", tone: null },
    ];
}
