import type { Coordinate, MapPoint } from './map-types';
import { pinLook, type Week } from './week';

type Pixel = { x: number; y: number };
type Group = Pixel & { members: MapPoint[]; radius: number };

/** Cluster around the centre of each group. A chain of close days shouldn't swallow the whole route. */
export function dayGroups(points: MapPoint[], project: (at: Coordinate) => Pixel, week: Week | null, selected: string | null, active: number | null) {
    const groups: Group[] = [], keep: Pixel[] = [];
    for (const point of points) {
        const { x, y } = project(point.coordinate);
        if (!point.night || point.id === selected || point.night === active) {
            if (point.kind === 'start' || point.kind === 'finish' || point.id === selected || point.night === active) keep.push({ x, y });
            continue;
        }
        const radius = pinLook(week, point) === 'dot' ? 6 : 15;
        const group = groups.find(g => Math.hypot(g.x - x, g.y - y) < g.radius + radius);
        if (!group) groups.push({ x, y, members: [point], radius });
        else {
            const count = group.members.push(point);
            group.x += (x - group.x) / count;
            group.y += (y - group.y) / count;
            group.radius = 24;
        }
    }
    return groups.filter(g => g.members.length > 1).map(({ x, y, members }) => {
        const nights = members.map(p => p.night!).sort((a, b) => a - b);
        const first = nights[0], last = nights.at(-1)!;
        const label = last - first + 1 === nights.length ? `${first}–${last}` : `×${nights.length}`;
        const offset = keep.some(p => Math.abs(p.x - x) < 40 && Math.abs(p.y - y) < 27) ? -30 : 0;
        return { x, y, members, label, nights, offset };
    });
}
