// What a bake contains, as a person names it. A card switches the optional layers of
// `obc data update` that only make sense together. The bake adds what a card reads, such as the
// terrain; `shownBy` names the cards that show it, without which it has no reader.
import type { Layer } from "./shapes";
import { referenceOf, type Need, type RegionSource, type RegionSources } from "./sources";

export interface Content {
    id: string;
    title: string;
    about: string;
    layers: string[];
    /** The reference that it reads, such as `forest`. A `required` reference needs a version, and a
     *  national model in the area when it has models; the others fall back to coarser data, `without`. */
    reference?: { source: string; required: boolean; without: string };
    /** The cards that show it; it can be on only while one of them is. */
    shownBy?: string[];
    /** Whether it reads the terrain, which a national model makes finer where it covers the area. */
    terrain?: boolean;
}

/** The terrain that the cards with `terrain` read: a national model where one is prepared, else
 *  Copernicus 30 m. */
export const TERRAIN: Content = {
    id: "terrain",
    title: "Terrain",
    about: "",
    layers: [],
    reference: { source: "terrain", required: false, without: "Copernicus 30 m" },
};

export const CONTENTS: Content[] = [
    {
        id: "device",
        title: "Bike computer maps",
        about: "Map, terrain, landmarks and peaks",
        layers: ["device"],
        terrain: true,
    },
    { id: "map", title: "Planner map", about: "Base map, terrain shading and places", layers: ["map"], terrain: true },
    { id: "routing", title: "Routing", about: "Routes for each bike profile", layers: ["routing"] },
    { id: "search", title: "Search", about: "Places and addresses by name", layers: ["search"] },
    {
        id: "trailview",
        title: "TrailView",
        about: "3D ground, roads, water and colour",
        layers: ["trailview-features", "trailview-rules", "trailview-ground", "trailview-colour"],
        terrain: true,
        reference: { source: "colour", required: true, without: "no colour" },
    },
    {
        id: "trailview-canopy",
        title: "TrailView forest",
        about: "Tree height and leaf type",
        layers: ["trailview-canopy"],
        reference: { source: "forest", required: true, without: "no trees" },
        shownBy: ["trailview"],
    },
    {
        id: "snow",
        title: "Snow",
        about: "Typical snow cover through the year",
        layers: ["snow"],
        reference: { source: "snow", required: true, without: "no snow" },
        shownBy: ["map", "trailview"],
    },
    {
        id: "climate",
        title: "Climate",
        about: "Monthly temperature and rain",
        layers: ["climate"],
        reference: { source: "climate", required: true, without: "no climate" },
        shownBy: ["map"],
    },
];

/** The title of card `id`, also of the terrain. */
export const titleOf = (id: string): string => [...CONTENTS, TERRAIN].find((content) => content.id === id)?.title ?? id;

/** Why `content` cannot be on with the cards `on`, or `null`: none of the cards that show it is on. */
export function unshown(content: Content, on: string[]): string | null {
    if (!content.shownBy || content.shownBy.some((id) => on.includes(id))) return null;
    return `Shows in ${named(content.shownBy, true, "disjunction")}: switch it on first.`;
}

/** The cards that `content` shows. */
export const shows = (content: Content): string[] => CONTENTS.filter((other) => other.shownBy?.includes(content.id)).map((other) => other.id);

/** `on` with `id` switched, and without the cards that no card that stays on shows. */
export function toggled(on: string[], id: string, checked: boolean): string[] {
    const shown = (ids: string[]) => ids.filter((at) => !unshown(CONTENTS.find((content) => content.id === at)!, ids));
    let next = checked ? [...on, id] : on.filter((at) => at !== id);
    // A card that goes can leave a card that only it showed: drop until nothing more goes.
    for (let kept = shown(next); kept.length < next.length; kept = shown(next)) next = kept;
    return next;
}

const NEEDS: Need[] = ["held", "download", "prepare", "unknown"];

export interface Needs {
    /** The sources whose credential this machine lacks, of those that the area still needs. */
    credentials: string[];
    /** The reference of the card in the area. */
    reference: RegionSource | null;
    /** The national models of the reference that meet the area. */
    models: RegionSource[];
    /** The most that a bake of the area still needs for the layers of the card; `null` when the
     *  answer lists none of them. */
    need: Need | null;
    /** Whether the card can bake here. */
    ready: boolean;
}

/** What `content` needs in the area of `region`, as `obc data sources --region|--box` says it.
 *  A bake reads the versions of the archive. */
export function needs(content: Content, region: RegionSources): Needs {
    const id = content.reference?.source;
    const reference = region.sources.find((source) => source.source === id) ?? null;
    const prefix = referenceOf(id ?? "")?.models?.prefix;
    const models = prefix ? region.sources.filter((source) => source.for_region.read_by === id && source.source.startsWith(prefix)) : [];
    const layers = region.layers.filter((layer) => cardOf(layer.layer) === content.id);
    const need = NEEDS.filter((at) => layers.some((layer) => layer.need === at)).at(-1) ?? null;
    const reads = new Set(layers.flatMap((layer) => layer.sources));
    const read = region.sources.filter((source) => source === reference || reads.has(source.source) || (!!id && source.for_region.read_by === id));
    const credentials = read.filter((source) => source.credential_missing && source.for_region.need !== "held").map((source) => source.source);
    const covered = (!!models.length || !prefix) && !!reference?.for_region.version;
    return {
        credentials,
        reference,
        models,
        need,
        ready: !credentials.length && (!content.reference?.required || covered),
    };
}

/** The cards that read `source` in `region`, or read the prepared source that reads it; the
 *  terrain stands for the cards that read it. */
export function contentsOf(region: RegionSources, source: RegionSource): string[] {
    const by = source.for_region.read_by ?? source.source;
    const cards = new Set(region.layers.filter((layer) => layer.sources.includes(by)).map((layer) => cardOf(layer.layer)));
    return CONTENTS.filter((content) => cards.has(content.id) || (content.terrain && cards.has(TERRAIN.id))).map((content) => content.id);
}

/** The `--add` and `--remove` flags that switch on exactly the layers of the cards in `on`. */
export function layerFlags(on: string[]): [string, string][] {
    return CONTENTS.flatMap((content) => content.layers.map((layer): [string, string] => [on.includes(content.id) ? "--add" : "--remove", layer]));
}

/** The cards of a release with the contents `on`: the planner makes the terrain with any of its
 *  parts. */
export const withTerrain = (on: string[]): string[] => [...(on.some((id) => id !== "device") ? [TERRAIN.id] : []), ...on];

/** The cards that a refresh of the road data of the contents `on` keeps as baked: TrailView and the
 *  terrain are baked once. */
export const refreshKeeps = (on: string[]): string[] => [TERRAIN.id, "trailview", "trailview-canopy"].filter((id) => withTerrain(on).includes(id));

/** The card of an output layer, such as `map` for `planner/basemap`; `null` for a layer that only
 *  the apps read, such as the catalogue. */
export function cardOf(layer: string): string | null {
    const [scope, name] = layer.split("/");
    if (scope === "device") return "device";
    if (name === "basemap" || name === "places") return "map";
    if (name === TERRAIN.id) return TERRAIN.id;
    return CONTENTS.find((content) => content.layers.includes(name))?.id ?? null;
}

/** Cards `ids` in the middle of a sentence, `the bike computer maps, routing and TrailView`, or
 *  without the article as a label, `bike computer maps`. */
export function named(ids: string[], article = true, type: Intl.ListFormatType = "conjunction"): string {
    const name = (id: string) => {
        const title = titleOf(id);
        if (title.startsWith("TrailView")) return title;
        return `${article && /map|terrain/i.test(title) ? "the " : ""}${title.toLowerCase()}`;
    };
    return new Intl.ListFormat("en-GB", { type }).format(ids.map(name));
}

/** The layers of `layers` that `--keep` names for the kept cards `keep` that are on. */
export function keptLayers(keep: string[], on: string[], layers: Layer[]): string[] {
    const kept = (id: string | null) => !!id && keep.includes(id) && withTerrain(on).includes(id);
    return layers.filter((layer) => layer.state !== "off" && kept(cardOf(layer.layer))).map((layer) => layer.layer);
}

/** How a card stands against a release: whether a layer of it is stale, why, and whether `--keep`
 *  holds each cause back. */
export interface Judged {
    stale: boolean;
    text: string;
    keepable: boolean;
}

/** How card `id` stands against the release of `layers` while the cards `keep` stay as baked;
 *  `null` when the release lacks it. `--keep` holds another source version, a revision, and an
 *  input of other options or a source, or of a layer that does not bake: one that is not stale, or
 *  one of a kept card that keep holds. It holds no new format, no layer that the release lacks, and
 *  no layer that follows a layer that bakes, such as an operator layer. */
export function judged(id: string, layers: Layer[], keep: string[] = [], seen: string[] = [id]): Judged | null {
    const own = layers.filter((layer) => layer.state !== "off" && cardOf(layer.layer) === id);
    if (!own.length) return null;
    const stale = own.filter((layer) => layer.state === "stale");
    const holds = ({ cause }: Layer): boolean => {
        if (cause?.kind === "source") return true;
        if (cause?.kind === "version") return cause.field === "revision" && cause.from != null;
        if (cause?.kind !== "input" || !cause.name) return false;
        if (cause.name === "options" || !cause.name.includes("/")) return true;
        const read = layers.find((layer) => layer.layer === cause.name);
        const card = cardOf(cause.name);
        if (!read || !card) return false;
        if (read.state !== "stale" || seen.includes(card)) return true;
        return keep.includes(card) && !!judged(card, layers, keep, [...seen, card])?.keepable;
    };
    // A layer that follows another of the card says nothing new.
    const why = stale.filter(({ cause }) => cause?.kind !== "input");
    const text = [...new Set((why.length ? why : stale).flatMap((layer) => layer.text ?? []))].join("; ");
    return { stale: !!stale.length, text, keepable: !!stale.length && stale.every(holds) };
}

/** The cards whose layers are all in `layers`, as the `--add` flags of a run name them. */
export function cardsOf(layers: string[]): string[] {
    return CONTENTS.filter((content) => content.layers.length && content.layers.every((layer) => layers.includes(layer))).map((content) => content.id);
}
