import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { pack, range } from '../../../test-support/planner/pack.ts';
import { DOWN, errorsOf, launchOptions, looseTiles } from './harness.js';

const json = file => JSON.parse(readFileSync(new URL(file, import.meta.url), 'utf8'));
const budget = json('./request-budget.json');
const origin = 'https://maps.test';
const headers = { 'access-control-allow-origin': '*' };

/** A small format 2 release with the terrain and features of the Engelberg fixture. */
function release() {
    const files = new Map(), objects = new Map();
    const active = json('./fixture/config.json');
    delete active.trailview_rules;
    active.id = 'engelberg';
    function layer(name, dir, metadata) {
        const base = '/releases/' + name + '/maps/';
        const tiles = looseTiles(new URL('./fixture/' + dir, import.meta.url).pathname);
        const zooms = tiles.map(tile => tile.z);
        files.set(base + name + '.json', { tilejson: '3.0.0', bounds: active.bounds,
            minzoom: Math.min(...zooms), maxzoom: Math.max(...zooms), ...metadata });
        const packs = new Map();
        for (const tile of tiles) {
            const { z, x, y } = tile;
            const key = level => [level, x >> (z - level), y >> (z - level)].join('-');
            const level = z >= 9 ? 9 : z >= 7 ? 7 : 0;
            const folder = name === 'terrain' && z === 13 ? 'terrain/13' : name;
            const index = base + 'tiles/' + folder + '/' + key(Math.max(0, level - 2)) + '.json';
            if (!files.has(index)) files.set(index, {});
            const file = key(level) + '.pmtiles';
            const id = index + '/' + file;
            if (!packs.has(id)) packs.set(id, { index, file, tiles: [] });
            packs.get(id).tiles.push({ z, x, y, data: readFileSync(tile.path) });
        }
        for (const { index, file, tiles } of packs.values()) {
            const body = pack(tiles, metadata, dir === 'features');
            const sha256 = createHash('sha256').update(body).digest('hex');
            files.get(index)[file] = { sha256, encoding: 'identity', bytes: body.length, decoded_bytes: body.length };
            objects.set('/objects/' + sha256, { name, body });
        }
        return origin + base + name + '.json';
    }
    active.terrain = layer('terrain', 'terrain', { maxzoom: 12, trailview_maxzoom: 13 });
    active.layers = { 'trailview-features': layer('trailview-features', 'features', { features_format: 6, extent: 16384 }) };
    files.set('/planner/catalog.json', { format: 2, active });
    return { files, objects };
}

// Give this start its own SwiftShader process. Work already queued at the first frame
// can otherwise keep the next test's ground worker waiting on the same GPU process.
test.use({ launchOptions: launchOptions(false) });

test('a cold TrailView start stays inside the request budget of each host', async ({ page }) => {
    const { files, objects } = release();
    const counts = {}, unexpected = [], bodies = new Set(), errors = errorsOf(page);
    page.on('request', request => {
        const url = new URL(request.url());
        if (!url.protocol.startsWith('http')) return;
        counts[url.hostname] = (counts[url.hostname] ?? 0) + 1;
    });
    await page.route(url => url.hostname !== '127.0.0.1', route => {
        const request = route.request(), url = new URL(request.url());
        if (url.origin === origin) {
            if (files.has(url.pathname)) return route.fulfill({ json: files.get(url.pathname), headers });
            const object = objects.get(url.pathname);
            if (object) {
                const asked = request.headers().range;
                // A small pack is read whole.
                const part = asked ? range(object.body, asked) : { status: 200, body: object.body };
                if (!asked?.startsWith('bytes=0-')) bodies.add(object.name);
                return route.fulfill({ ...part, headers: { ...part.headers, ...headers } });
            }
            // The local release is sparse outside the camera's footprint.
            if (/\/tiles\/(?:terrain(?:\/13)?|trailview-features)\/\d+-\d+-\d+\.json$/.test(url.pathname)) return route.fulfill({ status: 404, headers });
        }
        unexpected.push(url.href);
        return route.abort();
    });
    await page.goto('/trailview.html' + DOWN);
    const result = await page.waitForFunction(() => {
        const stats = window.trailView?.stats();
        if (!stats?.drawn) return document.querySelector('.notice')?.textContent;
        window.trailView.destroy();
        return { failed: stats.failed };
    }, null, { timeout: 150_000 });
    console.log('TrailView requests through the first terrain frame', counts);
    expect(await result.jsonValue()).toEqual({ failed: 0 });
    expect(errors).toEqual([]);
    expect(unexpected).toEqual([]);
    expect([...bodies].sort()).toEqual(['terrain', 'trailview-features']);
    expect(Object.keys(counts).sort()).toEqual(Object.keys(budget.limits).sort());
    for (const [host, count] of Object.entries(counts)) expect(count, host + ' vs build ' + budget.build).toBeLessThanOrEqual(budget.limits[host]);
});
