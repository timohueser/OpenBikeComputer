import { describe, expect, it } from 'vitest';
import { viewProjection } from '../frame/camera';
import { frameAt } from '../frame/frame';
import { anchorAt, renderMap } from '../frame/space';
import { frustum } from './frustum';
import { size, type Node } from './lod';

describe('the frustum of a view', () => {
    it('keeps the nodes that show and drops those behind, beside, above and below the view', () => {
        const [lon, lat] = [8.4, 46.8], anchor = anchorAt(lon, lat), z = 1500, level = 15, s = size(level);
        const eye: Node = { level, x: Math.floor(anchor.whole[0] / s), y: Math.floor(anchor.whole[1] / s) };
        const at = (dx: number, dy: number): Node => ({ level, x: eye.x + dx, y: eye.y + dy });
        const north = frustum(viewProjection(0, 0, 1), renderMap(frameAt(lon, lat), anchor), anchor, z);
        expect([at(0, -4), at(1, -4), at(0, 0), at(0, 4), at(9, -1)].map(node => north(node, 1400, 1600))).toEqual([true, true, true, false, false]);
        // Four nodes away, a level view sees neither the ground 6 km below the eye nor a peak that starts 6 km above it.
        expect([north(at(0, -4), z - 6500, z - 6000), north(at(0, -4), z + 6000, z + 6500), north(at(0, -4), z - 6500, z)]).toEqual([false, false, true]);
    });
});
