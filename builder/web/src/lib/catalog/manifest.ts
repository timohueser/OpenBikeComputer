// The cell catalog root: one schema, the skins, the named regions, and the pins on
// the per-band cell indices. Normative in `obcc-catalog.md`, produced by
// `obc-pack catalog` / `obc-bake`.
//
// This takes a *string* because a document is read whole and parsed as one JSON
// value: a failure rejects all of it rather than leaving a half-populated catalog
// on screen. The root pins each satellite by `bytes` + `sha256`, and this parser
// also checks that the root is internally consistent before any satellite is
// fetched — a band with no cell index, a skin missing a feature type, a region
// whose `bytes_by_band` does not add up. Each would price a selection wrongly, and
// pricing is the one thing the builder promises to get right before a download.
//
// The checks below are the spec's MUSTs, not a taste for strictness. Every
// consumer-side rejection has a `fail()` here with its reason in the message.

import { parseArtifactPin, type ArtifactPin } from "./articles";
import { GRID_ORIGIN, MAX_CELL_LOG2, MIN_CELL_LOG2, WORLD_SIDE } from "../core/grid";
import {
    arr,
    bool,
    oneOf,
    CatalogFormatError,
    fail,
    int,
    intMap,
    json,
    KEBAB,
    obj,
    optionalStr,
    PATH_ID,
    DATE,
    realDate,
    SHA256,
    str,
} from "./parse";

export { CatalogFormatError };

/** The envelope version this client implements. Checked before any other field. */
export const CATALOG_SCHEMA_VERSION = 4;

/** Which physical file of a volume set a band's content assembles into. */
export type BandRole = "core" | "coarse" | "geometry";

/** A non-geometry OBCM section a band may carry. */
export type BandSection = "nav" | "poi";

export interface GridConstants {
    origin_udeg: number;
    world_side_udeg: number;
}

export interface LodEntry {
    index: number;
    /** Meters-per-pixel upper bound; `null` for the `+inf` coarsest level. */
    max_mpp: number | null;
    band: string;
}

export interface BandEntry {
    id: string;
    /** `log2(S)` in µdeg. */
    cell_log2: number;
    lods: number[];
    sections: BandSection[];
    role: BandRole;
}

export interface StyleAssignment {
    id: number;
    feature_type: string;
}

export interface RoutingEntry {
    min_component_edges: number;
    profiles: string[];
}

export interface SchemaEntry {
    id: string;
    sha256: string;
    name: string;
    description: string;
    obcm_version: number;
    grid: GridConstants;
    lods: LodEntry[];
    bands: BandEntry[];
    styles: StyleAssignment[];
    routing: RoutingEntry;
    chunk_size: number;
}

export const LINE_STYLES = ["solid", "dashed", "ticked"] as const;
export type LineStyle = (typeof LINE_STYLES)[number];
export function isLineStyle(value: unknown): value is LineStyle {
    return LINE_STYLES.includes(value as LineStyle);
}

export interface SkinStyle {
    feature_type: string;
    color: number;
    weight: number;
    z_index: number;
    priority: number;
    /** How the line is stroked. `ticked` is the cableway mark: a solid stroke with regular
     *  perpendicular ticks, told apart by shape rather than by colour alone. */
    line_style: LineStyle;
    /** OBCM style-record flag bit 4: the weight is the on-screen stroke in device
     *  pixels, off the renderer's zoom width ramp. */
    fixed_width: boolean;
    /** OBCM style-record flag bit 5: part of the suppressible terrain layer. */
    terrain_layer: boolean;
    color2: number | null;
}

export interface SkinPreview {
    bytes: number;
    sha256: string;
}

export interface SkinEntry {
    id: string;
    name: string;
    description: string;
    version: number;
    marker_color: number;
    styles: SkinStyle[];
    /** A digest-pinned canonical rendering, or null for older/generic catalogs. */
    preview: SkinPreview | null;
}

/** A region's simplified outline: rings of `[lat, lon]` integer microdegrees.
 *  **Presentation only** — it MUST NOT be used to compute a cell set (that is
 *  stored), to price a selection, or as a packer input bbox. */
export interface Boundary {
    tolerance_udeg: number;
    rings: [number, number][][];
}

export interface RegionEntry {
    id: string;
    article_bytes: number;
    /** This region's terrain selection, priced; `null` for a catalog with no
     *  terrain block. */
    terrain: RegionTerrain | null;
    name: string;
    parent: string | null;
    boundary: Boundary;
    /** Total bytes of every cell in this region's set, across all bands. */
    bytes: number;
    /** Those bytes per band — the per-file split a volume set needs. */
    bytes_by_band: Record<string, number>;
    cell_count: Record<string, number>;
    partial_cell_count_by_band: Record<string, number>;
    cells_bytes: number;
    cells_sha256: string;
}

export interface CellIndexRef {
    band: string;
    cell_log2: number;
    /** Downloadable OBCM artifacts in the satellite. */
    cell_count: number;
    /** Canonical zero-byte cells represented by compact ranges. */
    known_empty_count: number;
    bytes: number;
    sha256: string;
}

/** A region's terrain price. Deliberately **not** part of `bytes` /
 *  `bytes_by_band`: a rider may take the map without the raster, so the two
 *  prices are separate numbers and a consumer MUST present them separately. */
export interface RegionTerrain {
    cell_count: number;
    known_empty_count: number;
    bytes: number;
}

/** The root's `terrain` block: a **second artifact class with its own revision
 *  track**, not a band and not covered by the OBCM lockstep.
 *
 *  Absent is complete and valid — everything degrades to "no elevation is known
 *  here". A consumer MUST NOT synthesize elevation from any other source. */
export interface TerrainEntry {
    dataset_id: string;
    /** Opaque: compared for equality, never parsed. */
    dataset_version: string;
    /** `log2(P)` of the sample lattice, µdeg. */
    posting_log2: number;
    /** `log2(S)` of the terrain cell, µdeg. Independent of any band's. */
    cell_log2: number;
    /** The source dataset's required credit, verbatim. Taking it from here rather
     *  than hard-coding it is a MUST, so a dataset change carries its own notice
     *  with it. */
    attribution: string;
    /** The finer reference models the raster's crest lifts come from. Empty when
     *  no published cell used one. The licence obligation covers each entry
     *  exactly as it covers `attribution`, so a consumer that shows the one shows
     *  all of them. */
    references: ReferenceEntry[];
    cell_index: TerrainIndexRef;
}

/** One reference elevation model a terrain cell's crest heights came from. */
export interface ReferenceEntry {
    key: string;
    product: string;
    attribution: string;
    licence: string;
}

/** The root's pin on the single terrain index. */
export interface TerrainIndexRef {
    cell_count: number;
    known_empty_count: number;
    bytes: number;
    sha256: string;
}

/** What the cells derive from, and the licence the published store — a
 *  derivative database — is offered under. A consumer that describes the map data
 *  takes these strings from here rather than hard-coding them, the same rule the
 *  terrain attribution sets. */
export interface SourceEntry {
    dataset_id: string;
    attribution: string;
    license: string;
    license_url: string;
}

/** One extract the store was baked from, with its snapshot date. */
export interface ExtractEntry {
    extract_id: string;
    snapshot: string;
}

export interface Catalog {
    schema_version: number;
    /** `null` only for older catalogs; every current producer writes it. */
    source: SourceEntry | null;
    /** The extracts of every cell and known-empty run, named once. */
    extracts: ExtractEntry[];
    schema: SchemaEntry;
    skins: SkinEntry[];
    regions: RegionEntry[];
    cell_index: CellIndexRef[];
    /** `null` for a catalog that publishes no raster. */
    terrain: TerrainEntry | null;
    /** The detached article index, or `null`. */
    articles: ArtifactPin | null;
}

const ROLES: readonly BandRole[] = ["core", "coarse", "geometry"];
const SECTIONS: readonly BandSection[] = ["nav", "poi"];

const U8 = 255;
const U16 = 65_535;
const U32 = 4_294_967_295;

function parseGrid(v: unknown, where: string): GridConstants {
    const o = obj(v, where);
    const grid = {
        origin_udeg: int(o, "origin_udeg", where, GRID_ORIGIN, GRID_ORIGIN),
        world_side_udeg: int(o, "world_side_udeg", where, WORLD_SIDE, WORLD_SIDE),
    };
    // The spec restates the grid constants so no consumer hard-codes them — but
    // this one does, in `grid.ts`, because every cell id in the document was
    // minted with them. A catalog stating anything else is not a catalog whose ids
    // this client can turn into squares, so it is refused.
    return grid;
}

function parseBands(v: unknown, where: string, lodCount: number): BandEntry[] {
    const raw = arr(v, where);
    if (raw.length === 0) fail(`${where}: a cell store needs at least one band`);
    const ids = new Set<string>();
    const lodOwner = new Map<number, string>();
    const sectionOwner = new Map<BandSection, string>();
    const bands = raw.map((entry, k) => {
        const at = `${where}[${k}]`;
        const o = obj(entry, at);
        const id = str(o, "id", at, KEBAB);
        if (ids.has(id)) fail(`${at}: band ${JSON.stringify(id)} is listed twice`);
        ids.add(id);
        const cellLog2 = int(o, "cell_log2", at, MIN_CELL_LOG2, MAX_CELL_LOG2);

        const lods = arr(o.lods, `${at}.lods`).map((l, n) => {
            if (typeof l !== "number" || !Number.isInteger(l) || l < 0 || l >= lodCount) {
                fail(`${at}.lods[${n}]: not a LOD of a ${lodCount}-level ladder`);
            }
            return l as number;
        });
        for (const lod of lods) {
            // The partition rule, first half: a LOD in two bands would be written
            // into the assembly twice.
            const other = lodOwner.get(lod);
            if (other) fail(`${at}: LOD ${lod} is in both band "${other}" and band "${id}"`);
            lodOwner.set(lod, id);
        }

        const sections = arr(o.sections, `${at}.sections`).map((s, n) => {
            if (typeof s !== "string" || !SECTIONS.includes(s as BandSection)) {
                fail(`${at}.sections[${n}]: expected "nav" or "poi"`);
            }
            return s as BandSection;
        });
        for (const section of sections) {
            const other = sectionOwner.get(section);
            if (other) fail(`${at}: the ${section} section is in both band "${other}" and band "${id}"`);
            sectionOwner.set(section, id);
        }

        const role = str(o, "role", at);
        if (!ROLES.includes(role as BandRole)) fail(`${at}: unknown role ${JSON.stringify(role)}`);
        return { id, cell_log2: cellLog2, lods, sections, role: role as BandRole };
    });

    for (let lod = 0; lod < lodCount; lod++) {
        // …and the second half: a LOD in no band is a map that is blank at that
        // zoom, which is not a thing to discover on a mountain.
        if (!lodOwner.has(lod)) fail(`${where}: LOD ${lod} is in no band`);
    }
    for (const section of SECTIONS) {
        if (!sectionOwner.has(section)) fail(`${where}: the ${section} section is in no band`);
    }

    // The roles, which decide which physical file each band's bytes land in.
    const cores = bands.filter((b) => b.role === "core");
    if (cores.length !== 1) fail(`${where}: exactly one band must have role "core", found ${cores.length}`);
    const core = cores[0];
    if (core.lods.length) {
        fail(
            `${where}: the core band "${core.id}" carries LOD(s) ${core.lods.join(", ")} — geometry belongs in a ` +
                "splittable shard, never in the one file a volume set cannot split",
        );
    }
    if (!core.sections.includes("nav") || !core.sections.includes("poi")) {
        fail(`${where}: the core band "${core.id}" must carry both the nav and POI sections`);
    }
    if (bands.filter((b) => b.role === "coarse").length > 1) {
        fail(`${where}: at most one band may have role "coarse"`);
    }
    for (const b of bands) {
        if (b.role === "core") continue;
        if (!b.lods.length) fail(`${where}: band "${b.id}" (role ${b.role}) carries no LOD`);
        if (b.sections.length) fail(`${where}: band "${b.id}" (role ${b.role}) carries a section; only the core may`);
    }
    return bands;
}

function parseSchema(v: unknown, where: string): SchemaEntry {
    const o = obj(v, where);
    const lodsRaw = arr(o.lods, `${where}.lods`);
    if (lodsRaw.length === 0) fail(`${where}.lods: the ladder is empty`);
    const bands = parseBands(o.bands, `${where}.bands`, lodsRaw.length);
    const bandById = new Map(bands.map((b) => [b.id, b]));

    const lods = lodsRaw.map((entry, k) => {
        const at = `${where}.lods[${k}]`;
        const e = obj(entry, at);
        // Coarsest first, and the ladder is dense: index k at position k. The
        // band table is keyed by these indices, so a gap or a reorder would make
        // "LOD 3" mean two different rungs in one document.
        const index = int(e, "index", at, k, k);
        // Absent and `null` both mean the `+inf` coarsest level: the JSON schema
        // does not require the key, and a parser stricter than the schema refuses
        // documents the generator is entitled to write.
        const maxMpp = e.max_mpp === undefined ? null : e.max_mpp;
        if (maxMpp !== null && (typeof maxMpp !== "number" || !Number.isFinite(maxMpp))) {
            fail(`${at}: max_mpp must be a number or null`);
        }
        const band = str(e, "band", at, KEBAB);
        const owner = bandById.get(band);
        if (!owner) fail(`${at}: band ${JSON.stringify(band)} is not in schema.bands`);
        if (!owner.lods.includes(index)) {
            fail(`${at}: band "${band}" does not list LOD ${index} — the ladder and the band table disagree`);
        }
        return { index, max_mpp: (maxMpp as number | null) ?? null, band };
    });

    const styleIds = new Set<number>();
    const featureTypes = new Set<string>();
    const stylesRaw = arr(o.styles, `${where}.styles`);
    if (stylesRaw.length === 0) fail(`${where}.styles: a schema assigns at least one style id`);
    const styles = stylesRaw.map((entry, k) => {
        const at = `${where}.styles[${k}]`;
        const e = obj(entry, at);
        const id = int(e, "id", at, 1, U8);
        const featureType = str(e, "feature_type", at);
        if (styleIds.has(id)) fail(`${at}: style id ${id} is assigned twice`);
        if (featureTypes.has(featureType)) fail(`${at}: feature type ${JSON.stringify(featureType)} appears twice`);
        styleIds.add(id);
        featureTypes.add(featureType);
        return { id, feature_type: featureType };
    });

    const routingAt = `${where}.routing`;
    const routingRaw = obj(o.routing, routingAt);
    const routing: RoutingEntry = {
        min_component_edges: int(routingRaw, "min_component_edges", routingAt, 0),
        profiles: arr(routingRaw.profiles, `${routingAt}.profiles`).map((p, k) => {
            if (typeof p !== "string" || !p.length) fail(`${routingAt}.profiles[${k}]: must be a non-empty string`);
            return p as string;
        }),
    };

    return {
        id: str(o, "id", where, KEBAB),
        sha256: str(o, "sha256", where, SHA256),
        name: str(o, "name", where),
        description: str(o, "description", where),
        obcm_version: int(o, "obcm_version", where, 0, U8),
        grid: parseGrid(o.grid, `${where}.grid`),
        lods,
        bands,
        styles,
        routing,
        chunk_size: int(o, "chunk_size", where, 0),
    };
}

function parseSkins(v: unknown, where: string, schema: SchemaEntry): SkinEntry[] {
    const raw = arr(v, where);
    if (raw.length === 0) fail(`${where}: a catalog offers at least one skin`);
    const seen = new Set<string>();
    const schemaTypes = new Set(schema.styles.map((s) => s.feature_type));
    return raw.map((entry, k) => {
        const at = `${where}[${k}]`;
        const o = obj(entry, at);
        const id = str(o, "id", at, KEBAB);
        if (seen.has(id)) fail(`${at}: two skins share the id ${JSON.stringify(id)}`);
        seen.add(id);

        const covered = new Set<string>();
        const styles = arr(o.styles, `${at}.styles`).map((s, n) => {
            const sat = `${at}.styles[${n}]`;
            const e = obj(s, sat);
            const featureType = str(e, "feature_type", sat);
            // A skin naming a feature type the schema lacks is a stale skin
            // claiming a layer that no longer exists.
            if (!schemaTypes.has(featureType)) {
                fail(`${sat}: feature type ${JSON.stringify(featureType)} is not in schema.styles`);
            }
            if (covered.has(featureType)) fail(`${sat}: feature type ${JSON.stringify(featureType)} is styled twice`);
            covered.add(featureType);
            const color2 = e.color2;
            if (color2 !== null && color2 !== undefined) int(e, "color2", sat, 0, U16);
            return {
                feature_type: featureType,
                color: int(e, "color", sat, 0, U16),
                weight: int(e, "weight", sat, 0, U8),
                z_index: int(e, "z_index", sat, -128, 127),
                priority: int(e, "priority", sat, 1, 4),
                line_style: oneOf(e, "line_style", sat, LINE_STYLES),
            // The two flag bits are absent in a catalog published before they existed,
            // and absent means clear.
                fixed_width: e.fixed_width === undefined ? false : bool(e, "fixed_width", sat),
                terrain_layer: e.terrain_layer === undefined ? false : bool(e, "terrain_layer", sat),
                color2: (color2 as number | null | undefined) ?? null,
            };
        });
        // …and a skin that misses one would ship a map with an invisible layer.
        if (covered.size !== schemaTypes.size) {
            const missing = [...schemaTypes].filter((t) => !covered.has(t));
            fail(`${at}: skin "${id}" styles nothing for ${missing.join(", ")}`);
        }

        // Sorted by id. Enforced for the same reason the cell index's ordering is:
        // a document whose order is stated and not kept is a document a consumer
        // cannot binary-search or diff.
        if (k > 0 && id <= str(obj(raw[k - 1], at), "id", at)) {
            fail(`${at}: skins must be sorted by id`);
        }

        const skin: SkinEntry = {
            id,
            name: str(o, "name", at),
            description: str(o, "description", at),
            version: int(o, "version", at, 0),
            marker_color: int(o, "marker_color", at, 0, U16),
            styles,
            preview:
                o.preview === undefined
                    ? null
                    : (() => {
                          const pat = `${at}.preview`;
                          const p = obj(o.preview, pat);
                          return { bytes: int(p, "bytes", pat, 0), sha256: str(p, "sha256", pat, SHA256) };
                      })(),
        };
        return skin;
    });
}

function parseBoundary(v: unknown, where: string): Boundary {
    const o = obj(v, where);
    const rings = arr(o.rings, `${where}.rings`);
    if (rings.length === 0) fail(`${where}.rings: an outline has at least one ring`);
    return {
        tolerance_udeg: int(o, "tolerance_udeg", where, 0),
        rings: rings.map((ring, r) => {
            const at = `${where}.rings[${r}]`;
            const points = arr(ring, at);
            if (points.length < 4) fail(`${at}: a closed ring needs at least four points`);
            const out = points.map((p, n) => {
                const pair = arr(p, `${at}[${n}]`);
                if (pair.length !== 2 || !pair.every((c) => typeof c === "number" && Number.isInteger(c))) {
                    fail(`${at}[${n}]: expected [lat, lon] integer microdegrees`);
                }
                return [pair[0], pair[1]] as [number, number];
            });
            const first = out[0];
            const last = out[out.length - 1];
            if (first[0] !== last[0] || first[1] !== last[1]) fail(`${at}: the ring is not closed`);
            return out;
        }),
    };
}

function parseRegions(v: unknown, where: string, bandIds: Set<string>, hasArticles: boolean): RegionEntry[] {
    const raw = arr(v, where);
    const seen = new Set<string>();
    const regions = raw.map((entry, k) => {
        const at = `${where}[${k}]`;
        const o = obj(entry, at);
        const id = str(o, "id", at, PATH_ID);
        if (seen.has(id)) fail(`${at}: two regions share the id ${JSON.stringify(id)}`);
        // As for the skins: the order is part of the document.
        if (k > 0 && id <= str(obj(raw[k - 1], at), "id", at)) {
            fail(`${at}: regions must be sorted by id`);
        }
        seen.add(id);

        const bytesByBand = intMap(o.bytes_by_band, `${at}.bytes_by_band`);
        const cellCount = intMap(o.cell_count, `${at}.cell_count`);
        const partialByBand = intMap(o.partial_cell_count_by_band, `${at}.partial_cell_count_by_band`);
        for (const band of [
            ...Object.keys(bytesByBand),
            ...Object.keys(cellCount),
            ...Object.keys(partialByBand),
        ]) {
            if (!bandIds.has(band)) fail(`${at}: band ${JSON.stringify(band)} is not in schema.bands`);
        }
        const articleBytes = hasArticles || o.article_bytes != null ? int(o, "article_bytes", at, 0) : 0;
        const bytes = int(o, "bytes", at, 0);
        const summed = Object.values(bytesByBand).reduce((a, b) => a + b, 0);
        // The split is what makes pricing per *file* rather than merely per set, so
        // a split that does not add up is a price that is wrong for at least one
        // file — and the core file's price is a hard ceiling.
        if (summed !== bytes) {
            fail(`${at}: bytes_by_band sums to ${summed}, but bytes is ${bytes}`);
        }
        for (const [band, count] of Object.entries(partialByBand)) {
            const bandCells = Object.hasOwn(cellCount, band) ? cellCount[band] : 0;
            if (count > bandCells) {
                fail(`${at}: partial_cell_count_by_band.${band} ${count} exceeds that band's ${bandCells} cells`);
            }
        }
        // Optional, because a terrain-less catalog is complete — but its bytes are
        // separate from `bytes` on purpose, so nothing here folds them into the sum
        // checked above.
        const terrain: RegionTerrain | null =
            o.terrain === undefined || o.terrain === null
                ? null
                : (() => {
                      const tat = `${at}.terrain`;
                      const t = obj(o.terrain, tat);
                      return {
                          cell_count: int(t, "cell_count", tat, 0, U32),
                          known_empty_count: int(t, "known_empty_count", tat, 0, U32),
                          bytes: int(t, "bytes", tat, 0),
                      };
                  })();

        return {
            id,
            terrain,
            name: str(o, "name", at),
            parent: optionalStr(o, "parent", at, PATH_ID),
            boundary: parseBoundary(o.boundary, `${at}.boundary`),
            bytes,
            bytes_by_band: bytesByBand,
            article_bytes: articleBytes,
            cell_count: cellCount,
            partial_cell_count_by_band: partialByBand,
            cells_bytes: int(o, "cells_bytes", at, 0),
            cells_sha256: str(o, "cells_sha256", at, SHA256),
        };
    });
    for (const region of regions) {
        // The generator sets `parent` to the nearest *published* enclosing
        // region, so a dangling one is a bakery bug, and a picker that drew it
        // would offer a breadcrumb to nowhere.
        if (region.parent && !seen.has(region.parent)) {
            fail(`${where}: region "${region.id}" names a parent "${region.parent}" that is not in the catalog`);
        }
    }
    return regions;
}

function parseCellIndexRefs(v: unknown, where: string, bands: BandEntry[]): CellIndexRef[] {
    const raw = arr(v, where);
    const byId = new Map(bands.map((b) => [b.id, b]));
    const seen = new Set<string>();
    const refs = raw.map((entry, k) => {
        const at = `${where}[${k}]`;
        const o = obj(entry, at);
        const band = str(o, "band", at, KEBAB);
        const owner = byId.get(band);
        if (!owner) fail(`${at}: band ${JSON.stringify(band)} is not in schema.bands`);
        if (seen.has(band)) fail(`${at}: band ${JSON.stringify(band)} has two cell indices`);
        seen.add(band);
        const cellLog2 = int(o, "cell_log2", at, MIN_CELL_LOG2, MAX_CELL_LOG2);
        if (cellLog2 !== owner.cell_log2) {
            fail(`${at}: cell_log2 ${cellLog2} disagrees with band "${band}"'s ${owner.cell_log2}`);
        }
        return {
            band,
            cell_log2: cellLog2,
            cell_count: int(o, "cell_count", at, 0, U32),
            known_empty_count: int(o, "known_empty_count", at, 0, U32),
            bytes: int(o, "bytes", at, 0),
            sha256: str(o, "sha256", at, SHA256),
        };
    });
    for (const band of bands) {
        // A band with no index is a band whose cells cannot be priced or
        // fetched — the assembly would be missing a whole LOD range or the nav
        // graph, so there is nothing partial to salvage here.
        if (!seen.has(band.id)) fail(`${where}: band "${band.id}" has no cell index`);
    }
    for (let k = 1; k < refs.length; k++) {
        if (refs[k].cell_log2 > refs[k - 1].cell_log2) {
            fail(`${where}: entries must be sorted by cell_log2 descending`);
        }
    }
    return refs;
}

/**
 * The terrain block, or `null`.
 *
 * The whole block is optional; every field inside it is required when it is
 * present. That asymmetry is the right one: a catalog without terrain says "no
 * elevation is known here", while a catalog with half a terrain block says
 * nothing a consumer can act on.
 */
function parseTerrain(v: unknown, where: string): TerrainEntry | null {
    if (v === undefined || v === null) return null;
    const o = obj(v, where);
    const refAt = `${where}.cell_index`;
    const ref = obj(o.cell_index, refAt);
    // A producer MUST NOT publish an empty attribution, and a consumer that
    // displays terrain MUST take the string from here. An empty one would ship
    // derived Copernicus raster with no credit at all, which is a licence problem
    // rather than a cosmetic one.
    const attribution = str(o, "attribution", where);
    if (!attribution.trim()) fail(`${where}.attribution: a terrain block credits its source (§13.5)`);
    return {
        dataset_id: str(o, "dataset_id", where, KEBAB),
        dataset_version: str(o, "dataset_version", where),
        // The format's ranges, checked here so a shard can never be planned at a
        // pairing the format does not admit.
        posting_log2: int(o, "posting_log2", where, 4, 16),
        cell_log2: int(o, "cell_log2", where, MIN_CELL_LOG2, MAX_CELL_LOG2),
        attribution,
        references: parseReferences(o.references, `${where}.references`),
        cell_index: {
            cell_count: int(ref, "cell_count", refAt, 0, U32),
            known_empty_count: int(ref, "known_empty_count", refAt, 0, U32),
            bytes: int(ref, "bytes", refAt, 0),
            sha256: str(ref, "sha256", refAt, SHA256),
        },
    };
}

/**
 * The reference list: the finer models a crest height came from, or none.
 *
 * Absent is normal — most maps have no reference coverage at all. Present and
 * broken is not tolerated: every field carries a licence obligation, and an entry
 * a consumer cannot display is a credit nobody sees.
 */
function parseReferences(v: unknown, where: string): ReferenceEntry[] {
    if (v === undefined || v === null) return [];
    return arr(v, where).map((entry, n) => {
        const at = `${where}[${n}]`;
        const o = obj(entry, at);
        const reference: ReferenceEntry = {
            key: str(o, "key", at, KEBAB),
            product: str(o, "product", at),
            attribution: str(o, "attribution", at),
            licence: str(o, "licence", at),
        };
        for (const key of ["product", "attribution", "licence"] as const) {
            if (!reference[key].trim()) fail(`${at}.${key}: a listed reference must be creditable (§13.5)`);
        }
        return reference;
    });
}

/**
 * The source block, or `null`.
 *
 * The block is required of every current producer; absence is tolerated only
 * because catalogs published before the field existed are still live. When it is
 * present, every field is required and non-empty — a half-stated licence
 * declaration is worse than none, because it reads as authoritative.
 */
function parseSource(v: unknown, where: string): SourceEntry | null {
    if (v === undefined || v === null) return null;
    const o = obj(v, where);
    const entry: SourceEntry = {
        dataset_id: str(o, "dataset_id", where, KEBAB),
        attribution: str(o, "attribution", where),
        license: str(o, "license", where),
        license_url: str(o, "license_url", where),
    };
    for (const key of ["attribution", "license", "license_url"] as const) {
        if (!entry[key].trim()) fail(`${where}.${key}: must be non-empty when the block is present (§3.1)`);
    }
    return entry;
}

/** The store's extracts: non-empty, sorted by id then snapshot, no pair twice (§3.2). */
function parseExtracts(v: unknown, where: string): ExtractEntry[] {
    const extracts = arr(v, where).map((entry, n) => {
        const at = `${where}[${n}]`;
        const o = obj(entry, at);
        const snapshot = str(o, "snapshot", at, DATE);
        realDate(snapshot, `${at}.snapshot`);
        return { extract_id: str(o, "extract_id", at, PATH_ID), snapshot };
    });
    if (!extracts.length) fail(`${where}: a store is baked from at least one extract`);
    for (let n = 1; n < extracts.length; n++) {
        const [a, b] = [extracts[n - 1], extracts[n]];
        if (b.extract_id < a.extract_id || (b.extract_id === a.extract_id && b.snapshot <= a.snapshot)) {
            fail(`${where}: not sorted by extract_id and snapshot, or a pair appears twice`);
        }
    }
    return extracts;
}

/** Parse the current catalog root, or throw. */
export function parseRoot(body: string): Catalog {
    const root = obj(json(body, "catalog"), "catalog");

    // Before any other field: a document from another envelope may spell
    // everything below differently, so nothing else is worth reading.
    // Version 3 has no `extracts`, and the `url` and `sources` of its entries are not read.
    const version = root.schema_version;
    if (version !== CATALOG_SCHEMA_VERSION && version !== 3) {
        fail(
            `schema_version ${JSON.stringify(version)} is not supported ` +
                `(this client reads 3 and ${CATALOG_SCHEMA_VERSION})`,
        );
    }
    const schema = parseSchema(root.schema, "catalog.schema");
    const bandIds = new Set(schema.bands.map((b) => b.id));
    const terrain = parseTerrain(root.terrain, "catalog.terrain");
    return {
        schema_version: version,
        source: parseSource(root.source, "catalog.source"),
        extracts: version === 3 ? [] : parseExtracts(root.extracts, "catalog.extracts"),
        schema,
        skins: parseSkins(root.skins, "catalog.skins", schema),
        regions: parseRegions(root.regions, "catalog.regions", bandIds, root.articles != null),
        cell_index: parseCellIndexRefs(root.cell_index, "catalog.cell_index", schema.bands),
        terrain,
        articles: root.articles == null ? null : parseArtifactPin(root.articles, "catalog.articles"),
    };
}

/** The band with this id, or `undefined`. */
export function band(catalog: Catalog, id: string): BandEntry | undefined {
    return catalog.schema.bands.find((b) => b.id === id);
}

/** The one band whose bytes become the core file — the file with the ceiling.
 *  Guaranteed to exist: the parser rejects a schema without exactly one. */
export function coreBand(catalog: Catalog): BandEntry {
    return catalog.schema.bands.find((b) => b.role === "core")!;
}

/** The region with this id, or `undefined`. */
export function region(catalog: Catalog, id: string): RegionEntry | undefined {
    return catalog.regions.find((r) => r.id === id);
}

/** The root's pin on a band's cell index. */
export function cellIndexRef(catalog: Catalog, bandId: string): CellIndexRef | undefined {
    return catalog.cell_index.find((r) => r.band === bandId);
}
