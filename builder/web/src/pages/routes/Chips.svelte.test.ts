// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from 'svelte';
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
        const keys = () => [...document.querySelectorAll<HTMLButtonElement>('[role="group"] > span > button:first-child')];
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

    /** The filter keys of `keys`, with the chips of `current` set. */
    function show(start: ChipValues, keys: (keyof ChipValues)[]) {
        let current = $state(start);
        chips = mount(Chips, { target: document.body, props: {
            get chips() { return current; }, set chips(next: ChipValues) { current = next; }, keys, values: () => [],
        } });
        flushSync();
        return { now: () => current, group: (name: string) => document.querySelector<HTMLElement>(`[role="group"][aria-label="${name}"]`)! };
    }

    it('gives the focus back to the key after a choice in its menu', async () => {
        const { now, group } = show({}, ['bike']);
        group('Activity').querySelector('button')!.click();
        flushSync();
        [...document.querySelectorAll<HTMLButtonElement>('.menu button')].find(option => option.textContent === 'Road bike')!.click();
        flushSync();
        await tick();
        expect(now().bike).toBe('road');
        expect(document.activeElement).toBe(group('Activity').querySelector('button'));
    });

    it('removes a set filter at once with its cross, and its value still opens the menu', async () => {
        const { now, group } = show({ bike: 'road' }, ['bike', 'length']);
        const [value, cross] = group('Activity').querySelectorAll('button');
        expect([value.textContent, cross.getAttribute('aria-label')]).toEqual(['Road bike', 'Remove activity']);
        value.click();
        flushSync();
        expect([value.getAttribute('aria-expanded'), document.querySelectorAll('.menu').length]).toEqual(['true', 1]);

        cross.click();
        flushSync();
        await tick();
        expect(now().bike).toBeUndefined();
        expect(document.activeElement).toBe(group('Activity').querySelector('button'));
        expect(document.activeElement!.textContent).toBe('Activity');
        expect(group('Activity').querySelectorAll('button')).toHaveLength(1);
    });

    it('closes the menu with Escape and gives the focus back to its key', async () => {
        const { group } = show({}, ['bike']);
        const key = group('Activity').querySelector('button')!;
        key.click();
        flushSync();
        document.querySelector<HTMLButtonElement>('.menu button')!.focus();
        document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        flushSync();
        await tick();
        expect(key.getAttribute('aria-expanded')).toBe('false');
        expect(document.activeElement).toBe(key);
    });
});
