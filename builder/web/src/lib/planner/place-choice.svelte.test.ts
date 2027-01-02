// @vitest-environment happy-dom
import { beforeEach, expect, it, vi } from 'vitest';

const stored = new Map<string, string>();
beforeEach(() => {
    stored.clear();
    vi.stubGlobal('localStorage', { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value) });
    vi.resetModules();
});

/** The module as a page load finds it, with `value` in the storage. */
async function load(value?: string) {
    vi.resetModules();
    if (value !== undefined) stored.set('obc-planner-places', value);
    return import('./place-choice.svelte');
}

it('reads a stored highlight, and takes none from a value that it cannot read', async () => {
    expect((await load()).placeChoice).toEqual({ highlight: null });
    for (const value of ['not json', 'null', '[1]', JSON.stringify({ highlight: 'casino' })]) expect((await load(value)).placeChoice).toEqual({ highlight: null });
    expect((await load(JSON.stringify({ highlight: 'food' }))).placeChoice).toEqual({ highlight: 'food' });
});

it('highlights one kind at a time, ends the highlight on the second call, and stores each change', async () => {
    const { placeChoice, toggleHighlight } = await load();
    for (const [kind, highlight] of [['hotel', 'hotel'], ['water', 'water'], ['water', null]] as const) {
        toggleHighlight(kind);
        expect(placeChoice).toEqual({ highlight });
        expect(JSON.parse(stored.get('obc-planner-places')!)).toEqual({ highlight });
    }
});

it('takes the change of another tab', async () => {
    const { placeChoice } = await load();
    stored.set('obc-planner-places', JSON.stringify({ highlight: 'water' }));
    window.dispatchEvent(new StorageEvent('storage', { key: 'obc-planner-places' }));
    expect(placeChoice.highlight).toBe('water');
});
