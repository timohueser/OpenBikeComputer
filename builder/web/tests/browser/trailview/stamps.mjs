// What the stamps layer of TrailView costs and what it saves. `bake` feeds feature tiles to the bake's stamp program,
// builder/web/scripts/trailview-stamps.mjs, as the step `planner/trailview-stamps` does, writes its nodes as a layer
// and prints its time and its gzip bytes per tile and per km². `serve` bakes the fixture's layer, then serves the
// TrailView page with the fixture and the layer, and the bench page `stamps.html`: it loads a view cold, once with
// the layer and once with none, in turns, and drives on. The results of each device print here.
//
//   node builder/web/tests/browser/trailview/stamps.mjs bake [--features DIR] [--out DIR]
//   node builder/web/tests/browser/trailview/stamps.mjs serve [--host IP] [--port 8790] [--open [--gpu] [--query Q]]
//
// --features is a folder of feature tiles `z/x/y.bin` (default: the fixture). serve answers on
// http://127.0.0.1:PORT/stamps.html; with --host, also on https://IP:PORT/stamps.html for a phone on the same Wi-Fi,
// with a certificate that the phone trusts once (/cert.cer). --open runs the bench page in Playwright's Chromium,
// SwiftShader or with --gpu the machine's GPU, with the bench parameters Q (`runs=3&tier=phone`), and exits with
// its results. On Linux without a display, start it under `xvfb-run -a`: headless Chromium presents no WebGPU canvas.
import { execFileSync, spawn } from 'node:child_process';
import { X509Certificate } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createSecureServer } from 'node:https';
import { dirname, extname, join, normalize } from 'node:path';
import { parseArgs } from 'node:util';
import { gzipSync } from 'node:zlib';
import { EXECUTABLE, GPU, SWIFTSHADER, tileService } from './harness.js';
import { buildPage } from './link.mjs';

const HERE = new URL('.', import.meta.url).pathname;
const WEB = new URL('../../..', import.meta.url).pathname;
const REPO = join(WEB, '../..');
const ARTIFACTS = join(WEB, '.artifacts/trailview-stamps');
const { values: a, positionals: [command] } = parseArgs({
    allowPositionals: true,
    options: {
        features: { type: 'string', default: join(HERE, 'fixture/features') }, out: { type: 'string', default: join(ARTIFACTS, 'layer') },
        host: { type: 'string' }, port: { type: 'string', default: '8790' }, open: { type: 'boolean' }, gpu: { type: 'boolean' }, query: { type: 'string', default: '' },
    },
});

/** The area of tile z/x/y in km². */
function km2(z, x, y) {
    const lat = j => Math.atan(Math.sinh(Math.PI * (1 - 2 * j / 2 ** z)));
    return 6371.0088 ** 2 * (2 * Math.PI / 2 ** z) * (Math.sin(lat(y)) - Math.sin(lat(y + 1)));
}

/**
 * Runs the stamp program over the tiles of `features` in the order of the step, writes each node gzipped as the step
 * stores it to `out/z/x/y.bin` and the stamp version to `out/stamp_version`, and prints per zoom of the feature
 * tiles the program's time and the bytes of the nodes. The program works on one thread.
 */
async function bake(features, out) {
    const tiles = readdirSync(features).map(Number).sort((p, q) => p - q).flatMap(z => readdirSync(join(features, String(z))).map(Number).sort((p, q) => p - q)
        .flatMap(x => readdirSync(join(features, `${z}/${x}`)).map(name => [z, x, parseInt(name, 10)]).sort((p, q) => p[2] - q[2])));
    rmSync(out, { recursive: true, force: true });
    // The step's command (STAMP of host/obc-trailview-features/src/stamps.rs), from the repository root.
    const child = spawn('node', ['--max-old-space-size=1024', 'builder/web/scripts/trailview-stamps.mjs'], { cwd: REPO, stdio: ['pipe', 'pipe', 'inherit'] });
    const exited = new Promise(resolve => child.on('exit', resolve));
    const output = child.stdout[Symbol.asyncIterator]();
    let held = Buffer.alloc(0);
    const read = async n => {
        while (held.length < n) {
            const { value, done } = await output.next();
            if (done) throw new Error('the stamp program ended; its errors are above');
            held = Buffer.concat([held, value]);
        }
        const bytes = held.subarray(0, n);
        held = held.subarray(n);
        return bytes;
    };
    const started = performance.now();
    const version = (await read((await read(4)).readUInt32LE())).toString();
    const start = performance.now() - started, levels = new Map();
    for (const [z, x, y] of tiles) {
        const body = readFileSync(join(features, `${z}/${x}/${y}.bin`)), head = Buffer.alloc(13);
        head.writeUInt8(z);
        [x, y, body.length].forEach((word, i) => head.writeUInt32LE(word, 1 + 4 * i));
        const t0 = performance.now();
        child.stdin.write(Buffer.concat([head, body]));
        const nodes = [];
        for (let n = (await read(4)).readUInt32LE(); n > 0; n--) {
            const place = await read(13);
            nodes.push([place, await read(place.readUInt32LE(9))]);
        }
        const level = levels.get(z) ?? levels.set(z, { tiles: 0, ms: [], nodes: 0, gzip: 0, km2: 0 }).get(z);
        level.ms.push(performance.now() - t0);
        for (const [place, bytes] of nodes) {
            // As the step stores a node (pmtiles::gzip, level 9).
            const packed = gzipSync(bytes, { level: 9 }), file = join(out, `${place.readUInt8(0)}/${place.readUInt32LE(1)}/${place.readUInt32LE(5)}.bin`);
            mkdirSync(dirname(file), { recursive: true });
            writeFileSync(file, packed);
            level.gzip += packed.length;
        }
        Object.assign(level, { tiles: level.tiles + 1, nodes: level.nodes + nodes.length, km2: level.km2 + km2(z, x, y) });
    }
    child.stdin.end();
    await exited;
    writeFileSync(join(out, 'stamp_version'), version);
    const ms = list => [...list].sort((p, q) => p - q);
    console.log(`stamp version ${version}; the program started in ${(start / 1000).toFixed(1)} s; ${tiles.length} feature tiles of ${features}`);
    console.log('| feature zoom | tiles | ms per tile: median / max | ms in all | nodes | kB gzip | kB gzip per tile | bytes per km² of the tiles |');
    console.log('|---|---|---|---|---|---|---|---|');
    for (const [z, l] of levels) {
        const sorted = ms(l.ms), sum = l.ms.reduce((p, q) => p + q, 0);
        console.log(`| ${z} | ${l.tiles} | ${sorted[sorted.length >> 1].toFixed(0)} / ${sorted.at(-1).toFixed(0)} | ${sum.toFixed(0)} | ${l.nodes} | ${(l.gzip / 1e3).toFixed(1)} | ${(l.gzip / 1e3 / l.tiles).toFixed(1)} | ${(l.gzip / l.km2).toFixed(0)} |`);
    }
    return version;
}

/** A self-signed CA certificate for `host`, which iOS trusts once it is installed and trusted in full. One that names the host is kept. */
function certificate(host) {
    const dir = join(WEB, '.artifacts/phone/cert'), key = join(dir, 'key.pem'), cert = join(dir, 'cert.pem');
    if (!existsSync(cert) || !new X509Certificate(readFileSync(cert)).subjectAltName?.includes(host)) {
        mkdirSync(dir, { recursive: true });
        // iOS trusts a CA for a server only with serverAuth and for at most 825 days.
        execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '365', '-keyout', key, '-out', cert, '-subj', '/CN=OpenBikeComputer bench',
            '-addext', `subjectAltName=IP:${host}`, '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,digitalSignature,keyEncipherment,keyCertSign',
            '-addext', 'extendedKeyUsage=serverAuth'], { stdio: 'ignore' });
    }
    return { key: readFileSync(key), cert: readFileSync(cert) };
}

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.json': 'application/json', '.svg': 'image/svg+xml', '.txt': 'text/plain', '.wasm': 'application/wasm' };
const PROBE = '<script src="./stamps-probe.js"></script>';

/**
 * One origin: the page built against it, the fixture, the baked layer unless the request's cookie says `stamps=none`,
 * and the bench; with `cert`, the certificate of a LAN origin.
 */
async function origin(url, layer, version, results, cert) {
    const dist = join(WEB, 'dist/trailview-stamps', new URL(url).hostname);
    const bounds = JSON.parse(readFileSync(join(HERE, 'fixture/config.json'), 'utf8')).bounds;
    buildPage({ web: WEB, tiles: url, bounds, out: dist, layers: ['trailview-stamps'] });
    const fixture = await tileService(url, undefined, undefined, undefined, undefined);
    const send = (response, status, type, body, headers = {}) => response.writeHead(status, { 'content-type': type, ...headers }).end(body);
    return async (request, response) => {
        const path = normalize(decodeURIComponent(new URL(request.url, url).pathname));
        if (request.method === 'POST' && path === '/results') {
            const chunks = [];
            for await (const chunk of request) chunks.push(chunk);
            results(JSON.parse(Buffer.concat(chunks).toString()));
            return send(response, 204, 'text/plain', '');
        }
        if (path === '/stamps.html' || path === '/stamps-probe.js' || path === '/flights.json') return send(response, 200, TYPES[extname(path)], readFileSync(join(HERE, path)), { 'cache-control': 'no-store' });
        if (cert && path === '/cert.cer') return send(response, 200, 'application/x-x509-ca-cert', cert);
        // The data never stays in the browser's cache, so each run loads cold.
        const data = { 'cache-control': 'no-store', 'access-control-allow-origin': '*' };
        if (path.startsWith('/trailview-stamps')) {
            if (/(?:^|;\s*)stamps=none/.test(request.headers.cookie ?? '')) return send(response, 404, 'text/plain', '', data);
            if (path === '/trailview-stamps.json') {
                return send(response, 200, 'application/json', JSON.stringify({ tilejson: '3.0.0', tiles: [`${url}/trailview-stamps/{z}/{x}/{y}`], minzoom: 9, maxzoom: 15, stamp_version: version }), data);
            }
            const file = join(layer, `${path.slice('/trailview-stamps/'.length)}.bin`);
            // As the tile service sends a stored tile: its gzip bytes with Content-Encoding gzip; 204 where there is none.
            return existsSync(file) ? send(response, 200, 'application/octet-stream', readFileSync(file), { ...data, 'content-encoding': 'gzip' }) : send(response, 204, 'text/plain', '', data);
        }
        const found = await fixture(path);
        if (found) {
            const gzip = found.body[0] === 0x1f && found.body[1] === 0x8b;
            return send(response, found.status, found.type ?? 'application/octet-stream', found.body, { ...data, ...(gzip && { 'content-encoding': 'gzip' }) });
        }
        const file = join(dist, path === '/' ? 'trailview.html' : path);
        if (!file.startsWith(dist) || !existsSync(file) || !extname(file)) return send(response, 404, 'text/plain', '', data);
        const body = readFileSync(file);
        send(response, 200, TYPES[extname(file)] ?? 'application/octet-stream', extname(file) === '.html' ? body.toString().replace('<head>', `<head>${PROBE}`) : body);
    };
}

/** Prints a device's results as Markdown and keeps them. */
function results(report) {
    const file = join(ARTIFACTS, `results-${Date.now()}.json`);
    writeFileSync(file, JSON.stringify(report, null, 1));
    console.log(`\n${report.markdown}\n(${file})`);
}

if (command === 'bake') await bake(a.features, a.out);
else if (command === 'serve') {
    const layer = a.out, version = await bake(join(HERE, 'fixture/features'), layer), port = +a.port;
    let done;
    const finished = new Promise(resolve => (done = resolve));
    const report = r => { results(r); done(); };
    const loopback = `http://127.0.0.1:${port}`;
    const local = await origin(loopback, layer, version, report);
    createServer(local).listen(port, '127.0.0.1');
    console.log(`On this machine: ${loopback}/stamps.html`);
    if (a.host) {
        const lan = `https://${a.host}:${port}`;
        const tls = certificate(a.host);
        createSecureServer(tls, await origin(lan, layer, version, report, tls.cert)).listen(port, a.host);
        console.log(`On a phone on this Wi-Fi: ${lan}/stamps.html (the first time: ${lan}/cert.cer, install it, trust it in full)`);
    }
    if (a.open) {
        const { chromium } = await import('playwright');
        const browser = await chromium.launch({ executablePath: EXECUTABLE, headless: false, args: a.gpu ? GPU : SWIFTSHADER });
        const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
        await page.goto(`${loopback}/stamps.html?auto&${a.query}`);
        await finished;
        await browser.close();
        process.exit(0);
    }
} else throw new Error('Give bake or serve.');
