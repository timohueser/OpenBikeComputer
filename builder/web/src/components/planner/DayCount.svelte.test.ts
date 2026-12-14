// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { maxRidingDays, setDays } from '../../lib/planner/editor';
import { testTrip } from '../../../test-support/planner/trip';
import DayCount from './DayCount.svelte';

let row: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (row) await unmount(row); document.body.replaceChildren(); });

const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!;
const count = () => document.querySelector('.count span')!;

describe('day count', () => {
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
