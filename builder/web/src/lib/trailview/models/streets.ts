// Garden edges face the street at −y. Only the town planters stand on stone footings.
import { unitModel } from '../kinds/kind';
import { rgb } from '../structures/mesh';
import { Model, shade, type Vec } from './flat';

const STONE = rgb('#bfb7a5'), SLATE = rgb('#79766d'), TIMBER = rgb('#a96837'), BARK = rgb('#624635');
const LAUREL = rgb('#587541'), YEW = rgb('#405e37'), LIME = rgb('#849b59'), LEAF = rgb('#628347');

function bed(m: Model, x: number, width: number, height: number, depth: number, tier: number) {
    const top = tier ? height + 0.045 : height;
    m.box([x, 0, (top - 0.34) / 2], [width, depth, top + 0.34], SLATE);
    if (!tier) m.box([x, 0, height], [width + 0.06, depth + 0.05, 0.09], STONE);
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

const OLIVE = rgb('#6b803d'), HOLLY = rgb('#3e582e'), APPLE = rgb('#869840');
const BLOOM = ['#d26975', '#efd4bd', '#a597c6', '#cb4961'].map(c => rgb(c));

function hedge(tier: number): Model {
    const m = new Model();
    const count = tier ? 3 : 13;
    let last: Vec[] = [];
    for (let i = 0; i <= count; i++) {
        const end = i === 0 || i === count;
        const x = 4.7 * (i / count - 0.5), w = end ? 0.29 : 0.44 + 0.04 * Math.sin(i * 5);
        const h = end ? 1.12 : 1.34 + 0.09 * Math.cos(i * 2.8) + 0.06 * Math.sin(i);
        const ring: Vec[] = [[x, -w * 0.8, -0.39], [x, -w, 0.37], [x, -w * 0.95, h - 0.22],
            [x, -w * 0.56, h], [x, w * 0.54, h + 0.05], [x, w, h - 0.17], [x, w, 0.33], [x, w * 0.8, -0.39]];
        if (end) m.poly(i ? [...ring].reverse() : ring, YEW);
        if (i) ring.forEach((v, j) => {
            const k = (j + 1) % ring.length;
            const leaf = [HOLLY, YEW, LAUREL, OLIVE, LAUREL, YEW, HOLLY, HOLLY][j];
            m.poly([last[j], v, ring[k], last[k]], shade(leaf, 1 + 0.08 * Math.sin(i * 4 + j)));
        });
        last = ring;
    }
    return m;
}

// The same flowering shrubs grow in a narrower strip behind a fence, with the street at −y.
function border(tier: number, narrow = false): Model {
    const m = new Model(), r = narrow ? 0.59 : 0.5, depth = narrow ? 0.31 : 0.52;
    for (let i = 0; i < 4; i++) {
        const x = (i - 1.5) * (narrow ? 1.04 : 0.8), y = narrow ? 0.13 : (i % 2 ? 0.06 : -0.06);
        const h = [0.94, 0.67, 1.08, 0.78][i] + (narrow ? 0.14 : 0), leaf = i % 2 ? OLIVE : LAUREL, petals = BLOOM[i];
        const foot: [number, number][] = tier ? [[-r, 0], [0, -depth], [r, 0], [0, depth]]
            : [[-r, -0.28 * depth], [-0.25 * r, -depth], [r, -0.5 * depth], [0.65 * r, depth], [-0.7 * r, 0.8 * depth]];
        m.add(new Model().loft(foot, [[-0.36, 0.6], [0.5 * h, 1], [h, 0.57]],
            k => k ? leaf : HOLLY, HOLLY, tier ? shade(petals, 0.78) : shade(leaf, 1.12)).place(0, [x, y, 0]));
        if (!tier) for (const dx of narrow ? [-0.2, 0.16] : [-0.19, 0.19, 0]) {
            const z = h + dx * 0.52, c = shade(petals, dx < 0 ? 0.83 : 1.14);
            m.add(new Model().loft([[-0.14, 0], [0, -0.12], [0.16, -0.02], [0.05, 0.13]],
                [[-0.15, 1], [0.08, 0.69]], () => c, leaf, shade(c, 1.26)).place(0, [x + dx, y + depth * (dx === 0 ? 0.34 : -0.38), z]));
        }
    }
    return m;
}

function fence(tier: number): Model {
    const m = border(tier, true);
    for (const x of [-2.28, 0, 2.28]) m.box([x, -0.27, 0.29], [0.14, 0.14, 1.42], BARK);
    for (const z of [0.29, 0.72]) m.box([0, -0.36, z], [4.57, 0.05, tier ? 0.23 : 0.09], TIMBER);
    if (!tier) for (let i = -8; i <= 8; i++) {
        if (!i) continue;
        const x = i * 2.28 / 9, h = 0.9 - 0.08 * Math.sin(Math.abs(i) * Math.PI / 9);
        m.prism([[x - 0.06, 0.09], [x + 0.06, 0.09], [x + 0.06, h], [x, h + 0.06], [x - 0.06, h]],
            -0.43, -0.38, shade(TIMBER, 0.96 + 0.12 * Math.sin(i * 4)));
    }
    return m;
}

function orchard(tier: number): Model {
    const m = new Model(), fork: Vec = [0.14, -0.04, 1.08];
    m.beam([0, 0, -0.36], fork, 0.28, BARK, { sides: 5, w1: 0.22 });
    m.beam(fork, [-0.8, 0.1, 2.6], 0.19, BARK, { w1: 0.09 });
    m.beam(fork, [0.68, 0.13, 3.27], 0.2, BARK, { w1: 0.08 });
    crown(m, [-0.78, 0.1, 2.73], 1.13, 0.96, OLIVE);
    crown(m, [0.61, 0.1, 3.31], 1.3, 1.09, APPLE);
    if (!tier) {
        for (const side of [-1, 1]) {
            m.beam([0.33, 0.02, 1.85], [0.16, side, 2.61], 0.13, BARK, { w1: 0.06 });
            crown(m, [0.16, side, 2.72 + side * 0.16], 0.92, 0.85, side > 0 ? LEAF : OLIVE);
            crown(m, [-0.78, side * 0.69, 3.04], 0.72, 0.62, side > 0 ? APPLE : LEAF, 5);
        }
        crown(m, [-0.18, 0.1, 3.62], 0.85, 0.7, LEAF);
    }
    return m;
}

function tree(tier: number): Model {
    const m = new Model();
    bed(m, 0, 1.3, 0.32, 1.3, tier);
    m.beam([0, 0, 0.34], [0, 0, 3.2], 0.24, BARK, { sides: tier ? 4 : 6, w1: 0.14 });
    if (tier) {
        crown(m, [0, 0, 4.17], 1.92, 1.54, LEAF);
        m.box([0, 0, 0.53], [1.2, 1.2, 0.48], LAUREL);
    } else {
        for (let i = 0; i < 5; i++) {
            const a = 1.257 * i + 0.3, x = 0.96 * Math.cos(a), y = 0.83 * Math.sin(a);
            m.beam([0, 0, 1.94], [x, y, 3.59], 0.11, BARK);
            crown(m, [x, y, 3.53 + i % 3 * 0.25], 1.05, 0.89 + 0.17 * (i % 3), i % 2 ? LEAF : LAUREL);
        }
        crown(m, [0.17, 0, 4.48], 1.34, 1.23, LIME);
        for (let i = 0; i < 5; i++) crown(m, [0.4 * Math.cos(i * 1.26), 0.4 * Math.sin(i * 1.26), 0.57], 0.28, 0.27, i % 2 ? LAUREL : LEAF, 4);
        m.box([0, 0, 0.38], [1.14, 1.14, 0.07], BARK);
    }
    return m;
}

function planter(tier: number, seat = false): Model {
    const m = new Model();
    for (const x of seat ? [-1.5, 1.5] : [0]) {
        bed(m, x, seat ? 0.98 : 2.65, 0.52, 0.96, tier);
        if (seat) crown(m, [x, 0, 0.95], 0.53, 0.64, YEW, tier ? 4 : 6);
        else {
            m.box([0, 0, 0.68], [2.57, 0.85, 0.27], LAUREL);
            if (tier) return m.box([0, 0, 0.9], [2.55, 0.62, 0.26], rgb('#cc5b65'));
            for (let i = -3; i <= 3; i++) crown(m, [0.35 * i, i % 2 * 0.13, 0.86], 0.29, 0.23, i % 3 ? rgb('#c52f46') : rgb('#fff2d6'), 4);
        }
    }
    if (seat) {
        m.box([0, 0, 0.49], [2.1, 0.56, 0.1], TIMBER);
        if (tier) return m.box([0, 0.24, 0.85], [2, 0.09, 0.32], TIMBER);
        for (const x of [-0.84, 0.84]) m.box([x, 0.23, 0.35], [0.08, 0.09, 1.31], SLATE);
        for (const z of [0.76, 0.94]) m.box([0, 0.24, z], [2, 0.09, 0.14], TIMBER);
    }
    return m;
}

const street = (model: (tier: number) => Model, near: number, reach: number) =>
    ({ ...unitModel((t = 0) => model(t), reach, near), reach });

export const streets = {
    paving: { ...unitModel(() => new Model().box([0, 0, -0.035], [1.35, 0.94, 0.21], STONE), 220), reach: 220 },
    hedge: street(hedge, 62, 320),
    fence: street(fence, 62, 320),
    border: street(border, 62, 280),
    orchard: street(orchard, 82, 520),
    linden: street(tree, 90, 520),
    flowers: street(planter, 70, 280),
    seat: street(t => planter(t, true), 80, 320),
};
