// @vitest-environment happy-dom
import { createRawSnippet, flushSync, mount, unmount } from 'svelte';
import { expect, it } from 'vitest';
import TrailViewProfile from './TrailViewProfile.svelte';

it('folds the plot away and back, and its key says what it does next', () => {
    const shown = mount(TrailViewProfile, { target: document.body, props: {
        profile: [{ progress: 0, height: 400 }, { progress: 1, height: 600 }], colours: ['#cc2a93'], total: 5,
        onHover: () => {}, children: createRawSnippet(() => ({ render: () => '<span>Keys</span>' })),
    } });
    const fold = document.querySelector<HTMLButtonElement>('button[aria-controls]')!;
    const plot = () => document.querySelector('[aria-label="Elevation profile of the route"]');
    expect(document.getElementById(fold.getAttribute('aria-controls')!)).not.toBeNull();
    expect(fold.getAttribute('aria-label')).toBe('Hide the elevation profile');
    expect(plot()).not.toBeNull();

    fold.click();
    flushSync();
    expect(fold.getAttribute('aria-label')).toBe('Show the elevation profile');
    expect(plot()).toBeNull();
    expect(document.body.textContent).not.toContain('Keys');
    expect(document.getElementById(fold.getAttribute('aria-controls')!)).not.toBeNull();

    fold.click();
    flushSync();
    expect(fold.getAttribute('aria-label')).toBe('Hide the elevation profile');
    expect(plot()).not.toBeNull();
    unmount(shown);
    document.body.replaceChildren();
});
