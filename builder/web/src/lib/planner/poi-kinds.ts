/** The place categories: one table for the map, search, night stops and the iPhone app. */
import table from '../../../../../planner/search/place-kinds.json' with { type: 'json' };
import type { Stay } from './trip';

export type PlaceCategory = keyof typeof table.categories;
export interface PlaceSymbol {
    category?: PlaceCategory;
    marker?: 'settlement' | 'street' | 'address';
    /** The kind of the place inside its category, such as `bakery`. */
    placeKind?: string;
}
export const categoryIds = Object.keys(table.categories) as PlaceCategory[];
export const placeCategories: Record<PlaceCategory, {
    label: string; plural: string; icon: string; kinds: Record<string, string>;
    /** The icons of the kinds that do not take the icon of the category. */
    icons?: Record<string, string>;
    /** The most metres from a route at which the Route page shows a place of the category. */
    routeM: number;
}> = table.categories;

/** The order and the headings in which a rider picks a category. */
export const placeGroups = table.groups as { label: string; categories: PlaceCategory[] }[];

/** The name of a place of `category`, such as "Campsite". */
export const categoryLabel = (category?: PlaceCategory) => category ? placeCategories[category].label : 'Place';
/** The icon of a place of `category` and `kind`: a plain pin for a place of no category. */
export const placeIcon = (category?: PlaceCategory, kind = '') => category
    ? placeCategories[category].icons?.[kind] ?? placeCategories[category].icon : 'M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 1 1 14 0ZM12 10h.01';
/** The icon for places of `category` together: the icon that all of them have, or else the icon of the category. */
export const placesIcon = (category: PlaceCategory, kinds: (string | undefined)[]) => {
    const icons = new Set(kinds.map(kind => placeIcon(category, kind)));
    return icons.size === 1 ? [...icons][0] : placeCategories[category].icon;
};

/** The places to sleep: each place kind of one, and the stay choice it counts as. */
export const stays = table.stay as Record<string, Stay>;
/** The categories of places to sleep. */
export const sleepCategories = categoryIds.filter(category => Object.keys(placeCategories[category].kinds).some(kind => Object.hasOwn(stays, kind)));

/** Search POI kinds the planner shows as places. */
export const poiKinds: Record<string, { category: PlaceCategory; label: string }> = Object.fromEntries(
    categoryIds.flatMap(category => Object.entries(placeCategories[category].kinds).map(([kind, label]) => [kind, { category, label }])),
);
