// @vitest-environment happy-dom
import { flushSync } from 'svelte';
import { beforeEach, describe, expect, it } from 'vitest';
import { router } from '../../lib/router.svelte';
import { fresh, newFirst, seen } from './fresh.svelte';

describe('new entries', () => {
    // The marks and the address are module state: each case starts on Routes with no mark.
    beforeEach(() => {
        fresh.clear();
        router.replace('#/routes');
        flushSync();
    });

    it('are on top, each part in its order', () => {
        expect(newFirst(['a', 'b', 'c', 'd'], item => item === 'b' || item === 'd')).toEqual(['b', 'd', 'a', 'c']);
    });

    it('lose the mark when their page opens, and keep it while the list changes', () => {
        fresh.add('ride-1');
        fresh.add('route-1');
        router.replace('#/routes/recorded');
        flushSync();
        expect([...fresh]).toEqual(['ride-1', 'route-1']);

        router.replace('#/track/ride-1');
        flushSync();
        expect([...fresh]).toEqual(['route-1']);
        router.replace('#/planner/route-1');
        flushSync();
        expect(fresh.size).toBe(0);
    });

    it('of a trip of two days go together when the trip opens, though its link opens the first day only', () => {
        fresh.add('day-1');
        fresh.add('day-2');
        seen(['day-1', 'day-2']);
        router.replace('#/track/day-1');
        flushSync();
        expect(fresh.size).toBe(0);
    });
});
