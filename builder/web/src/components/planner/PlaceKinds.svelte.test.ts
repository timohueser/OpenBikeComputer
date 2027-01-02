// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import PlaceKinds from './PlaceKinds.svelte';
import { categoryIds, placeCategories } from '../../lib/planner/poi-kinds';
import '../../../test-support/planner/animations';

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    document.body.replaceChildren();
});

const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);

it('closes on Escape when the click did not focus the button, and gives the focus to the button', async () => {
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
    shown = mount(PlaceKinds, { target: document.body });
    (document.activeElement as HTMLElement | null)?.blur();
    button('Highlight places')!.click();
    flushSync();
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flushSync();
    // The panel leaves when its animation ends.
    await vi.waitFor(() => expect(document.querySelector('[role="dialog"]')).toBeNull());
    expect(document.activeElement).toBe(button('Highlight places'));
});

it('offers each category once', () => {
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
    shown = mount(PlaceKinds, { target: document.body });
    button('Highlight places')!.click();
    flushSync();
    const keys = [...document.querySelectorAll('[role="group"] button')].map(key => key.textContent);
    expect(keys.sort()).toEqual(categoryIds.map(id => placeCategories[id].plural).sort());
});
