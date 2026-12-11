import type { Coordinate } from './map-types';

/** A line as the screen shows it: its points, each with its distance from the start of the route in pixels. */
export interface ScreenLine { coordinates: Coordinate[]; along: number[] }

/** The points of a line that starts `start` px along the route, without each point that lies within `tolerance` px of
 * the point kept before it, so that a long route draws in few points. The last point stays. */
export function screenLine(coordinates: Coordinate[], project: (coordinate: Coordinate) => [number, number], tolerance: number, start = 0): ScreenLine {
    const line: ScreenLine = { coordinates: [], along: [] };
    let last: [number, number] | undefined;
    coordinates.forEach((coordinate, index) => {
        const point = project(coordinate), step = last ? Math.hypot(point[0] - last[0], point[1] - last[1]) : 0;
        if (last && step < tolerance && index < coordinates.length - 1) return;
        line.coordinates.push(coordinate);
        line.along.push((line.along.at(-1) ?? start) + step);
        last = point;
    });
    return line;
}

/** The part of a line up to `reach` px from the start of the route; fewer than two points before it starts. */
export function lineTo({ coordinates, along }: ScreenLine, reach: number): Coordinate[] {
    const end = along.findIndex(distance => distance >= reach);
    if (end < 0) return coordinates;
    if (end === 0) return coordinates.slice(0, 1);
    const [a, b] = [coordinates[end - 1], coordinates[end]], t = (reach - along[end - 1]) / (along[end] - along[end - 1]);
    return [...coordinates.slice(0, end), [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]];
}

/** The part of a line from `from` px along the route on; nothing when the line ends before it. */
export function lineFrom({ coordinates, along }: ScreenLine, from: number): Coordinate[] {
    const start = along.findIndex(distance => distance > from);
    if (start <= 0) return start ? [] : coordinates;
    const [a, b] = [coordinates[start - 1], coordinates[start]], t = (from - along[start - 1]) / (along[start] - along[start - 1]);
    return [[a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], ...coordinates.slice(start)];
}

/** How many points a line has in common with the line before it at its start, and after those at its end. */
export function shared(before: Coordinate[], next: Coordinate[]): [head: number, tail: number] {
    const same = (a: Coordinate, b: Coordinate) => a[0] === b[0] && a[1] === b[1], most = Math.min(before.length, next.length);
    let head = 0, tail = 0;
    while (head < most && same(before[head], next[head])) head++;
    while (tail < most - head && same(before[before.length - 1 - tail], next[next.length - 1 - tail])) tail++;
    return [head, tail];
}

/** The stretch of the route that `inside` holds, in px along it: from the point before the first such point to the
 * point after the last, so the line comes in over the edge and leaves over it. */
export function stretch(lines: ScreenLine[], inside: (coordinate: Coordinate) => boolean): [from: number, to: number] | undefined {
    const along = lines.flatMap(line => line.along), held = lines.flatMap(line => line.coordinates.map(inside));
    const first = held.indexOf(true), last = held.lastIndexOf(true);
    return first < 0 ? undefined : [along[Math.max(first - 1, 0)], along[Math.min(last + 1, along.length - 1)]];
}
