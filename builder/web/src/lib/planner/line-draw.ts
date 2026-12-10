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
