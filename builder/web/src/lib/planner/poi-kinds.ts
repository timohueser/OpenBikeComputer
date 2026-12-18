/** The place categories: one table for the map, search, night stops and the iPhone app. */
import table from '../../../../../planner/search/place-kinds.json' with { type: 'json' };
import type { Stay } from './trip';

export type PlaceCategory = keyof typeof table.categories;
export interface PlaceSymbol {
    category?: PlaceCategory;
    marker?: 'settlement' | 'street' | 'address';
}
export const categoryIds = Object.keys(table.categories) as PlaceCategory[];
/** The kinds that are on for a new rider. */
export const defaultKinds = table.on as PlaceCategory[];
export const placeCategories: Record<PlaceCategory, {
    label: string; plural: string; icon: string; kinds: Record<string, string>;
    /** The most metres from a route at which the Route page shows a place of the category. */
    routeM: number;
}> = table.categories;

/** The name of a place of `category`, such as "Campsite". */
export const categoryLabel = (category?: PlaceCategory) => category ? placeCategories[category].label : 'Place';
/** The icon of a place of `category`: a plain pin for a place of no category. */
export const placeIcon = (category?: PlaceCategory) => category ? placeCategories[category].icon : 'M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 1 1 14 0ZM12 10h.01';

/** The places to sleep: each place kind of one, and the stay choice it counts as. */
export const stays = table.stay as Record<string, Stay>;
/** The categories of places to sleep. */
export const sleepCategories = categoryIds.filter(category => Object.keys(placeCategories[category].kinds).some(kind => Object.hasOwn(stays, kind)));

/** Search POI kinds the planner shows as places. */
export const poiKinds: Record<string, { category: PlaceCategory; label: string }> = Object.fromEntries(
    categoryIds.flatMap(category => Object.entries(placeCategories[category].kinds).map(([kind, label]) => [kind, { category, label }])),
);
