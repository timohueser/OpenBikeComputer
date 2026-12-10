// @vitest-environment happy-dom
import { flushSync } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import { router } from '../../lib/router.svelte';
import { fresh, newFirst } from './fresh.svelte';

describe('new entries', () => {
    it('are on top, each part in its order', () => {
        expect(newFirst(['a', 'b', 'c', 'd'], item => item === 'b' || item === 'd')).toEqual(['b', 'd', 'a', 'c']);
    });

    it('lose the mark when their page opens, keep it while the list changes, and store nothing', async () => {
        const store = vi.fn();
        vi.stubGlobal('localStorage', { setItem: store });
        vi.stubGlobal('sessionStorage', { setItem: store });
        fresh.add('ride-1');
        fresh.add('route-1');
        router.replace('#/routes/ridden');
        flushSync();
        expect([...fresh]).toEqual(['ride-1', 'route-1']);

        router.replace('#/ride/ride-1');
        flushSync();
        expect([...fresh]).toEqual(['route-1']);
        router.replace('#/planner/route-1');
        flushSync();
        expect(fresh.size).toBe(0);

        fresh.add('ride-2');
        expect(store).not.toHaveBeenCalled();
        vi.unstubAllGlobals();
        // A load of the app starts with no mark.
        vi.resetModules();
        const loaded = await import('./fresh.svelte');
        expect(loaded.fresh.size).toBe(0);
    });
});
