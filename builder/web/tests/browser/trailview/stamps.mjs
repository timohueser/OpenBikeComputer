// What the stamps layer of TrailView costs and what it saves. `bake` feeds feature tiles to the bake's stamp program,
// builder/web/scripts/trailview-stamps.mjs, as the step `planner/trailview-stamps` does, writes its nodes as a layer
// and prints its time and its gzip bytes per tile and per km². `serve` bakes the layer of the served tiles, then
// serves the TrailView page, the data and the layer through the shaped link of link.mjs, with the bench page
// `stamps.html`: it loads a view cold with the layer and with none, in turns, and drives on. The results print here.
//
//   node builder/web/tests/browser/trailview/stamps.mjs bake [--features DIR] [--out DIR]
//   node builder/web/tests/browser/trailview/stamps.mjs serve [--host IP] [--mbit 25] [--rtt 40] [--box | --features DIR] [--port 8790] [--open]
//
// --features is a folder of feature tiles `z/x/y.bin` (default: the fixture, whose coarse tiles hold only its box).
// --box serves the bake of box.sh in place of the fixture: its terrain, ground, colour, features and box. serve
// answers on https://HOST:PORT/stamps.html (the page) and PORT + 1 (the tiles), HTTP/2 at --mbit Mbit/s and --rtt ms
// as network.mjs. A browser trusts the certificate once (/cert.cer); --open runs the bench in Playwright's Chromium on
// this machine's GPU, which needs no trust. One device at a time: the server holds the variant of the run.
import { execFileSync, spawn } from 'node:child_process';
import { X509Certificate } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { parseArgs } from 'node:util';
import { gzipSync } from 'node:zlib';
import { EXECUTABLE, GPU } from './harness.js';
import { buildPage, startLink } from './link.mjs';

const HERE = new URL('.', import.meta.url).pathname;
const WEB = new URL('../../..', import.meta.url).pathname;
const REPO = join(WEB, '../..');
const ARTIFACTS = join(WEB, '.artifacts/trailview-stamps');
const { values: a, positionals: [command] } = parseArgs({
    allowPositionals: true,
    options: {
        features: { type: 'string', default: join(HERE, 'fixture/features') }, out: { type: 'string', default: join(ARTIFACTS, 'layer') },
        host: { type: 'string', default: '127.0.0.1' }, port: { type: 'string', default: '8790' }, mbit: { type: 'string', default: '25' }, rtt: { type: 'string', default: '40' },
        box: { type: 'boolean' }, open: { type: 'boolean' },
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
    mkdirSync(out, { recursive: true });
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
    console.log(`stamp version ${version}; the program started in ${(start / 1000).toFixed(1)} s; ${tiles.length} feature tiles of ${features}`);
    console.log('| feature zoom | tiles | ms per tile: mean / max | nodes | kB gzip | kB gzip per tile | bytes per km² of the tiles |');
    console.log('|---|---|---|---|---|---|---|');
    for (const [z, l] of levels) {
        const sum = l.ms.reduce((p, q) => p + q, 0);
        console.log(`| ${z} | ${l.tiles} | ${(sum / l.tiles).toFixed(0)} / ${Math.max(...l.ms).toFixed(0)} | ${l.nodes} | ${(l.gzip / 1e3).toFixed(1)} | ${(l.gzip / 1e3 / l.tiles).toFixed(1)} | ${(l.gzip / l.km2).toFixed(0)} |`);
    }
    return version;
}

/** A self-signed CA certificate for `host`, which a browser trusts once it is installed and trusted in full; kept while it holds. */
function certificate(host) {
    const dir = join(ARTIFACTS, 'cert', host), key = join(dir, 'key.pem'), cert = join(dir, 'cert.pem');
    if (!existsSync(cert) || Date.parse(new X509Certificate(readFileSync(cert)).validTo) < Date.now() + 86_400_000) {
        mkdirSync(dir, { recursive: true });
        // iOS trusts a CA for a server only with serverAuth and for at most 825 days.
        execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '365', '-keyout', key, '-out', cert, '-subj', '/CN=OpenBikeComputer bench',
            '-addext', `subjectAltName=IP:${host}`, '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,digitalSignature,keyEncipherment,keyCertSign',
            '-addext', 'extendedKeyUsage=serverAuth'], { stdio: 'ignore' });
    }
    return { key: readFileSync(key), cert: readFileSync(cert) };
}

/** Prints a device's results as Markdown and keeps them. */
function results(report) {
    const file = join(ARTIFACTS, `results-${Date.now()}.json`);
    mkdirSync(ARTIFACTS, { recursive: true });
    writeFileSync(file, JSON.stringify(report, null, 1));
    console.log(`\n${report.markdown}\n(${file})`);
}

if (command === 'bake') await bake(a.features, a.out);
else if (command === 'serve') {
    // The box and the bake of box.sh, as network.mjs serves them.
    const BOX = '7.60,46.46,8.95,47.25', box = join(process.env.TRAILVIEW_DIR ?? join(homedir(), '.cache/obc/trailview-box'), BOX);
    const data = a.box
        ? { name: `the bake of box.sh, ${box}`, terrain: join(box, 'terrain.mbtiles'), ground: join(box, 'ground'), features: join(box, 'features'), bounds: BOX.split(',').map(Number) }
        : { name: a.features === join(HERE, 'fixture/features') ? 'the fixture' : `the fixture with the features of ${a.features}`, features: a.features, bounds: JSON.parse(readFileSync(join(HERE, 'fixture/config.json'), 'utf8')).bounds };
    const version = await bake(data.features, a.out), port = +a.port, tls = certificate(a.host), dist = join(WEB, 'dist/trailview-stamps');
    buildPage({ web: WEB, tiles: `https://${a.host}:${port + 1}`, bounds: data.bounds, out: dist, layers: ['trailview-stamps'] });
    // The bench's files beside the page, whose probe runs before its scripts.
    for (const file of ['stamps.html', 'stamps-probe.js', 'flights.json']) copyFileSync(join(HERE, file), join(dist, file));
    const html = join(dist, 'trailview.html');
    writeFileSync(html, readFileSync(html, 'utf8').replace('<head>', '<head><script src="./stamps-probe.js"></script>'));
    const bench = JSON.stringify({ data: data.name, link: `${a.mbit} Mbit/s, ${a.rtt} ms` }), empty = { status: 204, headers: {}, body: Buffer.alloc(0) };
    // The page reads the sizes of the layer's answers from another origin, which they allow.
    const store = { 'cache-control': 'no-store', 'timing-allow-origin': '*' };
    let variant = 'none', reported;
    const done = new Promise(resolve => (reported = resolve));
    const read = async stream => {
        const chunks = [];
        for await (const chunk of stream) chunks.push(chunk);
        return Buffer.concat(chunks).toString();
    };
    const link = await startLink({
        dist, ...data, mbit: +a.mbit, rtt: +a.rtt, port, host: a.host, tls, cold: true,
        hook: async (origin, path, stream) => {
            if (origin === 'page' && path === '/bench.json') return { status: 200, headers: { 'content-type': 'application/json', ...store }, body: Buffer.from(bench) };
            if (origin === 'page' && path === '/cert.cer') return { status: 200, headers: { 'content-type': 'application/x-x509-ca-cert' }, body: tls.cert };
            if (origin === 'page' && path === '/variant') {
                variant = await read(stream);
                return empty;
            }
            if (origin === 'page' && path === '/results') {
                results(JSON.parse(await read(stream)));
                reported();
                return empty;
            }
            if (origin !== 'tiles' || !path.startsWith('/trailview-stamps')) return undefined;
            // A release without the layer.
            if (variant !== 'layer') return { status: 404, headers: store, body: Buffer.alloc(0) };
            if (path === '/trailview-stamps.json') {
                const json = { tilejson: '3.0.0', tiles: [`https://${a.host}:${port + 1}/trailview-stamps/{z}/{x}/{y}`], minzoom: 9, maxzoom: 15, stamp_version: version };
                return { status: 200, headers: { 'content-type': 'application/json', ...store }, body: Buffer.from(JSON.stringify(json)) };
            }
            // As the tile service sends a stored node: its gzip bytes with Content-Encoding gzip, and 204 where there is none.
            const file = join(a.out, `${path.slice('/trailview-stamps/'.length)}.bin`);
            return existsSync(file) ? { status: 200, headers: { 'content-type': 'application/octet-stream', 'content-encoding': 'gzip', ...store }, body: readFileSync(file) } : { ...empty, headers: store };
        },
    });
    console.log(`Serving ${data.name} at ${a.mbit} Mbit/s and ${a.rtt} ms: ${link.page}/stamps.html (a browser that is not --open trusts ${link.page}/cert.cer first)`);
    if (a.open) {
        const { chromium } = await import('playwright');
        const browser = await chromium.launch({ executablePath: EXECUTABLE, headless: false, args: [...GPU, link.flag] });
        await (await browser.newPage({ viewport: null })).goto(`${link.page}/stamps.html?auto`);
        await done;
        await browser.close();
        await link.close();
    }
} else throw new Error('Give bake or serve.');
