import { orderedRoutePoints, type Day, type Trip } from './editor';
import type { NightChoices } from './night-stops.svelte';

/**
 * The town of each night, by the number of its day: of the place that the rider set, else of the suggestion. A night
 * keeps the town of its last suggestion in `kept` until its stops are found again, so that a name does not read
 * "Night 1" for the moment in which the route is calculated.
 */
export function nightTowns(days: Pick<Day, 'number' | 'pinned'>[], nights: Pick<NightChoices, 'around' | 'found'>, kept: Map<number, string>): (string | undefined)[] {
    return days.map(({ number, pinned }) => {
        if (pinned) return pinned.locality ?? pinned.label;
        const town = nights.around(number)?.stop.name;
        if (town) kept.set(number, town);
        const state = nights.found(number)?.state;
        return town ?? (state === 'ready' || state === 'error' ? undefined : kept.get(number));
    });
}

/** Where each day of `count` starts and ends, by its number: at an end of the route, else in the town of its night. */
export function dayEnds(trip: Trip, count: number, towns: (string | undefined)[]): (day: number) => [from: string, to: string] {
    const ends = orderedRoutePoints(trip), finish = trip.loop ? ends[0] : ends.at(-1);
    return day => [
        day === 1 ? ends[0]?.label ?? '' : towns[day - 2] ?? `Night ${day - 1}`,
        day === count ? finish?.label ?? '' : towns[day - 1] ?? `Night ${day}`,
    ];
}
