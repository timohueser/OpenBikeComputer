import { accessSync, existsSync, openSync, readFileSync, readSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';
import { chromium } from 'playwright';
import { PMTiles } from 'pmtiles';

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
export const DIST = new URL('../../../dist/trailview/', import.meta.url).pathname;
const FIXTURE = new URL('./fixture/terrain/', import.meta.url).pathname;
const FEATURES = new URL('./fixture/features/', import.meta.url).pathname;
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.txt': 'text/plain', '.svg': 'image/svg+xml' };
/**
 * The tile service of the planner hosts at `origin`: a function from a path to its answer
 * `{ status, type, body }`, or undefined for a path that the service does not know. The terrain tiles
 * come from the fixture, or from `tiles`, a `planner-dem` MBTiles, and 204 answers an absent tile as
 * the tile service does. With `ground`, a folder of the TrailView bakes, it answers their TileJSON and
 * tiles, and `trailview/rules.json`; `colour` names the folder of the colour variant in it. The feature
 * tiles come from the fixture, or from `features`, a folder of `z/x/y.bin`.
 */
export async function tileService(origin, tiles, ground, colour = 'webp-12', features = FEATURES, archives) {
    const read = tiles?.endsWith('.mbtiles') ? await mbtiles(tiles) : (z, x, y) => {
        const path = join(tiles ?? FIXTURE, `${z}/${x}/${y}.webp`);
        return existsSync(path) ? readFileSync(path) : undefined;
    };
    const layers = archives ?? (ground ? groundLayers(ground, colour) : {});
    const none = { status: 204, body: Buffer.alloc(0) };
    const found = (body, type) => (body ? { status: 200, type, body } : none);
    const json = value => found(Buffer.from(JSON.stringify(value)), 'application/json');
    return async path => {
        if (!layers['trailview-features'] && path === '/trailview-features.json') {
            return json({ tilejson: '3.0.0', tiles: [`${origin}/trailview-features/{z}/{x}/{y}.bin`], minzoom: 8, maxzoom: 13, bounds: [-180, -85, 180, 85], features_format: 5, extent: 16384 });
        }
        const feature = /^\/trailview-features\/(\d+\/\d+\/\d+\.bin)$/.exec(path);
        if (feature && !layers['trailview-features']) {
            const file = join(features, feature[1]);
            return found(existsSync(file) && readFileSync(file), 'application/octet-stream');
        }
        const tile = /^\/terrain\/(\d+)\/(\d+)\/(\d+)\.webp$/.exec(path);
        if (tile) return found(read(...tile.slice(1).map(Number)), 'image/webp');
        if (ground && path === '/trailview/rules.json') return found(readFileSync(join(ground, 'rules.json')), 'application/json');
        const [, name, z, x, y] = /^\/([a-z0-9-]+)(?:\.json|\/(\d+)\/(\d+)\/(\d+))$/.exec(path) ?? [];
        const archive = layers[name];
        if (!archive) return undefined;
        if (z === undefined) {
            const [header, metadata] = await Promise.all([archive.getHeader(), archive.getMetadata()]);
            return json({ ...metadata, minzoom: header.minZoom, maxzoom: header.maxZoom, bounds: [header.minLon, header.minLat, header.maxLon, header.maxLat], tiles: [`${origin}/${name}/{z}/{x}/{y}`] });
        }
        const data = (await archive.getZxy(Number(z), Number(x), Number(y)))?.data;
        return found(data && Buffer.from(data), 'application/octet-stream');
    };
}

/** Answers the planner hosts of `fixture/config.json` in the page with tileService; every other public host is refused. */
export async function routeFixture(page, tiles, ground, colour, features) {
    await routeTiles(page, await tileService('https://tiles.test', tiles, ground, colour, features));
}

async function routeTiles(page, answer) {
    await page.route(url => url.hostname !== '127.0.0.1', async route => {
        const url = new URL(route.request().url());
        const found = url.hostname === 'tiles.test' && await answer(url.pathname);
        if (!found) return route.abort();
        return route.fulfill({ status: found.status, body: found.body, contentType: found.type, headers: { 'access-control-allow-origin': '*' } });
    });
}

/** Serve only the files of an obc data bake. The page must be built without a fixed preview config. */
export async function bakedView(dir) {
    const origin = 'https://tiles.test';
    const bounds = JSON.parse(readFileSync(join(dir, 'bounds.json'), 'utf8'));
    const files = {
        'trailview-features': 'trailview-features.pmtiles',
        'trailview-ground': 'ground.pmtiles',
        ...Object.fromEntries(['q1', 'q2', 'q3', 'q4'].map(q => [`trailview-colour-${q}`, `${q}.pmtiles`])),
    };
    const archives = Object.fromEntries(Object.entries(files).map(([name, file]) => [name, new PMTiles(new FileSource(join(dir, file)))]));
    const answer = await tileService(origin, join(dir, 'terrain.mbtiles'), dir, undefined, undefined, archives);
    accessSync(join(dir, 'rules.json'));
    const active = {
        ...JSON.parse(readFileSync(new URL('./fixture/config.json', import.meta.url), 'utf8')),
        bounds, name: 'Local bake', attribution: '© OpenStreetMap contributors', terrain_attribution: '',
        layers: Object.fromEntries(Object.keys(files).map(name => [name, `${origin}/${name}.json`])),
    };
    return async (page, url) => {
        const catalog = url => url.pathname.endsWith('/planner/catalog.json');
        await routeTiles(page, answer);
        await page.route(catalog, route => route.fulfill({
            json: { format: 1, active }, headers: { 'access-control-allow-origin': '*' },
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
    return Object.fromEntries(Object.entries(files).filter(([, file]) => existsSync(join(dir, file))).map(([name, file]) => [name, new PMTiles(new FileSource(join(dir, file)))]));
}

/** A PMTiles source over a local file. */
class FileSource {
    constructor(path) { this.path = path; this.fd = openSync(path, 'r'); }
    getKey() { return this.path; }
    async getBytes(offset, length) {
        const data = Buffer.alloc(length);
        const read = readSync(this.fd, data, 0, length, offset);
        return { data: data.buffer.slice(data.byteOffset, data.byteOffset + read) };
    }
}

/** The tiles of an MBTiles file, which numbers rows from the south. */
async function mbtiles(file) {
    const { DatabaseSync } = await import('node:sqlite');
    const query = new DatabaseSync(file, { readOnly: true }).prepare('SELECT tile_data FROM tiles WHERE zoom_level = ? AND tile_column = ? AND tile_row = ?');
    return (z, x, y) => {
        const row = query.get(z, x, 2 ** z - 1 - y);
        return row && Buffer.from(row.tile_data);
    };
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
