// The viewer for the variants of a moving view: node serve.mjs [PORT]. Serves the page that this checkout built
// (npm run build:trailview --prefix builder/web) with overlay.js in trailview.html, stills/, and /watts, the watts of
// the whole Mac now (smc.c says how to build the meter).
import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
const ROOT = fileURLToPath(new URL('.', import.meta.url)), PAGE = join(ROOT, '../../work/builds/new/'), port = Number(process.argv[2] ?? 9560);
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css', '.txt': 'text/plain', '.svg': 'image/svg+xml', '.wasm': 'application/wasm', '.webp': 'image/webp', '.png': 'image/png', '.jpg': 'image/jpeg', '.json': 'application/json', '.woff2': 'font/woff2' };
const START = '/trailview.html?lat=46.8160&lon=8.3850&alt=1350&heading=80&pitch=-12&date=2026-08-15&time=15:00';
// The meter counts the whole chip, so beside it goes the time that each other program takes on it (as rig/users.py).
let watts = null, others = null, running = false, movedAt = 0;
const spent = () => new Promise(resolve => execFile('ioreg', ['-r', '-c', 'AGXDeviceUserClient', '-d', '1', '-w0'], { maxBuffer: 1 << 26 }, (error, out = '') => {
    const total = {};
    for (const part of out.split('+-o AGXDeviceUserClient').slice(1)) {
        const who = part.match(/"IOUserClientCreator" = "pid (\d+), ([^"]*)"/); if (!who) continue;
        let ns = 0; for (const m of part.matchAll(/"accumulatedGPUTime"=(\d+)/g)) ns += Number(m[1]);
        total[`${who[1]} ${who[2]}`] = (total[`${who[1]} ${who[2]}`] ?? 0) + ns;
    }
    resolve({ at: performance.now(), total });
}));
let last = null;
const measure = browser => { if (running) return; running = true; execFile(join(ROOT, 'smc'), ['PSTR'], async (error, out) => {
    try { watts = Number(out.split('=')[1]); } catch { watts = null; }
    const now = await spent(); running = false;
    if (last) {
        const rows = Object.entries(now.total).map(([who, ns]) => [who.replace(/^\d+ /, ''), (ns - (last.total[who] ?? 0)) / 1e4 / (now.at - last.at)]).filter(([who]) => !browser.test(who) && !/^WindowServer/.test(who));
        others = { share: Math.round(rows.reduce((a, [, v]) => a + Math.max(v, 0), 0)), who: rows.sort((a, b) => b[1] - a[1])[0]?.[0] ?? '' };
    }
    last = now;
}); };
const browserOf = agent => /Firefox/.test(agent) ? /^(firefox|plugin-cont|Firefox)/i : /Claude/.test(agent) ? /^Claude/ : /Chrome/.test(agent) ? /Chrome|Chromium/ : /^(com.apple.WebKit|Safari)/;
createServer((request, response) => {
    const { pathname, searchParams } = new URL(request.url, 'http://x');
    if (pathname === '/') { response.writeHead(302, { location: START }); return response.end(); }
    if (pathname === '/busy') return response.end(String(performance.now() - movedAt < 15000));
    if (pathname === '/watts') { if (searchParams.get('moving') === '1') movedAt = performance.now(); measure(browserOf(request.headers['user-agent'] ?? '')); response.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' }); return response.end(JSON.stringify({ watts, others })); }
    const path = normalize(decodeURIComponent(pathname)), file = join(path === '/overlay.js' || path.startsWith('/stills') ? ROOT : PAGE, path);
    if (!existsSync(file) || !statSync(file).isFile()) { response.writeHead(404); return response.end(); }
    if (path === '/trailview.html') {
        response.writeHead(200, { 'content-type': TYPES['.html'], 'cache-control': 'no-cache' });
        return response.end(readFileSync(file, 'utf8').replace('</body>', '<script src="/overlay.js"></script></body>'));
    }
    response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'content-length': statSync(file).size, 'cache-control': 'no-cache' });
    createReadStream(file).pipe(response);
}).listen(port, '127.0.0.1', () => console.log(`http://127.0.0.1:${port}/`));
