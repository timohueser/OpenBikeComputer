import { closeSync, existsSync, openSync, readdirSync, readFileSync, readSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';
import { chromium } from 'playwright';
import { readScene } from './scene.mjs';
import { prefix, readRange } from '../../../test-support/planner/pack.ts';

/** WebGPU on the CPU: SwiftShader draws the same picture as a GPU, slowly. Its times say nothing about a GPU. */
export const SWIFTSHADER = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=swiftshader', '--use-angle=swiftshader', '--use-webgpu-adapter=swiftshader'];
/** A Chromium other than the one Playwright installed, such as /opt/pw-browsers/chromium. */
export const EXECUTABLE = process.env.OBC_CHROMIUM || undefined;
/** WebGPU on the machine's GPU. Chromium on Linux gives no adapter without Vulkan. */
export const GPU = ['--enable-webgpu-developer-features', ...(process.platform === 'linux' ? ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-angle=vulkan', '--ignore-gpu-blocklist'] : [])];
/** Headless WebGPU on macOS needs full Chromium because the headless shell exposes no Metal adapter. */
export function launchOptions(gpu, window = process.platform === 'win32') {
    const channel = gpu && !window && process.platform === 'darwin' && !EXECUTABLE ? 'chromium' : undefined;
    return { executablePath: EXECUTABLE, channel, headless: !(gpu && window), args: gpu ? GPU : SWIFTSHADER };
}
/** With OBC_BROWSER_WS set, closing the browser only disconnects from its Playwright server. */
export function launch(gpu, window) {
    if (process.env.OBC_BROWSER_WS) return chromium.connect(process.env.OBC_BROWSER_WS);
    return chromium.launch(launchOptions(gpu, window));
}

// Down onto the middle of the fixture, so that only known terrain fills the frame and several levels meet.
export const DOWN = '?lat=46.797500&lon=8.415000&heading=20.0&pitch=-60.0&alt=2500.0&date=2026-08-15&time=15:00&weather=sunny';

export const DIST = new URL('../../../dist/trailview/', import.meta.url).pathname;
const FIXTURE = new URL('./fixture/terrain/', import.meta.url).pathname;
const FEATURES = new URL('./fixture/features/', import.meta.url).pathname;
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.txt': 'text/plain', '.svg': 'image/svg+xml' };
// The browser reads every scene through whole archives. Existing PMTiles stay on disk.
function archiveFile(path) {
    const size = statSync(path).size;
    return header => readRange(size, header, (start, end) => {
        const fd = openSync(path, 'r'), body = Buffer.alloc(end - start);
        try {
            if (readSync(fd, body, 0, body.length, start) !== body.length) throw new Error(`Short read of ${path}`);
            return body;
        } finally { closeSync(fd); }
    });
}

/** Expose loose tiles or an MBTiles scene as one PMTiles file without copying its payload into RAM. */
function virtualArchive(rows, read, metadata, gzip) {
    const head = prefix(rows, metadata, gzip);
    let size = head.length;
    for (const row of rows) { row.start = size; size += row.length; }
    return header => readRange(size, header, (start, end) => {
        const chunks = start < head.length ? [head.subarray(start, end)] : [];
        let lo = 0, hi = rows.length;
        while (lo < hi) {
            const mid = (lo + hi) >> 1;
            if (rows[mid].start + rows[mid].length <= start) lo = mid + 1;
            else hi = mid;
        }
        for (let i = lo; i < rows.length && rows[i].start < end; i++) {
            const row = rows[i];
            chunks.push(read(row).subarray(Math.max(0, start - row.start), end - row.start));
        }
        return Buffer.concat(chunks);
    });
}

export function looseTiles(dir) {
    const rows = [];
    for (const file of readdirSync(dir, { recursive: true })) {
        const tile = /^(\d+)[\\/](\d+)[\\/](\d+)\.(bin|webp)$/.exec(file);
        if (!tile) continue;
        const path = join(dir, file);
        rows.push({ z: +tile[1], x: +tile[2], y: +tile[3], path, length: statSync(path).size });
    }
    return rows;
}

export function looseArchive(dir, metadata) {
    return virtualArchive(looseTiles(dir), row => readFileSync(row.path), metadata, !!metadata);
}

async function mbtiles(file) {
    const { DatabaseSync } = await import('node:sqlite');
    const db = new DatabaseSync(file, { readOnly: true });
    const rows = db.prepare('SELECT zoom_level AS z, tile_column AS x, tile_row AS row, length(tile_data) AS length FROM tiles').all();
    for (const tile of rows) tile.y = 2 ** tile.z - 1 - tile.row;
    const query = db.prepare('SELECT tile_data FROM tiles WHERE zoom_level = ? AND tile_column = ? AND tile_row = ?');
    return virtualArchive(rows, tile => query.get(tile.z, tile.x, tile.row).tile_data);
}

export async function sceneFiles(tiles, ground, colour = 'webp-12', features = FEATURES, archives) {
    const layers = archives ?? (ground ? groundLayers(ground, colour) : {});
    layers.terrain = tiles?.endsWith('.mbtiles') ? await mbtiles(tiles) : looseArchive(tiles ?? FIXTURE);
    layers['trailview-features'] ??= looseArchive(features, { features_format: 6, extent: 16384 });
    return (path, header) => {
        if (ground && path === '/trailview/rules.json') return { status: 200, type: 'application/json', body: readFileSync(join(ground, 'rules.json')) };
        const name = /^\/([a-z0-9-]+)\.pmtiles$/.exec(path)?.[1];
        return layers[name]?.(header);
    };
}

/** Refuse all public hosts outside the fixture. */
export async function routeFixture(page, tiles, ground, colour, features) {
    await routeTiles(page, await sceneFiles(tiles, ground, colour, features));
    const active = JSON.parse(readFileSync(new URL('./fixture/config.json', import.meta.url), 'utf8'));
    if (!ground) {
        delete active.layers['trailview-ground'];
        delete active.trailview_rules;
    }
    await page.route('https://maps.test/planner/catalog.json', route => route.fulfill({
        json: { format: 2, active }, headers: { 'access-control-allow-origin': '*' },
    }));
}

async function routeTiles(page, answer) {
    await page.route(url => url.hostname !== '127.0.0.1', async route => {
        const url = new URL(route.request().url());
        const found = url.hostname === 'tiles.test' && await answer(url.pathname, route.request().headers().range);
        if (!found) return route.abort();
        return route.fulfill({ status: found.status, body: found.body, contentType: found.type, headers: { 'access-control-allow-origin': '*', ...found.headers } });
    });
}

/** Serve only the files of an obc data bake. The page must be built without a fixed preview config. */
export async function bakedView(dir, rules) {
    const origin = 'https://tiles.test';
    const { bounds, layers: files } = readScene(dir, rules);
    const archives = Object.fromEntries(Object.entries(files).map(([name, file]) => [name, archiveFile(join(dir, file))]));
    const answer = await sceneFiles(join(dir, 'terrain.mbtiles'), dir, undefined, undefined, archives);
    const active = {
        ...JSON.parse(readFileSync(new URL('./fixture/config.json', import.meta.url), 'utf8')),
        bounds, name: 'Local bake', attribution: '© OpenStreetMap contributors', terrain_attribution: '',
        layers: Object.fromEntries(Object.keys(files).map(name => [name, `${origin}/${name}.pmtiles`])),
    };
    return async (page, url) => {
        const catalog = url => url.pathname.endsWith('/planner/catalog.json');
        await routeTiles(page, (path, header) => rules && path === '/trailview/rules.json'
            ? { status: 200, body: rules, type: 'application/json' } : answer(path, header));
        await page.route(catalog, route => route.fulfill({
            json: { format: 2, active }, headers: { 'access-control-allow-origin': '*' },
        }));
        await Promise.all([
            page.waitForResponse(response => catalog(new URL(response.url())), { timeout: 5000 }).catch(() => {
                throw new Error('No planner catalogue request. Check WebGPU and rebuild TrailView without VITE_PLANNER_CONFIG.');
            }),
            page.goto(url),
        ]);
    };
}

/** The archives of the TrailView bakes in a folder, by their names in the catalogue's `layers`. */
function groundLayers(dir, colour) {
    const files = {
        'trailview-ground': 'ground.pmtiles', 'trailview-canopy': 'trailview-canopy.pmtiles', snow: 'snow.pmtiles',
        ...Object.fromEntries(['q1', 'q2', 'q3', 'q4'].map(name => [`trailview-colour-${name}`, `colour/${colour}/${name}.pmtiles`])),
    };
    return Object.fromEntries(Object.entries(files).filter(([, file]) => existsSync(join(dir, file))).map(([name, file]) => [name, archiveFile(join(dir, file))]));
}

/** The pixels of a screenshot of the page that show the red clear colour of `debug=cracks`. */
export async function redPixels(page) {
    const { rgba } = await screenPixels(page);
    let red = 0;
    for (let i = 0; i < rgba.length; i += 4) if (rgba[i] === 255 && rgba[i + 1] === 0 && rgba[i + 2] === 0) red++;
    return red;
}

/** A screenshot of the page as `{ width, height, rgba }`, its bytes in rows from the top, decoded in the page. */
export async function screenPixels(page) {
    const png = (await page.screenshot()).toString('base64');
    const { width, height, base64 } = await page.evaluate(async png => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
        const context = new OffscreenCanvas(image.width, image.height).getContext('2d');
        context.drawImage(image, 0, 0);
        const rgba = context.getImageData(0, 0, image.width, image.height).data;
        let binary = '';
        for (let i = 0; i < rgba.length; i += 0x8000) binary += String.fromCharCode(...rgba.subarray(i, i + 0x8000));
        return { width: image.width, height: image.height, base64: btoa(binary) };
    }, png);
    return { width, height, rgba: Buffer.from(base64, 'base64') };
}

/** Serves the built page on a free loopback port; resolves to its origin and a close function. */
export async function serve(root = DIST) {
    const server = createServer((request, response) => {
        const path = join(root, normalize(new URL(request.url, 'http://x').pathname));
        if (!path.startsWith(root) || !existsSync(path) || !extname(path)) return response.writeHead(404).end();
        response.writeHead(200, { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
    });
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    return { origin: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

/** Resolves after `waitForIdle()`; rejects after `ms`. */
export const idle = (page, ms) => page.evaluate(ms => Promise.race([
    window.trailView.waitForIdle(),
    new Promise((_, reject) => setTimeout(() => reject(new Error(`not idle after ${ms} ms`)), ms)),
]), ms);

/**
 * Collects page errors and console errors, where the engine reports WebGPU validation errors. A
 * failed resource is left out: the site's icon is absent here, and the engine counts failed tiles.
 */
export function errorsOf(page) {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => message.type() === 'error' && !message.text().startsWith('Failed to load resource') && errors.push(message.text()));
    return errors;
}
