// The viewer for the variants of a moving view: node serve.mjs [PORT]. Serves the page that this checkout built
// (npm run build:trailview --prefix builder/web) with overlay.js in trailview.html, stills/, and /watts, the graphics chip's watts of
// the last second (meter0.c says how to build the meter).
import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
const ROOT = fileURLToPath(new URL('.', import.meta.url)), PAGE = join(ROOT, '../../../builder/web/dist/trailview/'), port = Number(process.argv[2] ?? 9550);
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css', '.txt': 'text/plain', '.svg': 'image/svg+xml', '.wasm': 'application/wasm', '.webp': 'image/webp', '.png': 'image/png', '.jpg': 'image/jpeg', '.json': 'application/json', '.woff2': 'font/woff2' };
const START = '/trailview.html?lat=46.8160&lon=8.3850&alt=1350&heading=80&pitch=-12&date=2026-08-15&time=15:00';
let watts = null, running = false;
const measure = () => { if (running) return; running = true; execFile(join(ROOT, 'meter0'), ['1', 'live'], (error, out) => { running = false; try { watts = JSON.parse(out).gpuW; } catch { watts = null; } }); };
createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://x');
    if (pathname === '/') { response.writeHead(302, { location: START }); return response.end(); }
    if (pathname === '/watts') { measure(); response.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' }); return response.end(JSON.stringify({ watts })); }
    const path = normalize(decodeURIComponent(pathname)), file = join(path === '/overlay.js' || path.startsWith('/stills') ? ROOT : PAGE, path);
    if (!existsSync(file) || !statSync(file).isFile()) { response.writeHead(404); return response.end(); }
    if (path === '/trailview.html') {
        response.writeHead(200, { 'content-type': TYPES['.html'], 'cache-control': 'no-cache' });
        return response.end(readFileSync(file, 'utf8').replace('</body>', '<script src="/overlay.js"></script></body>'));
    }
    response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'content-length': statSync(file).size, 'cache-control': 'no-cache' });
    createReadStream(file).pipe(response);
}).listen(port, '127.0.0.1', () => console.log(`http://127.0.0.1:${port}/`));
