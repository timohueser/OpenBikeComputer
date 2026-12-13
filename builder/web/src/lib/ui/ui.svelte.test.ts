// @vitest-environment happy-dom
import { createRawSnippet, flushSync, mount, unmount } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import Check from './Check.svelte';
import Segmented from './Segmented.svelte';
import Switch from './Switch.svelte';
import Tabs from './Tabs.svelte';
import Window from './Window.svelte';

let shown: ReturnType<typeof mount> | undefined;
afterEach(() => {
    if (shown) unmount(shown);
    shown = undefined;
    document.body.replaceChildren();
});

it('a switch turns over on a click and gives its state to the binding', () => {
    const props = $state({ checked: false, label: 'Show rides' });
    shown = mount(Switch, { target: document.body, props });
    const toggle = document.querySelector<HTMLButtonElement>('[role="switch"]')!;
    expect(toggle.textContent).toContain('Show rides');
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    toggle.click();
    flushSync();
    expect(toggle.getAttribute('aria-checked')).toBe('true');
    expect(props.checked).toBe(true);
});

it('a window opens as a modal dialog and calls onClose when its button closes it', async () => {
    const onClose = vi.fn();
    const children = createRawSnippet(() => ({ render: () => '<p>Body</p>' }));
    shown = mount(Window, { target: document.body, props: { title: 'Export', onClose, children } });
    flushSync();
    const dialog = document.querySelector('dialog')!;
    expect(dialog.open).toBe(true);
    expect(document.getElementById(dialog.getAttribute('aria-labelledby')!)?.textContent).toBe('Export');
    expect(dialog.textContent).toContain('Body');
    document.querySelector<HTMLButtonElement>('button[aria-label="Close"]')!.click();
    await vi.waitFor(() => expect(onClose).toHaveBeenCalledOnce());
    expect(dialog.open).toBe(false);
});

it('a check box gives its state to the binding', () => {
    const props = $state({ checked: true, label: 'Grade' });
    shown = mount(Check, { target: document.body, props });
    const box = document.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(box.labels?.[0].textContent).toContain('Grade');
    expect(box.checked).toBe(true);
    box.click();
    flushSync();
    expect(props.checked).toBe(false);
});

it('tabs show the chosen tab, and an arrow key chooses and focuses the next one, wrapping at the end', () => {
    const props = $state({ label: 'Planned or recorded', value: 'ridden', options: [{ value: 'planned', label: 'Planned', count: 14 }, { value: 'ridden', label: 'Recorded' }],
        onChange: (value: string) => { props.value = value; } });
    shown = mount(Tabs, { target: document.body, props });
    const tabs = () => [...document.querySelectorAll<HTMLButtonElement>('[role="tablist"] [role="tab"]')];
    expect(tabs().map(tab => [tab.textContent, tab.getAttribute('aria-selected'), tab.tabIndex])).toEqual([['Planned 14', 'false', -1], ['Recorded', 'true', 0]]);
    tabs()[1].focus();
    tabs()[1].dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(props.value).toBe('planned');
    expect(document.activeElement).toBe(tabs()[0]);
});

it('tabs as a title stay tabs, and a count that has not come shows no figure and holds no room', () => {
    const props = $state({ title: true, label: 'Planned or recorded', value: 'planned', onChange: () => {},
        options: [{ value: 'planned', label: 'Planned', count: undefined as number | undefined }, { value: 'ridden', label: 'Recorded', count: 128 }] });
    shown = mount(Tabs, { target: document.body, props });
    const tabs = () => [...document.querySelectorAll('[role="tablist"] [role="tab"]')].map(tab => [tab.textContent?.trim(), tab.getAttribute('aria-selected')]);
    expect(tabs()).toEqual([['Planned', 'true'], ['Recorded 128', 'false']]);
    expect(document.querySelectorAll('[role="tab"]')[0].querySelector('.count')).toBeNull();
    props.options[0].count = 1400;
    flushSync();
    expect(tabs()[0]).toEqual(['Planned 1,400', 'true']);
});

it('an arrow key steps past an option that is off', () => {
    const props = $state({ label: 'Kind', value: 'ride', options: [{ value: 'ride', label: 'Ride' }, { value: 'route', label: 'Planned route', disabled: true }, { value: 'photo', label: 'Photo' }],
        onChange: (value: string) => { props.value = value; } });
    shown = mount(Segmented, { target: document.body, props });
    const radios = [...document.querySelectorAll<HTMLButtonElement>('[role="radio"]')];
    radios[0].focus();
    radios[0].dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(props.value).toBe('photo');
    expect(document.activeElement).toBe(radios[2]);
});
