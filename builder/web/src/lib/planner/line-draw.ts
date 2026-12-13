import type { Coordinate } from './map-types';

/** A line as the screen shows it: its points, each with its distance from the start of the route in pixels. */
export interface ScreenLine { coordinates: Coordinate[]; along: number[] }

type Point = [x: number, y: number];

/** The points of a line that starts `start` px along the route, without each point that lies within `tolerance` px of
 * the point kept before it, so that a long route draws in few points. The last point stays. `points` are the places of
 * the coordinates on the screen. */
export function screenLine(coordinates: Coordinate[], points: Point[], tolerance: number, start = 0): ScreenLine {
    const line: ScreenLine = { coordinates: [], along: [] };
    let last: Point | undefined;
    coordinates.forEach((coordinate, index) => {
        const point = points[index], step = last ? Math.hypot(point[0] - last[0], point[1] - last[1]) : 0;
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

/** What a new route draws: the lines of its segments as a screen of `width` by `height` px shows them, and the stretch
 * to draw, in px along the route. The stretch starts where the route leaves the line `before` it or comes into the
 * view, with the point before that, and ends where it joins that line again or leaves the view, with the point after.
 * Nothing when the stretch is under one pixel. Each coordinate is projected once. */
export function drawnStretch(segments: Coordinate[][], before: Coordinate[], project: (coordinate: Coordinate) => Point, tolerance: number,
    [width, height]: [number, number]): { lines: ScreenLine[]; from: number; to: number } | undefined {
    const lines: ScreenLine[] = [];
    // Of each point of the route: how far along the route the point kept at or before it is, and whether the view holds it.
    const along: number[] = [], held: boolean[] = [];
    let reach = 0;
    for (const coordinates of segments) {
        const points = coordinates.map(project), line = screenLine(coordinates, points, tolerance, reach);
        let kept = 0;
        coordinates.forEach((coordinate, index) => {
            if (line.coordinates[kept + 1] === coordinate) kept++;
            along.push(line.along[kept]);
            const [x, y] = points[index];
            held.push(x >= 0 && y >= 0 && x <= width && y <= height);
        });
        reach = line.along.at(-1) ?? reach;
        lines.push(line);
    }
    const first = held.indexOf(true), last = held.lastIndexOf(true), [head, tail] = shared(before, segments.flat());
    if (first < 0) return undefined;
    const from = Math.max(head ? along[head - 1] : 0, along[Math.max(first - 1, 0)]);
    const to = Math.min(tail ? along[along.length - tail] : reach, along[Math.min(last + 1, along.length - 1)]);
    return to - from < 1 ? undefined : { lines, from, to };
}
