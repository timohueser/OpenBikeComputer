import { formatDistance } from '../../settings/format';
import type { Place, Stay } from '../editor';
import { capital } from '../../format';
import { placeCategories, poiKinds, stays, type PlaceCategory, type PlaceSymbol } from '../poi-kinds';
import type { Destination, QueryPoint, SearchPlace } from './types';
import contract from '../../../../../../planner/search/query/contract.json' with { type: 'json' };

/** The offset from the line, rounded to the nearest metre. */
export function routeOffset(km: number, short = false): string {
    if (!Math.round(km * 1000)) return short ? 'on route' : 'on the route';
    return formatDistance(km * 1000) + (short ? ' off' : ' off the route');
}

/** The query language that search accepts. */
export { contract };
export const kindLabel = (kind: string) => kind.replaceAll('_', ' ');
const kinds: Record<string, { category: string | null }> = contract.kinds, dataKinds: Record<string, string> = contract.data;
/** The map category of a query kind or a search-data kind, such as `shop` for `shop=yes`; undefined for a kind of no
 * category, such as a river. */
export function category(kind: string): PlaceCategory | undefined {
    return (poiKinds[kind]?.category ?? kinds[kind]?.category ?? kinds[dataKinds[kind]]?.category ?? (Object.hasOwn(placeCategories, kind) ? kind : undefined)) as PlaceCategory | undefined;
}
/** The kind of place to sleep of a place kind, such as `hotel` for `guest_house`; undefined for any other kind. */
export const stayKind = (placeKind?: string): Stay | undefined => placeKind && Object.hasOwn(stays, placeKind) ? stays[placeKind] : undefined;
/** The map category of a place to sleep, such as `camp`; undefined for any other kind, such as a town. */
export const sleepCategory = (placeKind?: string): PlaceCategory | undefined => stayKind(placeKind) ? category(placeKind!) : undefined;
/** The kinds of place to sleep as the route preferences and a night list them. */
export const stayOptions: { kind: Stay; label: string }[] = [
    { kind: 'camp', label: 'Campsites' }, { kind: 'hut', label: 'Huts' }, { kind: 'hostel', label: 'Hostels' },
    { kind: 'hotel', label: 'Hotels' },
];
/** The icon of a kind of place to sleep. */
export const stayIcon = (stay?: Stay) => ({ camp: 'camp', hut: 'hotel', hostel: 'hotel', hotel: 'hotel' } as Record<string, string>)[stay ?? ''] ?? 'moon';
/** The icon of a night by the kind of place it is at. */
export const sleepIcon = (placeKind?: string) => stayIcon(stayKind(placeKind));
export function resultSymbol(p: Destination): PlaceSymbol {
    const marker = p.precision === 'house' ? 'address' : p.precision === 'street' ? 'street'
        : dataKinds[p.kind] === 'town' ? 'settlement' : undefined;
    return { marker, category: category(p.kind) };
}
export function resultFacts(p: Destination) {
    const country = p.country?.toUpperCase();
    // The city at the centre of a region need not be the region's name or capital.
    const region = p.kind === 'state' || p.kind === 'country';
    const kind = p.precision === 'street' ? 'Street location only'
        : p.kind === 'state' && country === 'CH' ? 'Canton'
        : poiKinds[p.kind]?.label ?? capital(kindLabel(p.kind));
    const seen = new Set([p.name.toLowerCase()]);
    function once(value?: string) {
        if (!value || seen.has(value.toLowerCase())) return '';
        seen.add(value.toLowerCase());
        return value;
    }
    return { kind: once(kind), locality: (region ? [country] : [p.city, p.region, country]).map(once).filter(Boolean).join(' · ') };
}
export function asPlace(p: Destination | SearchPlace): Place {
    return { id: p.source, placeKind: p.kind, label: p.name, kind: 'place', ...resultSymbol(p), coordinate: [p.lon, p.lat],
        locality: p.city, openingHours: p.opening_hours, hoursStatus: p.hoursStatus, website: p.website, phone: p.phone, content: p.content, ele: p.ele ?? undefined,
        description: p.precision === 'street' ? 'Street location only' : p.description ?? '' };
}
export function pointLabel(p: QueryPoint): string {
    if ('name' in p) return p.name;
    if ('kind' in p) return `Nearest ${kindLabel(p.kind)}`;
    if ('here' in p) return 'Your location';
    if ('plan' in p) return `Route ${p.plan}`;
    if ('day' in p) return `Day ${p.day} ${p.part ?? 'end'}`;
    const a = p.along;
    return `${a.ref === 'km' ? '' : `From ${a.ref}: `}${a.at ? `${a.at.value} ${a.at.unit}` : `${a.from?.value ?? 0}–${a.to?.value ?? 'end'} ${a.to?.unit ?? a.from?.unit ?? 'km'}`}`;
}
