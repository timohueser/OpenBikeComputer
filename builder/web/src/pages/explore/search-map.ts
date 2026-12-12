/** The map of the day-hike search: which car parks, lifts and places it marks, the start point and its reach, the pin and
 * the place click, the box of an open row, and the start point from the browser. */
import type { Feature, FeatureCollection } from 'geojson';
import type * as maplibregl from 'maplibre-gl';
import { kmPerDegree, type Coordinate } from '../../lib/planner/geo';
import type { FactsPlace } from '../../lib/planner/signed-routes';
import { formatHeight } from '../../lib/settings/format';
import { ICON_PATHS } from '../../lib/ui/Icon.svelte';
import { driveOf, point, type Query, type Row, type Wish } from './search';
import { liftAt, parkAt, placeName, shortDistance } from './words';

type Place = (id: string) => FactsPlace | undefined;

/** How a marker shows: `pin` for the pinned start and a "Passes" place, `hot` on the row under the pointer or open,
 * `quiet` for a car park or lift that a row uses and a place of a wished kind that a row passes. */
export type Level = 'quiet' | 'hot' | 'pin';

/** The car park or lift of the cheapest way of a row: none for a walk from the start point. With no start point, the one
 * that the row names in "Getting there". */
function usedBy(row: Row, place: Place): string | undefined {
    const way = row.ways[0];
    switch (way.kind) {
        case 'car': return way.park;
        case 'pin': return way.place;
        case 'lift': case 'valley': return way.lift;
        case 'any': return row.shape === 'liftDown' || row.shape === 'liftUp' ? row.facts?.lift_ends?.[0] : parkAt(row.facts, place) ?? liftAt(row.facts);
        default: return undefined;
    }
}

/** The marked places and their levels. A place has the highest level that a rule gives it. */
export function markers(rows: Row[], query: Query, hot: Row | undefined, place: Place): Map<string, Level> {
    const levels = new Map<string, Level>(), wished = new Set<string>(Object.keys(query.wishes));
    const set = (id: string | undefined, level: Level) => {
        if (id && place(id)) levels.set(id, level);
    };
    for (const row of rows) {
        set(usedBy(row, place), 'quiet');
        for (const [id] of row.facts?.places ?? []) if (wished.has(place(id)?.kind ?? '')) set(id, 'quiet');
    }
    if (hot) {
        set(usedBy(hot, place), 'hot');
        for (const [id] of hot.facts?.places ?? []) set(id, 'hot');
    }
    for (const wish of Object.keys(query.wishes)) if (wish.startsWith('via:')) set(wish.slice(4), 'pin');
    set(query.pin, 'pin');
    return levels;
}

function label(at: FactsPlace) {
    if (at.kind === 'peak' && at.ele_m !== undefined) return `${placeName(at)} ${formatHeight(at.ele_m)}`;
    if (at.kind === 'parking' && !at.name && at.size) return at.size === 'large' ? 'Large car park' : 'Small car park';
    return placeName(at);
}

/** The ring of the points `km` from `centre`. */
function ring([lon, lat]: Coordinate, km: number): Coordinate[] {
    const dy = km / kmPerDegree, dx = dy / Math.cos(lat * Math.PI / 180);
    return Array.from({ length: 65 }, (_, i) => [lon + dx * Math.cos(i * Math.PI / 32), lat + dy * Math.sin(i * Math.PI / 32)]);
}

/** The features of the map: the markers, the cable of each marked lift, the start point and the ring of its first leg. */
export function mapData(rows: Row[], query: Query, hot: Row | undefined, place: Place, previews: Row[] = []): FeatureCollection {
    const featured = !hot && previews.length ? markers(previews, query, undefined, place) : undefined;
    const features: Feature[] = [];
    const add = (role: string, geometry: Feature['geometry'], properties: Record<string, unknown> = {}) => features.push({ type: 'Feature', properties: { role, ...properties }, geometry });
    for (const [id, level] of markers(rows, query, hot, place)) {
        const at = place(id)!, top = point(at.at_udeg);
        const muted = level === 'quiet' && (!!hot || (!!featured && !featured.has(id)));
        const role = level === 'pin' ? 'pin'
            : at.kind !== 'parking' && at.kind !== 'lift' ? 'places'
            : level === 'hot' ? 'hot' : at.kind;
        add(role, { type: 'Point', coordinates: top }, { id, muted, icon: `explore-${at.kind}${level === 'pin' ? '-pin' : ''}`, level, label: label(at) });
        if (at.kind === 'lift' && at.valley_udeg) {
            add('cable', { type: 'LineString', coordinates: [point(at.valley_udeg), top] }, { muted });
            add('valley', { type: 'Point', coordinates: point(at.valley_udeg) }, { muted });
        }
    }
    const pinned = query.pin ? place(query.pin) : undefined;
    if (query.start && !pinned) add('start', { type: 'Point', coordinates: query.start }, { icon: 'explore-start', level: 'pin', label: 'Start' });
    const centre = pinned ? point(pinned.at_udeg) : query.start;
    if (centre) add('reach', { type: 'LineString', coordinates: ring(centre, pinned || !query.car ? query.walk / 1000 : driveOf(query)) });
    return { type: 'FeatureCollection', features };
}

/** Draw the focused access point and pins above ordinary markers. Parking is local detail at walking scale. */
export const MARKER_LAYERS = ['explore-parking', 'explore-lift', 'explore-places', 'explore-hot', 'explore-pin'];
const PARKING_ZOOM = 11;

/** The images of the markers: the glyph of each kind on a disc, the car park as a P on a square, and the start point. A
 * pinned one is rust. */
function markerImage(kind: FactsPlace['kind'] | 'start', pinned: boolean, colour: (name: string) => string): ImageData {
    const size = 22, ratio = 2, canvas = document.createElement('canvas');
    canvas.width = canvas.height = size * ratio;
    const context = canvas.getContext('2d')!;
    context.scale(ratio, ratio);
    const fill = kind === 'start' || pinned ? colour('--rust') : kind === 'parking' ? colour('--water') : colour('--panel');
    const ink = kind === 'start' || pinned || kind === 'parking' ? '#fff' : colour('--ink');
    context.beginPath();
    if (kind === 'parking') context.roundRect(2, 2, 18, 18, 4);
    else context.arc(11, 11, kind === 'start' ? 7 : 9, 0, Math.PI * 2);
    context.fillStyle = fill;
    context.fill();
    context.lineWidth = kind === 'start' ? 2.5 : 1.5;
    context.strokeStyle = kind === 'start' || pinned || kind === 'parking' ? '#fff' : ink;
    context.stroke();
    if (kind === 'parking') {
        context.fillStyle = ink;
        context.font = '700 11px sans-serif';
        context.textAlign = 'center';
        context.textBaseline = 'middle';
        context.fillText('P', 11, 11.5);
    } else if (kind !== 'start') {
        const ICONS = { lift: 'lift', peak: 'mountain', hut: 'hut', lake: 'lake', waterfall: 'waterfall' } as const;
        context.translate(5, 5);
        context.scale(0.5, 0.5);
        context.lineWidth = 2.6;
        context.lineCap = context.lineJoin = 'round';
        context.strokeStyle = ink;
        context.stroke(new Path2D(ICON_PATHS[ICONS[kind]]));
    }
    return context.getImageData(0, 0, canvas.width, canvas.height);
}

/** Adds the layers of the source `overlay` and their images, over the routes. `colour` reads a colour of the theme. */
export function addMarkerLayers(map: maplibregl.Map, colour: (name: string) => string) {
    for (const kind of ['parking', 'lift', 'peak', 'hut', 'lake', 'waterfall', 'start'] as const) {
        for (const pinned of kind === 'start' ? [false] : [false, true]) {
            const id = `explore-${kind}${pinned ? '-pin' : ''}`;
            if (!map.hasImage(id)) map.addImage(id, markerImage(kind, pinned, colour), { pixelRatio: 2 });
        }
    }
    const role = (name: string): maplibregl.FilterSpecification => ['==', ['get', 'role'], name];
    const ink = colour('--ink');
    map.addLayer({ id: 'explore-reach', type: 'line', source: 'overlay', filter: role('reach'),
        paint: { 'line-color': ink, 'line-width': 1.25, 'line-dasharray': [3, 4], 'line-opacity': 0.4 } });
    const opacity: maplibregl.ExpressionSpecification = ['case', ['==', ['get', 'muted'], true], 0.35, 1];
    map.addLayer({ id: 'explore-cable', type: 'line', source: 'overlay', filter: role('cable'), layout: { 'line-cap': 'round' },
        paint: { 'line-color': ink, 'line-width': 1.6, 'line-opacity': opacity, 'line-dasharray': [0.1, 3] } });
    map.addLayer({ id: 'explore-valley', type: 'circle', source: 'overlay', filter: role('valley'),
        paint: { 'circle-radius': 2.5, 'circle-opacity': opacity, 'circle-stroke-opacity': opacity, 'circle-color': colour('--panel'), 'circle-stroke-color': ink, 'circle-stroke-width': 1.5 } });
    // Reserve room for the start and selected markers before placing the quieter symbols.
    for (const id of [...MARKER_LAYERS, 'explore-start']) {
        const priority = id === 'explore-hot' || id === 'explore-pin' || id === 'explore-start';
        map.addLayer({
            id, type: 'symbol', source: 'overlay', filter: role(id.slice(8)), minzoom: id === 'explore-parking' ? PARKING_ZOOM : 0,
            layout: {
                'icon-image': ['get', 'icon'], 'icon-size': ['match', ['get', 'level'], 'quiet', 0.8, 1.1],
                'icon-allow-overlap': priority, 'icon-padding': 1,
                // Lower sort keys win a collision.
                'symbol-sort-key': ['case', ['==', ['get', 'level'], 'hot'], 0, ['==', ['get', 'muted'], true], 2, 1],
                'text-field': ['case', ['==', ['get', 'level'], 'quiet'], '', ['get', 'label']], 'text-font': ['Noto Sans Medium'], 'text-size': 12, 'text-anchor': 'left', 'text-offset': [1.2, 0], 'text-optional': true,
            },
            paint: { 'icon-opacity': opacity, 'text-color': ink, 'text-halo-color': colour('--panel'), 'text-halo-width': 1.5 },
        });
    }
}

/** Describe the proposed change together with the exact filter the rider can apply. */
export function markerChoice(id: string, query: Query, place: Place) {
    const at = place(id);
    if (!at) return;
    const title = label(at);
    if (at.kind === 'parking' || at.kind === 'lift') {
        const pinned = query.pin === id;
        const from = at.kind === 'lift' ? 'the top station' : 'this car park';
        return {
            title,
            text: pinned ? (query.start ? 'Go back to your original start point.' : 'Search anywhere on the map again.')
                : `Only routes within a ${shortDistance(query.walk)} walk of ${from}.`,
            action: pinned ? 'Unpin start' : query.start || query.pin ? 'Replace current start' : 'Start here',
            change: { pin: pinned ? undefined : id },
        };
    }
    const wishes = { ...query.wishes }, wish: Wish = `via:${id}`;
    const required = wishes[wish] === 'must';
    if (required) delete wishes[wish];
    else wishes[wish] = 'must';
    return {
        title, text: required ? 'Routes must pass this place.' : '',
        action: required ? 'Remove place filter' : 'Only routes that pass here',
        change: { wishes },
    };
}

/** A start point as the page address keeps it. */
export const startAt = ([lon, lat]: Coordinate): Coordinate => [Number(lon.toFixed(5)), Number(lat.toFixed(5))];

/** The position of the browser, or why it has none: the rider said no, or the browser does not know it. */
export function myLocation(): Promise<Coordinate | 'denied' | 'unknown'> {
    return new Promise(done => {
        if (!('geolocation' in navigator)) return done('unknown');
        navigator.geolocation.getCurrentPosition(
            ({ coords }) => done(startAt([coords.longitude, coords.latitude])),
            error => done(error.code === error.PERMISSION_DENIED ? 'denied' : 'unknown'),
            { timeout: 15_000, maximumAge: 300_000 });
    });
}
