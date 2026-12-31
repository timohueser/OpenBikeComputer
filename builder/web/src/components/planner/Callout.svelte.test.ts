// @vitest-environment happy-dom
import { createRawSnippet, flushSync, mount, tick, unmount } from 'svelte';
import { afterEach, expect, it } from 'vitest';
import Callout, { type Hint } from './Callout.svelte';

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    shown = undefined;
    document.body.replaceChildren();
});

/** Two buttons, the first with the focus, and the popup opened from it. */
function open() {
    const [opener, other] = ['Opener', 'Other'].map(name => document.body.appendChild(Object.assign(document.createElement('button'), { textContent: name })));
    opener.focus();
    shown = mount(Callout, { target: document.body, props: { label: 'Place', onClose: () => {}, children: createRawSnippet(() => ({ render: () => '<p>Body</p>' })) } });
    flushSync();
    return { opener, other, callout: document.querySelector<HTMLElement>('.callout')! };
}

it('takes the focus in the update that opens it, also when its opener goes, so the next key is its own', async () => {
    const { callout, opener } = open();
    opener.remove();
    await tick();
    expect(document.activeElement).toBe(callout);
});

it('leaves the focus on a control that the rider chose meanwhile', async () => {
    const { other } = open();
    other.focus();
    await tick();
    expect(document.activeElement).toBe(other);
});

it('gives a key to the part that names it, Enter to the amber tile, and leaves a key in a field to the field', () => {
    shown = mount(Callout, { target: document.body, props: { label: 'Point', onClose: () => {}, children: createRawSnippet(() => ({
        render: () => '<div><input><button data-key="Delete">Remove</button><button class="go">Sleep</button></div>' })) } });
    flushSync();
    const callout = document.querySelector<HTMLElement>('.callout')!;
    const clicked: string[] = [];
    callout.querySelectorAll('button').forEach(button => button.addEventListener('click', () => clicked.push(button.textContent!)));
    const press = (target: Element, key: string) => target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
    press(callout.querySelector('input')!, 'Backspace');
    expect(clicked).toEqual([]);
    for (const key of ['Delete', 'Backspace', 'v', 'Enter']) press(callout, key);
    expect(clicked).toEqual(['Remove', 'Remove', 'Sleep']);
});

it('takes Left and Right on itself only while a tile is amber, and keeps them from the map', () => {
    const map = document.body.appendChild(document.createElement('div'));
    const panned: string[] = [];
    map.addEventListener('keydown', event => panned.push(event.key));
    const shifts: number[] = [];
    const mountWith = (html: string) => mount(Callout, { target: map, props: { label: 'Spot', onClose: () => {}, children: createRawSnippet<[Hint | null, number]>((_hint, shift) => ({
        render: () => html, setup: () => { $effect(() => { shifts.push(shift()); }); } })) } });
    shown = mountWith('<div><button class="go">Shape</button><button>Visit</button></div>');
    flushSync();
    const callout = map.querySelector<HTMLElement>('.callout')!;
    const press = (target: Element, key: string) => target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
    press(callout, 'ArrowRight'); flushSync();
    press(callout, 'ArrowLeft'); flushSync();
    press(callout, 'ArrowLeft'); flushSync();
    press(callout.querySelector('button')!, 'ArrowRight'); flushSync();
    expect([shifts, panned]).toEqual([[0, 1, 0, -1], ['ArrowRight']]);
    unmount(shown);
    shown = mountWith('<p>Body</p>');
    flushSync();
    press(map.querySelector('.callout')!, 'ArrowLeft');
    expect(panned).toEqual(['ArrowRight', 'ArrowLeft']);
});
