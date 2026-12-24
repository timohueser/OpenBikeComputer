/** The address of the page of a signed route, the Explore state that leads back to it, the description it shows, and the
 * names of the parts of its trail. */
import type { Bounds } from '../../lib/planner/config';
import { coversCell } from '../../lib/planner/map-data';
import type { Box } from '../../lib/planner/route-catalog';
import { decodeCoordinates } from '../../lib/planner/route-answer';
import { longTrailId, type CatalogRecord, type TrailPart } from '../../lib/planner/signed-routes';
import { ROUTES } from '../../lib/routes';
import type { Query } from './search';

/** `#/signed/<cell>/<id>` with the first cell of the record that the release covers: `cells` can name a cell outside the
 * grid, which has no file. Undefined when the release covers none. */
export function signedHref(record: Pick<CatalogRecord, 'id' | 'cells'>, areas: Bounds[]): string | undefined {
    const cell = record.cells.find(cell => coversCell(areas, cell));
    return cell && `${ROUTES.signed}/${cell}/${record.id}`;
}

/** The cell, its zoom and its box, and the record id of the address `<cell>/<id>` of the page; undefined for another form. */
export function readAddress(address: string): { cell: string; zoom: number; box: Box; id: number } | undefined {
    const match = /^((\d{1,2})-(\d+)-(\d+))\/(-?\d+)$/.exec(address);
    if (!match) return undefined;
    const [zoom, x, y] = [2, 3, 4].map(i => Number(match[i])), n = 2 ** zoom;
    if (x >= n || y >= n) return undefined;
    const latitude = (row: number) => Math.atan(Math.sinh(Math.PI * (1 - 2 * row / n))) * 180 / Math.PI;
    return { cell: match[1], zoom, box: [x / n * 360 - 180, latitude(y + 1), (x + 1) / n * 360 - 180, latitude(y)], id: Number(match[5]) };
}

/** The levels of a signed network, by rank. */
export const LEVELS = ['', 'Local', 'Regional', 'National', 'International'];
const KINDS: Record<CatalogRecord['kind'], string> = { hiking: 'hiking route', foot: 'hiking route', bicycle: 'cycling route', mtb: 'mountain bike route' };

/** "National hiking route", or "Hiking route" with no network level. */
export const kindName = (record: Pick<CatalogRecord, 'kind' | 'rank' | 'made'>) => record.made ? 'Generated from marked hiking trails'
    : LEVELS[record.rank] ? `${LEVELS[record.rank]} ${KINDS[record.kind]}` : KINDS[record.kind].replace(/^./, first => first.toUpperCase());

/** The bike of the kind of a record. */
export const bikeOf = (record: Pick<CatalogRecord, 'kind'>): Query['activity'] => record.kind === 'mtb' ? 'mtb' : record.kind === 'bicycle' ? 'touring' : 'hiking';

/** Explore decides the tab and the card from the route id. */
export function exploreAt(record: CatalogRecord): { view?: Box; show: number; activity: Query['activity'] } {
    const points = decodeCoordinates(record.line_udeg ?? []);
    const lons = points.map(point => point[0]), lats = points.map(point => point[1]);
    const view: Box | undefined = points.length ? [Math.min(...lons), Math.min(...lats), Math.max(...lons), Math.max(...lats)] : undefined;
    return { ...view ? { view } : {}, show: record.id, activity: bikeOf(record) };
}

/** Words that name a part of a route, in the languages of the catalog. */
const STAGE_WORDS = new Set(['etappe', 'stage', 'étape', 'etape', 'tappa', 'section', 'abschnitt', 'teil', 'part', 'day', 'tag', 'variante', 'variant']);
const TOKEN = /[^\s\-–—»>/:,;.!?()&+'’]+/gu;
const LETTERS = /[\p{L}\p{M}]+/gu;
/** A dash, an arrow or » between two words, or a hyphen from a small letter to a capital letter. */
const DASH = /\s-\s|[–—»]|->|(?<=\p{Ll})-(?=\p{Lu})/u;

/**
 * The OSM description of a record when it says something that the record does not: at least 3 new words and no list of
 * places. A word is a run of letters with no digit and no underscore; it is new when the name, the ref or the operator of
 * the record or of its long route does not hold it, and it is no stage word. A list of places has a dash between two words
 * and no new word of more than 3 letters that starts with a small letter.
 */
export function shownDescription(record: CatalogRecord, recordOf: (id: number) => CatalogRecord | undefined): string | undefined {
    const text = record.description;
    if (!text) return undefined;
    const longId = record.trail ?? record.parent, long = longId === undefined ? undefined : recordOf(longId);
    const own = new Set([record, long].flatMap(source => [source?.name, source?.ref, source?.operator])
        .flatMap(field => field?.toLowerCase().match(LETTERS) ?? []));
    const fresh = (text.match(TOKEN) ?? []).map(token => token.replace(/^"+|"+$/g, ''))
        .filter(token => /\p{L}/u.test(token) && !/[\d_]/.test(token))
        .filter(token => !own.has(token.toLowerCase()) && !STAGE_WORDS.has(token.toLowerCase()));
    const places = DASH.test(text) && !fresh.some(token => token.length > 3 && /^\p{Ll}/u.test(token));
    return fresh.length >= 3 && !places ? text : undefined;
}

/**
 * The place of a stage or a section in its long route, "Stage 2 of 5" or "Section 3", that long route, and the trail that
 * its name opens. The long route is `trail ?? parent`, but a stage whose `trail` has fewer than two stages is named in
 * `parent`, the complete long route that holds it (`byParent`). The card and the page of the route use this one rule, so
 * they need no far file. `parent` and `trail` can name two long routes: the number is of the one named.
 */
export function stagePart(record: CatalogRecord, recordOf: (id: number) => CatalogRecord | undefined) {
    const inner = record.trail === undefined ? undefined : recordOf(record.trail);
    const byParent = record.parent !== undefined && record.trail !== undefined && record.trail !== record.parent
        && (inner?.stage_count ?? inner?.stages?.length ?? 0) < 2;
    const longId = byParent ? record.parent : record.trail ?? record.parent, long = longId === undefined ? undefined : recordOf(longId);
    const number = record.trail !== undefined && !byParent ? record.trail_stage : record.stage, of = long?.stage_count ?? long?.stages?.length;
    const part: string | false = record.section !== undefined ? `Section ${record.section}` : number === undefined ? false : of ? `Stage ${number} of ${of}` : `Stage ${number}`;
    return { part, long, byParent, trailId: byParent ? record.parent : longTrailId(record, recordOf) };
}

/** The `id` of a record of a second source is −10¹² or lower. */
const SOURCE_ID = -1e12;

/** A trail's line comes from its available parts, which can have a different source from the trail itself. */
export function osmCredit({ id, parts }: Pick<CatalogRecord, 'id' | 'parts'>): string {
    if (parts?.some(part => !part.missing && part.id > SOURCE_ID)) return 'Stage data and routing from OpenStreetMap';
    if (id > SOURCE_ID) return parts ? 'Trail listing and routing data from OpenStreetMap' : 'Route from OpenStreetMap';
    return 'Routing data from OpenStreetMap';
}

/** The number of a section in its cut line: a section has it in its id, −(relation × 100 + section), above `SOURCE_ID`. */
export const partSection = (part: Pick<TrailPart, 'id'>) => part.id < 0 && part.id > SOURCE_ID ? -part.id % 100 : undefined;

/** The name of a part of a trail: "Stage 8 · Section 2", "Section 2", "Stage 8", else `name`. */
export function partLabel(stage?: number, section?: number, name?: string): string | false {
    const words = [stage !== undefined && `Stage ${stage}`, section !== undefined && `Section ${section}`].filter(Boolean);
    return words.join(' · ') || name || false;
}

/** The count of the `count` stages of a trail that the catalog holds: `count` less the stage numbers that only parts not in
 * the catalog have, or 0 when it holds no part. A number can have two parts, or none when one part stands for several stages. */
export function heldStages(parts: TrailPart[], count: number): number {
    const held = new Set(parts.filter(part => !part.missing).map(part => part.stage));
    const lacking = new Set(parts.filter(part => part.missing && part.stage !== undefined && !held.has(part.stage)).map(part => part.stage));
    return held.size ? count - lacking.size : 0;
}

/** "N stages", or "K of N stages" when the catalog holds K of the N stages of `parts`, or "N stages, none listed" when it
 * holds none; nothing under two stages. */
export function stageCount(count: number | undefined, parts?: TrailPart[]): string | false {
    if (count === undefined || count < 2) return false;
    const held = parts && heldStages(parts, count);
    if (held === 0) return `${count} stages, none listed`;
    return held !== undefined && held < count ? `${held} of ${count} stages` : `${count} stages`;
}
