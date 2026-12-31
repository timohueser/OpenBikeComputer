// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { defaultView } from '../../lib/trailview/view';
import TrailViewConditions from './TrailViewConditions.svelte';

// The card's transition needs an animation that does not play in real time.
Element.prototype.animate = () => ({ cancel() {} }) as unknown as Animation;

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    shown = undefined;
    document.body.replaceChildren();
});

it('keeps the focus on "Today" after a press, so that Escape closes the card and not the window', async () => {
    shown = mount(TrailViewConditions, { target: document.body, props: { view: { ...defaultView([8.3, 47, 8.31, 47.01]), date: '2001-07-01' }, onChange: () => {}, onOverlays: () => {} } });
    const chip = document.querySelector<HTMLButtonElement>('.chip')!;
    chip.click();
    const today = await vi.waitFor(() => {
        const key = [...document.querySelectorAll('button')].find(button => button.textContent === 'Today');
        expect(key).toBeDefined();
        return key!;
    });
    today.focus();
    today.click();
    await vi.waitFor(() => expect(today.getAttribute('aria-disabled')).toBe('true'));
    // A disabled key would drop the focus to the page.
    expect(today.disabled).toBe(false);
    expect(document.activeElement).toBe(today);

    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    today.dispatchEvent(escape);
    // The window closes on an Escape whose default runs.
    expect(escape.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(chip.getAttribute('aria-expanded')).toBe('false'));
    expect(document.activeElement).toBe(chip);
});

it('silences all three overlays and restores the chosen combination', () => {
    const onOverlays = vi.fn();
    shown = mount(TrailViewConditions, { target: document.body, props: {
        view: defaultView([8.3, 47, 8.31, 47.01]), onChange: () => {}, onOverlays,
    } });
    const press = (selector: string) => {
        document.querySelector<HTMLButtonElement>(selector)!.click();
        flushSync();
    };
    press('.chip');
    expect(onOverlays).toHaveBeenLastCalledWith({ peaks: 'point', towns: true, poi: true });
    press('[aria-label="Peaks & passes"] button:last-child');
    press('[role="switch"]');
    press('.overlays .head button');
    expect(onOverlays).toHaveBeenLastCalledWith({ peaks: 'off', towns: false, poi: false });
    press('.overlays .head button');
    expect(onOverlays).toHaveBeenLastCalledWith({ peaks: 'rest', towns: false, poi: true });
});
