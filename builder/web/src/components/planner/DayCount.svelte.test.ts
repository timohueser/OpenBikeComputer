// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { maxRidingDays, setDays, type Trip } from '../../lib/planner/editor';
import { testLine, testTrip } from '../../../test-support/planner/trip';
import DayCount from './DayCount.svelte';

let row: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (row) await unmount(row); document.body.replaceChildren(); });

const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!;
const count = () => document.querySelector('.count span')!;

describe('day count', () => {
    it('marks an automatic count until the rider steps it and returns to a route at the lowest count', async () => {
        const base = testTrip();
        let trip = $state.raw<Trip>({ ...base, mode: 'route', daysSet: undefined });
        row = mount(DayCount, { target: document.body, props: { get trip() { return trip; }, line: testLine(base),
            onChange: (next: Trip) => { trip = next; }, onLimit: () => {} } });
        flushSync();
        expect(count().textContent).toBe('1 day');
        expect(button('One day fewer').disabled).toBe(true);

        button('One day more').click(); flushSync();
        expect(trip).toMatchObject({ mode: 'trip', days: 2 });
        expect(count().textContent).toBe('2 days');
        expect(document.querySelector('.count small')?.textContent).toBe('Auto');

        button('One day more').click(); flushSync();
        expect(trip).toMatchObject({ days: 3, daysSet: true });
        expect(document.querySelector('.count small')).toBeNull();
        button('One day fewer').click(); flushSync();
        button('One day fewer').focus();
        button('One day fewer').click(); flushSync();
        await tick();
        expect(document.activeElement).toBe(button('One day more'));
        expect(trip).toMatchObject({ mode: 'route', days: 2 });
        expect(count().textContent).toBe('1 day');
        expect(button('One day fewer').disabled).toBe(true);
    });

    it('keeps the + in the focus order at the most days, and says why it adds no day', () => {
        const trip = setDays(testTrip(), maxRidingDays);
        let limits = 0, changes = 0;
        row = mount(DayCount, { target: document.body, props: { trip, line: undefined, onChange: () => changes++, onLimit: () => limits++ } });
        flushSync();
        expect(count().textContent).toBe(`${maxRidingDays} days`);
        button('One day more').focus();
        button('One day more').click(); flushSync();
        expect([limits, changes, button('One day more').getAttribute('aria-disabled')]).toEqual([1, 0, 'true']);
        expect(document.activeElement).toBe(button('One day more'));
    });
});
