// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import '../../../test-support/planner/animations';
import Chips from './Chips.svelte';
import type { Chips as ChipValues } from './filter';

let chips: ReturnType<typeof mount> | undefined;
afterEach(async () => { if (chips) await unmount(chips); document.body.replaceChildren(); });

describe('chips', () => {
    it('keeps the menu open and the key in its place while the slider changes, and reads only its values', () => {
        let current = $state<ChipValues>({ bike: 'road' });
        const now = () => current;
        const asked = new Set<string>();
        chips = mount(Chips, { target: document.body, props: {
            get chips() { return current; }, set chips(next: ChipValues) { current = next; },
            keys: ['bike', 'length', 'climb'], values: key => { asked.add(key); return [10, 20, 30]; },
        } });
        flushSync();
        const keys = () => [...document.querySelectorAll<HTMLButtonElement>('.chip > button')];
        const names = () => keys().map(key => `${key.textContent!.replaceAll('\u00a0', ' ').trim()} ${key.classList.contains('obc-down')}`);
        expect(names()).toEqual(['Road bike true', 'Length false', 'Climb false']);

        keys()[2].click();
        flushSync();
        const to = document.querySelector<HTMLInputElement>('input[aria-label="Climb, to"]')!;
        to.value = '20';
        to.dispatchEvent(new Event('input', { bubbles: true }));
        flushSync();
        expect(now().climb).toEqual([0, 20]);
        expect(names()).toEqual(['Road bike true', 'Length false', 'Under 20 m true']);
        expect(keys()[2].getAttribute('aria-expanded')).toBe('true');
        // Only the open slider reads its values.
        expect([...asked]).toEqual(['climb']);

        keys()[2].click();
        flushSync();
        expect(names()).toEqual(['Road bike true', 'Under 20 m true', 'Length false']);
    });

    it('gives the focus back to the key after a choice in its menu', () => {
        let current = $state<ChipValues>({});
        chips = mount(Chips, { target: document.body, props: {
            get chips() { return current; }, set chips(next: ChipValues) { current = next; }, keys: ['bike'], values: () => [],
        } });
        flushSync();
        const key = document.querySelector<HTMLButtonElement>('.chip > button')!;
        key.click();
        flushSync();
        [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find(option => option.textContent === 'Road bike')!.click();
        flushSync();
        expect(current.bike).toBe('road');
        expect(document.activeElement).toBe(key);
    });
});
