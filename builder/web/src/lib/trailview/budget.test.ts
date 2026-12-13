import { describe, expect, it } from 'vitest';
import { BUDGETS, canvasSize, PHONE_CAPS, type Budget } from './budget';
import { ARCHIVES, WORKERS as GROUND_WORKERS } from './stream/ground';

describe('interactive canvas', () => {
    it('keeps the reference desktop and the DPR limit on a handset', () => {
        expect(canvasSize(1280, 800, 2, BUDGETS.desktop)).toEqual([2560, 1600]);
        expect(canvasSize(390, 844, 3, BUDGETS.phone)).toEqual([780, 1688]);
        expect(canvasSize(0, 0, 2, BUDGETS.phone)).toEqual([1, 1]);
    });

    it('bounds high-DPI output in both orientations within a pixel of the CSS aspect', () => {
        for (const budget of Object.values(BUDGETS)) {
            const [w, h] = canvasSize(1728, 1117, 2, budget);
            expect(w * h).toBeLessThanOrEqual(budget.outputPixels);
            expect(Math.abs(w * 1117 / 1728 - h)).toBeLessThan(1);
            expect(canvasSize(1117, 1728, 2, budget)).toEqual([h, w]);
        }
    });
});

describe('the phone budget', () => {
    it('keeps the byte caps of the phone within PHONE_CAPS', () => {
        const { caps, planWorkers, stampWorkers } = BUDGETS.phone;
        // A cap counts once, but where each worker or archive has its own; a new cap counts once until it is named here.
        const copies: Partial<Record<keyof Budget['caps'], number>> = { groundDecode: GROUND_WORKERS, stamp: stampWorkers, planHeap: planWorkers, groundBodies: ARCHIVES };
        const sum = Object.entries(caps).reduce((total, [name, mib]) => total + mib * (copies[name as keyof Budget['caps']] ?? 1), 0);
        expect(sum).toBeLessThanOrEqual(PHONE_CAPS);
    });
});
