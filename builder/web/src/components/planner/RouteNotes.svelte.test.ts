// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, onTestFinished } from 'vitest';
import type { RouteNote } from '../../lib/planner/route-notes';
import { settings } from '../../lib/settings/settings.svelte';
import RouteNotes from './RouteNotes.svelte';
import '../../../test-support/planner/animations';

let notes: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (notes) await unmount(notes); document.body.replaceChildren(); });

describe('route notes', () => {
    it('opens a closed count row into one entry per stretch, and an entry shows its stretch and its state', () => {
        const list: RouteNote[] = [
            { kind: 'access', label: 'Customers only', km: 41.23, length: 0.339, coordinates: [[[7, 47], [7.01, 47]]] },
            { kind: 'gap', label: 'Ends 590 m before your point', km: 113.9, coordinates: [[[8, 47], [8, 47.005]]] },
            { kind: 'access', label: 'May be closed Oct–May', km: 104.62, end: 118.31, length: 9.4, coordinates: [[[9, 46], [9.01, 46]], [[9.03, 46], [9.04, 46]]] },
        ];
        let preview: RouteNote | undefined;
        let shown = $state.raw<RouteNote>();
        notes = mount(RouteNotes, { target: document.body, props: { notes: list, onPreview: (item?: RouteNote) => preview = item, get shown() { return shown; }, onShow: (note: RouteNote) => shown = note } });
        flushSync();
        const toggle = document.querySelector<HTMLButtonElement>('[aria-expanded]')!;
        expect(toggle.textContent).toBe('2 access warnings · 1 route gap');
        expect(toggle.getAttribute('aria-expanded')).toBe('false');
        expect(document.querySelectorAll('li')).toHaveLength(0);

        toggle.click(); flushSync();
        expect(toggle.getAttribute('aria-expanded')).toBe('true');
        const entries = [...document.querySelectorAll<HTMLButtonElement>('li button')];
        expect(entries.map(entry => entry.textContent)).toEqual(['Customers onlykm 41.2 · 339 m', 'Ends 590 m before your pointkm 113.9',
            'May be closed Oct–Maykm 104.6 – 118.3']);
        entries[0].click(); flushSync();
        entries[2].dispatchEvent(new PointerEvent('pointerenter', { pointerType: 'mouse' }));
        expect(preview).toBe(list[2]);
        entries[2].dispatchEvent(new PointerEvent('pointerleave'));
        expect(preview).toBeUndefined();
        expect(shown).toBe(list[0]);
        expect(entries.map(entry => entry.getAttribute('aria-pressed'))).toEqual(['true', 'false', 'false']);
        settings.units = 'mi';
        onTestFinished(() => { settings.units = 'km'; });
        flushSync();
        expect([...document.querySelectorAll('li small')].map(place => place.textContent!.replace(/\s/g, ' '))).toEqual(['mi 25.6 · 0.2 mi', 'mi 70.8', 'mi 65.0 – 73.5']);
    });

    it('shows the length of a merged note whose start and end print the same', () => {
        const note: RouteNote = { kind: 'access', label: 'Private road', km: 10.01, end: 10.04, length: 0.02, coordinates: [] };
        notes = mount(RouteNotes, { target: document.body, props: { notes: [note], onShow: () => {} } });
        flushSync();
        document.querySelector<HTMLButtonElement>('[aria-expanded]')!.click(); flushSync();
        expect(document.querySelector('li small')!.textContent).toBe('km 10.0 · 20 m');
    });

    it('names a single warning and draws nothing for none', async () => {
        const note: RouteNote = { kind: 'alpine', label: 'Alpine path (T4)', km: 3, length: 2.1, coordinates: [] };
        notes = mount(RouteNotes, { target: document.body, props: { notes: [note], onShow: () => {} } });
        flushSync();
        expect(document.querySelector('[aria-expanded]')!.textContent).toBe('Alpine path (T4)');
        await unmount(notes);
        const road: RouteNote = { kind: 'mainroad', label: 'Main road, limit up to 80 km/h, no cycle lane mapped', km: 3, length: 2.7, coordinates: [] };
        notes = mount(RouteNotes, { target: document.body, props: { notes: [road], onShow: () => {} } });
        flushSync();
        expect(document.querySelector('[aria-expanded]')!.textContent).toBe('2.7 km on a main road');
        await unmount(notes);
        notes = mount(RouteNotes, { target: document.body, props: { notes: [], onShow: () => {} } });
        flushSync();
        expect(document.body.querySelector('button')).toBeNull();
    });
});
