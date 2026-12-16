import { gzipSync } from 'node:zlib';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { validateStyleMin } from '@maplibre/maplibre-gl-style-spec';
import { testConfig } from '../../../test-support/planner/config';
import { plannerConfig, regionPlace } from './config';

afterEach(() => {
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
    vi.resetModules();
});

describe('planner config', () => {
    it('gives the planner map the basemap, assets, terrain and coverage of one release', async () => {
        const { mapStyle } = await import('./map-style');
        for (const theme of ['light', 'dark'] as const) {
            const style = mapStyle(theme, testConfig, 'contours');
            expect(validateStyleMin(style)).toEqual([]);
            expect(style.sources.basemap).toHaveProperty('url', testConfig.basemap);
            expect((style.sources.basemap as { attribution: string }).attribution).toContain(testConfig.attribution);
            expect((style.sources.basemap as { attribution: string }).attribution).toContain(testConfig.landcover_attribution);
            expect(style.glyphs).toBe(testConfig.glyphs);
            expect(style.sprite).toBe(`${testConfig.sprites}/${theme}`);
            for (const source of ['shade', 'contours']) {
                expect(style.sources[source]).toMatchObject({ bounds: testConfig.bounds, attribution: testConfig.terrain_attribution });
            }
        }
    });

    it('gives Leaflet maps the basemap alone, without places, terrain or cycleways', async () => {
        const { basemapStyle } = await import('./map-style');
        for (const theme of ['light', 'dark'] as const) {
            const style = basemapStyle(theme, testConfig);
            expect(validateStyleMin(style)).toEqual([]);
            expect(style.sprite).toMatch(new RegExp(`/${theme}$`));
            expect(Object.keys(style.sources)).toEqual(['basemap']);
            expect(style.layers.map((layer) => layer.id)).not.toContain('pois');
            expect(style.layers.some((layer) => layer.type === 'background')).toBe(true);
            expect(style.layers.every((layer) => !('source' in layer) || layer.source === 'basemap')).toBe(true);
        }
    });

    it('gives the basemap the hill shading, and the contour lines only when asked', async () => {
        const { basemapStyle } = await import('./map-style');
        const shaded = basemapStyle('light', testConfig, 'shade');
        const contoured = basemapStyle('light', testConfig, 'contours');
        for (const style of [shaded, contoured]) expect(validateStyleMin(style)).toEqual([]);
        expect(Object.keys(shaded.sources)).toEqual(['basemap', 'shade']);
        // A page map shows the long credit of the terrain behind its own button, not in the line of the base map.
        expect(contoured.sources.shade).not.toHaveProperty('attribution');
        expect(shaded.layers.filter(layer => 'source' in layer && layer.source !== 'basemap').map(layer => layer.id)).toEqual(['relief']);
        expect(contoured.layers.filter(layer => 'source' in layer && layer.source !== 'basemap').map(layer => layer.id)).toEqual(['relief', 'contour-lines', 'contour-labels']);
    });

    it('refuses a config without a field that the planner reads', () => {
        expect(plannerConfig(testConfig)).toEqual(testConfig);
        const { layers: _, ...withoutLayers } = testConfig;
        for (const [config, field] of [[withoutLayers, 'layers'], [{ ...testConfig, terrain: 'tiles/{z}/{x}/{y}.webp' }, 'terrain'],
            [{ ...testConfig, bounds: [10.5, 47.5, 7.45, 49.85] }, 'bounds'], [{ ...testConfig, areas: [[7, 47, 8]] }, 'areas'],
            [{ ...testConfig, name: '' }, 'name']] as const) {
            expect(() => plannerConfig(config)).toThrow(`invalid fields: ${field}.`);
        }
        expect(() => plannerConfig(undefined)).toThrow('not an object');
    });
});

const CATALOG = 'https://maps.openbikecomputer.com/planner/catalog.json';
const release = (id: string) => ({ ...testConfig, id, routing: `https://api.test/releases/${id}/routing` });

/** The planner modules of a page with no preview config, on a stub catalogue at `at`. */
async function page(catalogs: unknown[], objects: (url: string) => Response = () => new Response('{}'), at = CATALOG) {
    vi.stubEnv('VITE_PLANNER_CONFIG', '');
    // An empty variable reads the published catalogue.
    vi.stubEnv('VITE_PLANNER_CATALOG', at === CATALOG ? '' : at);
    const reload = vi.fn();
    vi.stubGlobal('location', { href: 'https://openbikecomputer.com/plan/', reload });
    const fetch = vi.fn(async (url: string) => url === at ? Response.json(catalogs.length > 1 ? catalogs.shift() : catalogs[0]) : objects(url));
    vi.stubGlobal('fetch', fetch);
    return { fetch, reload, load: () => import('./map-data') };
}

describe('live catalogue', () => {
    it('gives the page the active release of the catalogue', async () => {
        const { load } = await page([{ format: 2, active: release('a'), previous: null }]);
        expect((await load()).config).toEqual(release('a'));
    });

    it('reads the catalogue that VITE_PLANNER_CATALOG names, such as that of obc data serve', async () => {
        const local = 'http://127.0.0.1:8710/planner/catalog.json';
        const { load } = await page([{ format: 2, active: release('a') }], undefined, local);
        expect((await load()).config).toEqual(release('a'));
        const { releaseUrl } = await import('./map-protocol');
        expect(releaseUrl('http://127.0.0.1:8710/releases/a/basemap.json')).toBe('release://127.0.0.1:8710/releases/a/basemap.json');
    });

    it('refuses a catalogue format that it does not know', async () => {
        const { load } = await page([{ format: 0, active: release('a') }]);
        await expect(load()).rejects.toThrow('format that this page does not know');
    });

    it('reads the catalogue again once after no answer, and loads the page again on a new release', async () => {
        const { fetch, reload, load } = await page([{ format: 2, active: release('a') }, { format: 2, active: release('b') }],
            () => { throw new TypeError('Failed to fetch'); });
        await load();
        const { releaseFetch } = await import('./release');
        // No answer is tried five times, 1, 2, 4 and 8 s apart, each with up to half again.
        vi.useFakeTimers({ toFake: ['setTimeout'] });
        const failed = expect(releaseFetch('https://api.test/releases/a/routing/v1/route')).rejects.toThrow(TypeError);
        await vi.advanceTimersByTimeAsync(22_500);
        await failed;
        vi.useRealTimers();
        await vi.waitFor(() => expect(reload).toHaveBeenCalledOnce());
        expect(fetch.mock.calls.filter(([url]) => url === CATALOG)).toHaveLength(2);
    });

    it('shares a catalogue check across missing map blocks and saves the plan before reloading', async () => {
        const { fetch, reload, load } = await page([{ format: 2, active: release('a') }, { format: 2, active: release('b') }],
            () => new Response(null, { status: 404 }));
        await load();
        const { beforeReload } = await import('./release');
        const { releaseProtocol } = await import('./map-protocol');
        let saved!: (ok: boolean) => void;
        const save = vi.fn(() => new Promise<boolean>(resolve => { saved = resolve; }));
        beforeReload(save);
        const tile = (x: number) => releaseProtocol({ url: `release://tiles.test/releases/a/basemap.json/9/${x}/178` }, new AbortController());
        const results = await Promise.all([tile(267), tile(268)]);
        for (const result of results) expect(result.data).toHaveProperty('byteLength', 0);
        await vi.waitFor(() => expect(save).toHaveBeenCalledOnce());
        expect(reload).not.toHaveBeenCalled();
        expect(fetch.mock.calls.filter(([url]) => url === CATALOG)).toHaveLength(2);
        saved(true);
        await vi.waitFor(() => expect(reload).toHaveBeenCalledOnce());
    });

    it('loads the MapLibre objects of the release through the release fetch', async () => {
        const tilejson = { tilejson: '3.0.0' };
        const { fetch, load } = await page([{ format: 2, active: release('a') }], () => Response.json(tilejson));
        await load();
        const { releaseProtocol, releaseUrl } = await import('./map-protocol');
        const url = releaseUrl('https://tiles.test/releases/a/basemap.json');
        expect(url).toBe('release://tiles.test/releases/a/basemap.json');
        expect((await releaseProtocol({ url, type: 'json' }, new AbortController())).data)
            .toEqual({ ...tilejson, tiles: ['release://tiles.test/releases/a/basemap.json/{z}/{x}/{y}'] });
        expect(fetch).toHaveBeenLastCalledWith('https://tiles.test/releases/a/basemap.json', expect.anything());
    });

    it('keeps the page when the active release did not change, or when the plan is not saved', async () => {
        for (const [catalogs, saved] of [[[release('a')], true], [[release('a'), release('b')], false]] as const) {
            vi.resetModules();
            const { fetch, reload, load } = await page(catalogs.map(active => ({ format: 2, active })), () => new Response('', { status: 404 }));
            await load();
            const { beforeReload, releaseFetch } = await import('./release');
            const wait = vi.fn(async () => saved);
            beforeReload(wait);
            await releaseFetch('https://api.test/releases/a/routing/v1/region');
            await vi.waitFor(() => expect(fetch.mock.calls.filter(([url]) => url === CATALOG)).toHaveLength(2));
            await new Promise(resolve => setTimeout(resolve));
            expect(reload).not.toHaveBeenCalled();
            expect(wait).toHaveBeenCalledTimes(saved ? 0 : 1);
        }
    });
});

// Cell-aligned bounds of the cells 9-267-178 and 9-268-178, as the release builder writes them.
const BOUNDS = [7.734375, 47.51720069783939, 9.140625, 47.98992166741417];
const record = (id: number, cells: string[]) => ({ id, kind: 'hiking', name: `Route ${id}`, rank: 1, loop: false,
    length_m: 3000, ascent_m: 10, descent_m: 10, cells, line_udeg: [8000000, 47800000, 100, 100], via: [] });

async function catalog(url: string, files: Record<string, unknown>, trails: object = {}) {
    vi.stubEnv('VITE_PLANNER_CONFIG', JSON.stringify({ ...testConfig, routes: url, bounds: BOUNDS, areas: [BOUNDS], ...trails }));
    const index: Record<string, Record<string, unknown>> = {}, objects = new Map<string, Uint8Array<ArrayBuffer>>();
    for (const [path, file] of Object.entries(files)) {
        const match = /^(.*\/)([79])-(\d+)-(\d+)\.json$/.exec(path);
        if (!match) continue;
        const [, folder, z, x, y] = match;
        const key = folder + `${+z - 4}-${+x >> 4}-${+y >> 4}.json`;
        const sha256 = String(objects.size).padStart(64, '0');
        const bytes = new TextEncoder().encode(JSON.stringify(file));
        const body = new Uint8Array(gzipSync(bytes));
        objects.set(new URL('/objects/' + sha256, path).href, body);
        (index[key] ??= {})[path.slice(folder.length)] = { sha256, encoding: 'gzip', bytes: body.length, decoded_bytes: bytes.length };
    }
    const fetch = vi.fn(async (url: string) => {
        if (objects.has(url)) return new Response(objects.get(url));
        if (url in index) return Response.json(index[url]);
        if (url in files && !/\/[79]-/.test(url)) return Response.json(files[url]);
        return new Response(null, { status: 404 });
    });
    vi.stubGlobal('fetch', fetch);
    return { fetch, ...await import('./map-data') };
}

describe('route catalog cells', () => {
    it('reads a covered grid cell, and never fetches a cell outside the covered set', async () => {
        const tiles = 'https://tiles.example/releases/id/routes/tiles';
        const loop = { ...record(7, ['9-267-178']), loop: true };
        const { fetch, loadRouteCell } = await catalog(`${tiles}/{activity}/{cell}.json`, {
            [`${tiles}/hiking/9-267-178.json`]: { format: 1, routes: [loop] },
            [`${tiles}/hiking/9-268-178.json`]: { format: 1, routes: [] },
        });
        expect(await loadRouteCell('9-267-178', 'hiking')).toEqual([loop]);
        expect(await loadRouteCell('9-268-178', 'hiking')).toEqual([]);
        // These neighbours share only an edge with the bounds.
        for (const cell of ['9-266-178', '9-269-178', '9-267-177', '9-268-179']) expect(await loadRouteCell(cell, 'hiking')).toBeNull();
        expect(fetch).toHaveBeenCalledTimes(3);
    });

    it('never fetches a cell of the bounds between the areas of a release', async () => {
        const tiles = 'https://tiles.example/releases/id/routes/tiles';
        // One area inside the cell 9-267-178 alone.
        const areas = [[7.8, 47.8, 8.0, 47.95]];
        const { fetch, loadRouteCell } = await catalog(`${tiles}/{activity}/{cell}.json`, { [`${tiles}/hiking/9-267-178.json`]: { format: 1, routes: [] } }, { areas });
        expect(await loadRouteCell('9-267-178', 'hiking')).toEqual([]);
        expect(await loadRouteCell('9-268-178', 'hiking')).toBeNull();
        expect(fetch).toHaveBeenCalledTimes(2);
    });

    it('treats a covered cell without a file as an error', async () => {
        const { loadRouteCell } = await catalog('https://tiles.example/routes/tiles/{activity}/{cell}.json', {});
        await expect(loadRouteCell('9-268-178', 'hiking')).rejects.toThrow('Missing route catalog cell');
    });

    it('reads a facts file, and treats a covered cell without one as an error', async () => {
        const tiles = 'https://tiles.example/releases/id/routes/tiles';
        const facts = { format: 1, places: {}, routes: { 7: { paved_pct: 3, big_road_pct: 0, water_pct: 0 } } };
        const { fetch, loadFactsCell } = await catalog(`${tiles}/{activity}/{cell}.json`, { [`${tiles}/facts/9-267-178.json`]: facts }, { facts: `${tiles}/facts/{cell}.json` });
        expect(await loadFactsCell('9-267-178')).toEqual(facts);
        await expect(loadFactsCell('9-268-178')).rejects.toThrow('Missing route catalog cell');
        expect(await loadFactsCell('9-269-178')).toBeNull();
        expect(fetch).toHaveBeenCalledTimes(2);
    });

    it('reads the cells of a regional release from its one region file', async () => {
        const url = 'https://planner.example/routes/freiburg.json';
        const long = { ...record(10, ['9-267-178', '9-268-178', '9-269-178']), stages: [21, 22] };
        const { fetch, loadRouteCell } = await catalog(url, { [url]: { format: 1, routes: [long, record(21, ['9-267-178']), record(22, ['9-268-178', '9-269-178']), { ...record(23, ['9-267-178']), kind: 'mtb' }] } });
        expect((await loadRouteCell('9-267-178', 'hiking'))?.map((route) => route.id)).toEqual([10, 21, 23]);
        expect((await loadRouteCell('9-268-178', 'hiking'))?.map((route) => route.id)).toEqual([10, 22]);
        expect(await loadRouteCell('9-269-178', 'hiking')).toBeNull();
        expect(fetch).toHaveBeenCalledTimes(1);
    });
});

describe('trail files', () => {
    const tiles = 'https://tiles.example/releases/id/routes/tiles';

    it('reads a covered far file and a trail record file', async () => {
        const far = { id: 10, kind: 'hiking', rank: 2, loop: false, length_m: 9e4, ascent_m: 900, far_udeg: [[8000000, 47800000, 100, 100]] };
        const long = { ...record(10, ['9-267-178']), stages: [21, 22], parts: [{ id: 21, end_m: 3000 }] };
        const { fetch, loadTrailCell, loadTrailRecord } = await catalog(`${tiles}/{activity}/{cell}.json`, {
            [`${tiles}/trails/7-66-44.json`]: { format: 1, tolerance_m: 100, trails: [far] },
            [`${tiles}/long/10.json`]: { format: 1, routes: [long] },
        }, { trails: `${tiles}/trails/{cell}.json`, trail: `${tiles}/long/{id}.json` });
        expect(await loadTrailCell('7-66-44')).toEqual([far]);
        // The bounds are in the zoom 7 row 44.
        expect(await loadTrailCell('7-66-45')).toBeNull();
        expect(await loadTrailRecord(10)).toEqual(long);
        expect(fetch).toHaveBeenCalledTimes(3);
    });

    it('fetches nothing for a grid release with no trail files, and reads a trail of a regional release from its region file', async () => {
        const grid = await catalog(`${tiles}/{activity}/{cell}.json`, {});
        expect(await grid.loadTrailCell('7-66-44')).toBeNull();
        expect(await grid.loadTrailRecord(10)).toBeNull();
        expect(grid.fetch).not.toHaveBeenCalled();
        vi.resetModules();
        const url = 'https://planner.example/routes/freiburg.json';
        const long = { ...record(10, ['9-267-178']), stages: [21] };
        const regional = await catalog(url, { [url]: { format: 1, routes: [long, record(21, ['9-267-178'])] } });
        expect(await regional.loadTrailRecord(10)).toEqual(long);
    });
});

describe('region place', () => {
    it('gives the place inside the bounds and on their edge, and nothing outside', () => {
        const bounds: [number, number, number, number] = [7.6, 46.47, 8.95, 47.25];
        expect(regionPlace(bounds, { lng: 8.3, lat: 46.9 })).toEqual([8.3, 46.9]);
        expect(regionPlace(bounds, { lng: 7.6, lat: 47.25 })).toEqual([7.6, 47.25]);
        expect(regionPlace(bounds, { lng: 7.59, lat: 46.9 })).toBeNull();
        expect(regionPlace(bounds, { lng: 8.3, lat: 47.26 })).toBeNull();
    });
});
