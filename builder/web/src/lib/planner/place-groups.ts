/**
 * Groups the places of the map into marks: from level 12 a disc for each group of the highlighted kind, and from level
 * 16 a row of icons, one for each kind, for each group of the other kinds that are on. Two marks join at the zoom where
 * they would first overlap and stay joined below it, so the groups of all zooms form one tree: zooming in only splits
 * marks, and zooming out only joins them.
 */
import { tileColumn, tileRow } from './place-index';
import { categoryIds, type PlaceCategory } from './poi-kinds';

export type TilePlace = { id: number; kind: string; category: PlaceCategory; name?: string; lon: number; lat: number; ele?: number };
/** What the map draws for a group: a disc of one kind, or a row with one icon for each kind of the group. `seat` is the
 * index of the first place of the group in its tree. */
export type Mark = { key: string; lon: number; lat: number; disc: boolean; seat: number; icons: { category: PlaceCategory; places: TilePlace[] }[] };
/** The places of one sort of mark in the order of their seats, the level at which each shows first, and the seat whose
 * group each joins (-1 for none) with the zoom below which it does. A seat comes before the places that join it. */
export type Tree = { disc: boolean; places: TilePlace[]; first: Uint8Array; joins: Int32Array; below: Float64Array };

export const FIRST_LEVEL = 12;
/** The first level of the rows of the quiet kinds. */
export const ROW_LEVEL = 16;
/** The deepest zoom of a fit of the map to the places of a mark. */
export const FIT_LEVEL = 17;
/** The sizes in pixels of a disc of the highlighted kind (`PlaceDisc`), and of a cell and a line of a row: a mark of a
 * quiet kind is 26 px, and a cell leaves 2 px between two. A line holds four cells. */
export const DISC = 30, CELL = 28, LINE = 28, PER_LINE = 4;
/** The count badge of a disc (`PlaceDisc`) is 14 px high, with its left end centred 13 px right of and 13 px above the
 * centre of the disc. Its widths for one digit, two digits and "99+" leave room for a wider font. */
const BADGE = [14, 17, 22];
const PEAKS = new Set(['summit', 'pass']);

/** A circle that a mark covers: its centre in pixels from the point of the mark, and its radius. */
type Circle = [x: number, y: number, r: number];

/** Links the places into the tree of discs, or of rows. */
export function groupPlaces(all: TilePlace[], disc: boolean): Tree {
    const peaks = peakLevels(all), levels = all.map(place => peaks.get(place) ?? FIRST_LEVEL);
    // A group's first place is its seat: the place that shows first, and of those the smallest id. The seat goes only
    // with the whole group, so a group keeps its key and its position at each zoom where it exists.
    const order = all.map((_, index) => index).sort((i, j) => levels[i] - levels[j] || all[i].id - all[j].id);
    const places = order.map(index => all[index]), count = places.length;
    // Positions in pixels of a world 512 px wide at zoom 0, as MapLibre draws it: at zoom z a distance is 2^z as long.
    const x = places.map(place => tileColumn(place.lon, 0) * 512), y = places.map(place => tileRow(place.lat, 0) * 512);
    const joins = new Int32Array(count).fill(-1), below = new Float64Array(count);
    const kinds = places.map(place => 1 << categoryIds.indexOf(place.category)), counts = new Uint32Array(count).fill(1);
    const sizes = new Uint8Array(count).fill(disc ? 0 : 1), shapes = places.map((_, index) => footprint(disc, sizes[index])), reaches = shapes.map(reach);
    // A group's version counts the changes of its footprint, so a pair offered before one is stale.
    const versions = new Uint32Array(count);
    let live = places.map((_, index) => index);

    // One level at a time from level 16, which also joins all that overlap deeper: the groups that a level starts with
    // lie apart one level deeper, so each has few others near it.
    for (let level = ROW_LEVEL; level >= (disc ? FIRST_LEVEL : ROW_LEVEL) && live.length; level--) {
        live = live.filter(index => joins[index] < 0);
        const scale = 2 ** level;
        let widest = 0;
        for (const index of live) widest = Math.max(widest, reaches[index]);
        // Cells in pixels of zoom 0 as wide as two of the widest marks at this level. Two cells that share a number
        // add only places that the overlap turns away.
        const width = 2 * widest / scale, cells = new Map<number, number[]>();
        const cell = (column: number, row: number) => column * 2 ** 26 + row;
        for (const index of live) {
            const key = cell(Math.floor(x[index] / width), Math.floor(y[index] / width));
            if (cells.has(key)) cells.get(key)!.push(index);
            else cells.set(key, [index]);
        }
        /** The groups that can overlap the group at `i` at this level. */
        const near = (i: number, each: (j: number) => void) => {
            const column = Math.floor(x[i] / width), row = Math.floor(y[i] / width), span = Math.ceil((reaches[i] + widest) / scale / width);
            for (let c = column - span; c <= column + span; c++) for (let r = row - span; r <= row + span; r++) {
                for (const j of cells.get(cell(c, r)) ?? []) if (j !== i && joins[j] < 0) each(j);
            }
        };

        // The pairs of groups by the zoom at which they join, the highest first. A group that grew at `cap` exists only
        // below it, so it joins no group above it.
        const queue = new PairQueue();
        const offer = (i: number, j: number, cap: number) => {
            const [a, b] = i < j ? [i, j] : [j, i], dx = x[b] - x[a], dy = y[b] - y[a];
            // Marks that lie apart along an axis at this level overlap at no deeper zoom.
            if (Math.max(Math.abs(dx), Math.abs(dy)) * scale >= reaches[a] + reaches[b]) return;
            const zoom = Math.min(cap, overlap(shapes[a], shapes[b], dx, dy));
            if (zoom > level) queue.push([zoom, a, b, versions[a], versions[b]]);
        };
        for (const i of live) near(i, j => { if (j > i) offer(i, j, Infinity); });
        for (let pair = queue.pop(); pair; pair = queue.pop()) {
            const [zoom, a, b, va, vb] = pair;
            if (joins[a] >= 0 || joins[b] >= 0 || versions[a] !== va || versions[b] !== vb) continue;
            // The seat of `a` comes first, so the group keeps it, and its pairs hold while its footprint stays.
            joins[b] = a;
            below[b] = zoom;
            kinds[a] |= kinds[b];
            counts[a] += counts[b];
            // A row grows with each new kind, and a disc with each digit of its count.
            const size = disc ? Math.min(3, String(counts[a]).length) : bits(kinds[a]);
            if (size === sizes[a]) continue;
            sizes[a] = size;
            shapes[a] = footprint(disc, size);
            reaches[a] = reach(shapes[a]);
            widest = Math.max(widest, reaches[a]);
            versions[a]++;
            near(a, c => offer(a, c, zoom));
        }
    }
    return { disc, places, first: Uint8Array.from(order, index => levels[index]), joins, below };
}

/** The seat of the group that holds the place at index `index` at `zoom`. */
export function seatAt(tree: Tree, index: number, zoom: number): number {
    while (tree.joins[index] >= 0 && tree.below[index] > zoom) index = tree.joins[index];
    return index;
}

/** How many joins are in force at `zoom`: the marks of a tree change only where this changes. */
export const joined = (tree: Tree, zoom: number) => tree.below.reduce((sum, below, index) => sum + +(tree.joins[index] >= 0 && below > zoom), 0);

/** The marks of the tree at `zoom` whose points lie in `[west, south, east, north]`, with the places that show at its
 * level. Rows show from level 16. */
export function marksAt(tree: Tree, zoom: number, [west, south, east, north] = [-180, -90, 180, 90]): Mark[] {
    const level = Math.floor(zoom), groups = new Map<number, TilePlace[]>();
    if (!tree.disc && level < ROW_LEVEL) return [];
    // A seat comes before its places, and a place that shows has a seat that shows.
    for (let index = 0; index < tree.places.length; index++) {
        if (tree.first[index] > level) continue;
        const seat = seatAt(tree, index, zoom), { lon, lat } = tree.places[seat];
        if (lon < west || lon > east || lat < south || lat > north) continue;
        if (groups.has(seat)) groups.get(seat)!.push(tree.places[index]);
        else groups.set(seat, [tree.places[index]]);
    }
    return [...groups].map(([seat, places]) => ({
        key: `${tree.disc ? 'd' : 'r'}${tree.places[seat].id}`, lon: tree.places[seat].lon, lat: tree.places[seat].lat, disc: tree.disc, seat,
        icons: tree.disc ? [{ category: places[0].category, places }] : categoryIds.flatMap(category => {
            const of = places.filter(place => place.category === category);
            return of.length ? [{ category, places: of }] : [];
        }),
    }));
}

/** The icons of the rows whose centre lies under a disc at `zoom` and is clear of it at `highest`, the highest zoom of
 * the map: each as the key of its mark and its index in it. Such an icon cannot be read, so the map does not draw it; it
 * shows again from the zoom where it comes clear. An icon that never comes clear stays, so its places can be reached. */
export function covered(marks: Mark[], zoom: number, highest: number): Set<string> {
    const scale = 512 * 2 ** zoom, at = (mark: Mark) => [tileColumn(mark.lon, 0) * scale, tileRow(mark.lat, 0) * scale];
    // The marks move apart with the zoom; an icon keeps its place in its row.
    const apart = 2 ** (highest - zoom), under = (x: number, y: number) => Math.hypot(x, y) < DISC / 2;
    const discs = marks.filter(mark => mark.disc).map(at), icons = new Set<string>();
    for (const mark of discs.length ? marks : []) {
        if (mark.disc) continue;
        const [x, y] = at(mark);
        footprint(false, mark.icons.length).forEach(([dx, dy], index) => {
            const underOne = (grow: number) => discs.some(([cx, cy]) => under((x - cx) * grow + dx, (y - cy) * grow + dy));
            if (underOne(1) && !underOne(apart)) icons.add(`${mark.key}/${index}`);
        });
    }
    return icons;
}

/** What a click on the places of one button does at a level: open the place, list the places, or zoom to them. */
export function opens(places: TilePlace[], level: number): 'place' | 'list' | 'zoom' {
    return places.length === 1 ? 'place' : places.length <= 8 || level >= FIT_LEVEL ? 'list' : 'zoom';
}

/** The circles that a mark covers: a disc with the two ends of the badge of a count of `size` digits, or one circle for
 * each of the `size` icons of a row, in lines of four, the block and a shorter last line centred on the point. */
function footprint(disc: boolean, size: number): Circle[] {
    if (disc) return size ? [[0, 0, DISC / 2], [13, -13, 7], [BADGE[size - 1] - 1, -13, 7]] : [[0, 0, DISC / 2]];
    const lines = Math.ceil(size / PER_LINE);
    return Array.from({ length: size }, (_, index): Circle => {
        const line = Math.floor(index / PER_LINE), across = Math.min(PER_LINE, size - line * PER_LINE);
        return [(index % PER_LINE - (across - 1) / 2) * CELL, (line - (lines - 1) / 2) * LINE, CELL / 2];
    });
}

/** The number of set bits. */
const bits = (value: number): number => value && (value & 1) + bits(value >>> 1);

/** How far a mark reaches from its point along either axis, in pixels. */
const reach = (shape: Circle[]) => Math.max(...shape.map(([x, y, r]) => Math.max(Math.abs(x), Math.abs(y)) + r));

/** The highest zoom at which the circles of two marks overlap, where the second lies `dx`, `dy` from the first at zoom 0. */
function overlap(first: Circle[], second: Circle[], dx: number, dy: number): number {
    let highest = -Infinity;
    const far = dx * dx + dy * dy;
    for (const [ax, ay, ar] of first) for (const [bx, by, br] of second) {
        // At zoom z, with s = 2^z, the centres lie |d s + o| apart: the circles overlap while s lies between the roots
        // of |d|² s² + 2 (d·o) s + |o|² - r² = 0.
        const ox = bx - ax, oy = by - ay, along = dx * ox + dy * oy, rest = ox * ox + oy * oy - (ar + br) ** 2;
        if (!far) {
            if (rest < 0) return Infinity;
            continue;
        }
        const root = along * along - far * rest, scale = (Math.sqrt(root) - along) / far;
        if (root >= 0 && scale > 0) highest = Math.max(highest, Math.log2(scale));
    }
    return highest;
}

/** A pair of groups: the zoom below which they join, their seats in order, and their versions. */
type Pair = [zoom: number, a: number, b: number, va: number, vb: number];

/** A binary heap of pairs: the highest zoom first, and of equal zooms the first seats, so the tree depends on the places alone. */
class PairQueue {
    private items: Pair[] = [];
    private before = (p: Pair, q: Pair) => p[0] > q[0] || (p[0] === q[0] && (p[1] < q[1] || (p[1] === q[1] && p[2] < q[2])));

    push(pair: Pair) {
        const items = this.items;
        let index = items.push(pair) - 1;
        while (index > 0) {
            const parent = (index - 1) >> 1;
            if (!this.before(pair, items[parent])) break;
            items[index] = items[parent];
            index = parent;
        }
        items[index] = pair;
    }

    pop(): Pair | undefined {
        const items = this.items, top = items[0], last = items.pop();
        if (!items.length || !last) return top;
        let index = 0;
        for (;;) {
            const left = 2 * index + 1, right = left + 1;
            let next = left < items.length && this.before(items[left], last) ? left : -1;
            if (right < items.length && this.before(items[right], next < 0 ? last : items[left])) next = right;
            if (next < 0) break;
            items[index] = items[next];
            index = next;
        }
        items[index] = last;
        return top;
    }
}

/**
 * The first level of each summit and pass: the lowest level z below 16 at which it is the highest of its kind in its
 * tile of zoom z + 1, else 16. Other places show from level 12. No height ranks lowest; a tie goes to the smaller id.
 */
function peakLevels(all: TilePlace[]): Map<TilePlace, number> {
    const peaks = all.filter(place => PEAKS.has(place.kind)).sort((a, b) => a.id - b.id);
    const first = new Map(peaks.map(place => [place, 16]));
    for (let z = FIRST_LEVEL; z < 16; z++) {
        const highest = new Map<string, TilePlace>();
        for (const place of peaks) {
            const square = `${place.kind}/${Math.floor(tileColumn(place.lon, z + 1))}/${Math.floor(tileRow(place.lat, z + 1))}`;
            const best = highest.get(square);
            // Peaks come sorted by id, so a tie keeps the place already found.
            if (!best || (place.ele ?? -Infinity) > (best.ele ?? -Infinity)) highest.set(square, place);
        }
        for (const place of highest.values()) first.set(place, Math.min(first.get(place)!, z));
    }
    return first;
}
