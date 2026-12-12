import type { Plant } from '../plant-library';
import { byHeight, merge, paint, ramp, random, ribbon, type Geometry, type Ramp, type Vec } from '../plant-shape';
import type { Season } from '../../rules/regions';

/** The grass's colours, root to tip, by season. */
const GRASS: Record<Season, Ramp> = {
    winter: ['#6e6a4c', '#9a9168', '#c2b88c'],
    spring: ['#4f7a35', '#7fae4a', '#b4d36e'],
    summer: ['#557a34', '#86a84a', '#c2c46a'],
    autumn: ['#6a7038', '#97935a', '#c4b47a'],
};

/**
 * Three sheaves from one foot, each with a tall blade between two that bow out. They lean together at the tips.
 */
function grass(season: Season, rand: () => number): Geometry {
    const colour = byHeight(ramp(GRASS[season]), 0.9), lean = 0.1 + 0.25 * rand();
    const parts: Geometry[] = [];
    for (let k = 0; k < 3; k++) {
        const out = (k / 3) * 2 * Math.PI + rand(), height = 0.7 + 0.45 * rand();
        const root: Vec = [0.1 * Math.cos(out), 0.1 * Math.sin(out), -0.06];
        for (const side of [-1, 0, 1]) {
            const a = out + side * (0.4 + 0.55 * rand()), c = Math.cos(a), s = Math.sin(a);
            const h = height * (side ? 0.4 + 0.4 * rand() : 1);
            const reach = side ? 0.38 + 0.25 * rand() : 0.12 + 0.2 * rand();
            const middle: Vec = [root[0] + 0.3 * reach * c, root[1] + 0.3 * reach * s, 0.62 * h];
            const tip: Vec = [root[0] + reach * c + lean * h, root[1] + reach * s, h];
            const width = 0.08 + 0.07 * rand();
            parts.push(paint(ribbon([root, middle, tip], [-s, c, 0], t => width * (1 - t * t), 2), colour));
        }
    }
    return merge(parts);
}

export default {
    name: 'Grass tuft',
    latin: 'Poaceae',
    build: (season, seed) => grass(season, random(seed)),
    ground: { on: ['grass', 'crop'], height: [0.25, 0.5], share: 1 },
} satisfies Plant;
