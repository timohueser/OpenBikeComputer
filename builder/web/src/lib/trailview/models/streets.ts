// Kerbside groups share a 4.8 × 1.4 m bed. A stone footing sinks into the verge at either end.
import { unitModel } from '../kinds/kind';
import { rgb } from '../structures/mesh';
import { Model, shade, type Vec } from './flat';

const STONE = rgb('#bfb7a5'), SLATE = rgb('#79766d'), TIMBER = rgb('#a96837'), BARK = rgb('#624635');
const LAUREL = rgb('#587541'), YEW = rgb('#405e37'), LIME = rgb('#849b59'), LEAF = rgb('#628347');

function bed(m: Model, x: number, width: number, height: number, depth: number) {
    m.box([x, 0, (height - 0.34) / 2], [width, depth, height + 0.34], SLATE);
    m.box([x, 0, height], [width + 0.06, depth + 0.05, 0.09], STONE);
}

function crown(m: Model, at: Vec, r: number, h: number, c: number, sides = 6) {
    const ring = Array.from({ length: sides }, (_, i): [number, number] => {
        const a = i * 2 * Math.PI / sides;
        const radius = r * (0.95 + 0.09 * Math.cos(i * 2.4 + at[0]));
        return [radius * Math.cos(a), radius * Math.sin(a)];
    });
    m.add(new Model().loft(ring, [[-h, 0.5], [-0.09 * h, 1], [0.58 * h, 0.86], [h, 0.32]],
        i => shade(c, [0.66, 0.96, 1.09][i]), shade(c, 0.56), shade(c, 1.18)).place(0, at));
}

function garden(tier: number, timber = false): Model {
    const m = new Model();
    bed(m, 0, 4.7, timber ? 0.26 : 0.36, 0.6);
    if (timber) {
        for (const x of [-2.18, 0, 2.18]) m.box([x, -0.21, 0.67], [0.13, 0.14, 0.98], BARK);
        for (const z of tier ? [0.73] : [0.5, 0.76, 1.02]) m.box([0, -0.28, z], [4.67, 0.08, tier ? 0.6 : 0.17], TIMBER);
        if (tier) m.box([0, 0.13, 0.95], [3.89, 0.79, 0.87], LAUREL);
        else for (const x of [-1.4, -0.5, 0.53, 1.46]) {
            crown(m, [x, 0.14, 0.85], 0.53, x < 0 ? 0.78 : 0.54, x > 0 ? LAUREL : YEW, 5);
            for (const dx of [-0.18, 0.12]) crown(m, [x + dx, -0.25, x < 0 ? 1.37 : 1.23], 0.16, 0.16, dx < 0 ? rgb('#efbca7') : rgb('#c94559'), 4);
        }
    } else {
        const foot: [number, number][] = [[-2.27, -0.5], [1.85, -0.5], [2, -0.18], [2, 0.48], [-2.27, 0.48]];
        m.loft(foot, [[0.35, 0.97], [0.58, 1], [1.04, 0.96], [1.19, 0.85]], k => shade(YEW, [0.69, 1, 1.36][k]), YEW, LAUREL);
        if (!tier) for (let i = 0; i < 6; i++) crown(m, [-1.89 + 0.68 * i, 0, 1.08], 0.52, 0.38 + 0.12 * Math.sin(i * 4), i % 2 ? LAUREL : YEW, 5);
        m.box([2.17, 0, 0.79], [0.4, 0.57, 1.07], STONE).box([2.17, 0, 1.35], [0.45, 0.63, 0.09], SLATE);
        if (!tier) m.box([2.17, -0.32, 1.04], [0.3, 0.12, 0.26], rgb('#474f51')).box([2.17, -0.39, 1.12], [0.23, 0.02, 0.03], STONE);
    }
    return m;
}

function tree(tier: number, garden = false): Model {
    const m = new Model();
    if (!garden) bed(m, 0, 1.3, 0.32, 1.3);
    m.beam([0, 0, garden ? -0.23 : 0.34], [0, 0, 3.2], 0.24, BARK, { sides: 6, w1: 0.14 });
    if (tier) crown(m, [0, 0, 3.82], 1.7, 1.83, LEAF);
    else {
        for (let i = 0; i < 5; i++) {
            const a = 1.257 * i + (garden ? 0.9 : 0.3), x = 0.96 * Math.cos(a), y = 0.83 * Math.sin(a);
            m.beam([0, 0, 1.94], [x, y, 3.59], 0.11, BARK);
            crown(m, [x, y, (garden ? 3.08 : 3.53) + i % 3 * 0.25], 1.05, 0.89 + 0.17 * (i % 3), i % 2 ? LEAF : LAUREL);
        }
        crown(m, garden ? [-0.32, 0, 4.18] : [0.17, 0, 4.48], 1.34, 1.23, garden ? LEAF : LIME);
        if (garden) {
            for (const x of [-1.4, -0.63, 0.67, 1.51]) crown(m, [x, 0, 0.32], 0.6, 0.68, x > 0 ? LEAF : LAUREL);
            return m;
        }
        for (let i = 0; i < 5; i++) crown(m, [0.4 * Math.cos(i * 1.26), 0.4 * Math.sin(i * 1.26), 0.57], 0.28, 0.27, i % 2 ? LAUREL : LEAF, 4);
        m.box([0, 0, 0.38], [1.14, 1.14, 0.07], BARK);
    }
    return m;
}

function planter(seat = false): Model {
    const m = new Model();
    for (const x of seat ? [-1.5, 1.5] : [0]) {
        bed(m, x, seat ? 0.98 : 2.65, 0.52, 0.96);
        if (seat) crown(m, [x, 0, 0.95], 0.53, 0.64, YEW);
        else {
            m.box([0, 0, 0.68], [2.57, 0.85, 0.27], LAUREL);
            for (let i = -3; i <= 3; i++) crown(m, [0.35 * i, i % 2 * 0.13, 0.86], 0.29, 0.23, i % 3 ? rgb('#c52f46') : rgb('#fff2d6'), 4);
        }
    }
    if (seat) {
        m.box([0, 0, 0.49], [2.1, 0.56, 0.1], TIMBER);
        for (const x of [-0.84, 0.84]) m.box([x, 0.23, 0.35], [0.08, 0.09, 1.31], SLATE);
        for (const z of [0.76, 0.94]) m.box([0, 0.24, z], [2, 0.09, 0.14], TIMBER);
    }
    return m;
}

export const streets = {
    hedge: unitModel(t => garden(t ?? 0), 180, 62),
    fence: unitModel(t => garden(t ?? 0, true), 160, 62),
    orchard: unitModel(t => tree(t ?? 0, true), 230, 82),
    linden: unitModel(t => tree(t ?? 0), 275, 90),
    flowers: unitModel(() => planter(), 110),
    seat: unitModel(() => planter(true), 130),
};
