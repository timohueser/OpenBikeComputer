import { CURVATURE } from '../frame/frame';
import { cubic, type Anchor } from '../frame/space';
import { distances, size, type Node } from './lod';

/** Metres about the known heights of a node: micro-relief and bicubic overshoot. */
const MARGIN = 50;

/**
 * Whether the square of a node between two heights meets the frustum of a view: its box in render space, as nine points at each
 * height, against the four sides and the near plane. `forward` is the map of `renderMap` at the anchor, `z` the eye's height.
 * Every visited node of every frame takes this test, so the calls share their buffers.
 */
export function frustum(viewProj: Float32Array, forward: Float64Array, anchor: Anchor, z: number): (node: Node, lo: number, hi: number) => boolean {
    const m = viewProj, planes = new Float64Array(20), points = new Float64Array(3 * 18), ground = { anchor, above: 0 };
    [[0, 1], [0, -1], [1, 1], [1, -1], [2, -1]].forEach(([axis, sign], p) => {
        for (let k = 0; k < 4; k++) planes[4 * p + k] = m[4 * k + 3] + sign * m[4 * k + axis];
    });
    const ex = anchor.whole[0] + anchor.part[0], ey = anchor.whole[1] + anchor.part[1], { unit } = anchor;
    return (node, lo, hi) => {
        const [near, far] = distances(ground, node), s = size(node.level);
        const x0 = (node.x * s - ex) * unit, y0 = -(node.y * s - ey) * unit, half = 0.5 * s * unit;
        const low = lo - MARGIN - z - far * far * CURVATURE, high = hi + MARGIN - z - near * near * CURVATURE;
        for (let i = 0, at = 0; i < 3; i++) for (let j = 0; j < 3; j++, at += 6) {
            const sx = x0 + i * half, sy = y0 - j * half;
            points[at] = points[at + 3] = cubic(forward, sx, sy, 0);
            points[at + 1] = points[at + 4] = cubic(forward, sx, sy, 10);
            points[at + 2] = low;
            points[at + 5] = high;
        }
        for (let p = 0; p < 20; p += 4) {
            let at = 0;
            while (at < 54 && !(planes[p] * points[at] + planes[p + 1] * points[at + 1] + planes[p + 2] * points[at + 2] + planes[p + 3] >= 0)) at += 3;
            if (at === 54) return false;
        }
        return true;
    };
}
