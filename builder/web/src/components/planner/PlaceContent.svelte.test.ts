// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from 'svelte';
import { expect, it, vi } from 'vitest';
import PlaceContent from './PlaceContent.svelte';
import { settings, updateSettings } from '../../lib/settings/settings.svelte';

it('keeps the short article and source credits readable when an online photo is unavailable', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Offline')));
    const component = mount(PlaceContent, { target: document.body, props: { name: 'Castle', content: {
        default_language: 'en', variants: [{ language: 'en', text_pages: ['A castle above the valley.'], attribution: {
            source_url: 'https://en.wikipedia.org/?oldid=42', revision: '42', license_url: 'https://creativecommons.org/licenses/by-sa/4.0/',
        } }], photo: { source_url: 'https://commons.wikimedia.org/?oldid=7', revision: '7', license_url: 'https://creativecommons.org/licenses/by/4.0/',
            online_url: null, credit: ['Castle', 'Artist', 'CC BY 4.0', 'Commons'] },
    } } });
    try {
        await tick(); await Promise.resolve(); await tick();
        expect(document.body.textContent).toContain('A castle above the valley.');
        expect(document.body.textContent).toContain('Photo unavailable. Photos need an internet connection.');
        expect(document.body.textContent).toContain('Artist');
        expect(document.querySelector('a')?.href).toBe('https://en.wikipedia.org/?oldid=42');
        expect([...document.querySelectorAll('a')].find(a => a.textContent === 'Photo source')?.href).toBe('https://commons.wikimedia.org/?oldid=7');
        expect(document.querySelector('img')).toBeNull();
        expect(fetch).not.toHaveBeenCalled();
    } finally { await unmount(component); vi.unstubAllGlobals(); document.body.replaceChildren(); }
});

it('sends nothing to Wikimedia before the rider asks for the photo, and loads each photo after "Always show photos"', async () => {
    const thumb = (name: string) => `https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/${name}.jpg/500px-${name}.jpg`;
    const content = (name: string, page: number) => ({ default_language: 'en', variants: [], photo: {
        source_url: `https://commons.wikimedia.org/?curid=${page}`, revision: '7', license_url: 'https://creativecommons.org/licenses/by/4.0/',
        online_url: thumb(name), file_identity: { filename: `File:${name}.jpg`, page_id: page }, page_revision: 7,
        file_revision: { timestamp: '2020-01-01T00:00:00Z', sha1: 'abc' }, credit: [name, 'Artist', 'CC BY 4.0', 'Commons'] as [string, string, string, string] } });
    const fetch = vi.fn(async (url: URL) => {
        const page = Number(url.searchParams.get('pageids')), name = page === 1 ? 'Castle' : 'Bridge';
        return new Response(JSON.stringify({ query: { pages: [{ pageid: page, lastrevid: 7, title: `File:${name}.jpg`,
            imageinfo: [{ timestamp: '2020-01-01T00:00:00Z', sha1: 'abc', thumburl: thumb(name) }] }] } }));
    });
    vi.stubGlobal('fetch', fetch);
    const button = (label: string) => [...document.querySelectorAll('button')].find(button => button.textContent === label)!;
    const props = $state({ name: 'Castle', content: content('Castle', 1) });
    const component = mount(PlaceContent, { target: document.body, props });
    try {
        await tick();
        expect(fetch).not.toHaveBeenCalled();
        expect(document.body.textContent).toContain('Wikimedia Commons in the USA');
        button('Show photo').click();
        await vi.waitFor(() => expect(document.querySelector('img')?.src).toBe(thumb('Castle')));
        expect(fetch.mock.calls[0][0].hostname).toBe('commons.wikimedia.org');
        // The photo of the next place is asked for again.
        Object.assign(props, { name: 'Bridge', content: content('Bridge', 2) });
        flushSync();
        expect(document.querySelector('img')).toBeNull();
        expect(fetch).toHaveBeenCalledTimes(1);
        button('Always show photos').click();
        await vi.waitFor(() => expect(document.querySelector('img')?.src).toBe(thumb('Bridge')));
        expect(settings.photos).toBe('always');
    } finally { await unmount(component); updateSettings({ photos: 'ask' }); vi.unstubAllGlobals(); document.body.replaceChildren(); }
});
