// Keeps one headless browser with the Mac's GPU open and takes commands on SERVE, so that one load serves many measurements.
//   node rig.mjs            POST /run BODY      runs a function body in the page
//                           POST /open QUERY    opens a page of work/builds: "new/trailview.html?lat=…"
//                           POST /shot FILE     saves the canvas
//                           POST /meter {"s":20,"label":"…"}   power of the Mac, and of this browser's processes
//                           GET  /net, /quit
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { serve } from './serve.mjs';
const require = createRequire(new URL('../../../builder/web/tests/browser/package.json', import.meta.url));
const { chromium } = require('playwright');
const here = fileURLToPath(new URL('.', import.meta.url));
const W = +(process.env.W ?? 1512), H = +(process.env.H ?? 858), DPR = +(process.env.DPR ?? 2), port = +(process.env.SERVE ?? 9541);
const { origin } = await serve(+(process.env.PAGES ?? 9542));
const context = await chromium.launchPersistentContext(process.env.PROFILE ?? `${here}../../work/profile`, {
    executablePath: process.env.OBC_CHROMIUM, headless: true, viewport: { width: W, height: H }, deviceScaleFactor: DPR,
    args: ['--headless=new', '--enable-webgpu-developer-features', '--disk-cache-size=1500000000', ...(process.env.ARGS ? process.env.ARGS.split(' ') : [])],
});
const page = context.pages()[0] ?? await context.newPage();
page.setDefaultTimeout(180000);
const net = { requests: 0, cached: 0, bytes: 0, bad: [] };
page.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') console.log('page', m.type(), m.text().slice(0, 400)); });
page.on('pageerror', e => console.log('page threw', String(e).slice(0, 400)));
context.on('response', r => { const u = r.url(); if (!u.startsWith(origin)) { net.requests++; if (r.status() >= 400) net.bad.push([r.status(), u.slice(-60)]); } });

await context.addInitScript(() => { const x = new XMLHttpRequest(); x.open('GET', '/hook.js?' + Date.now(), false); x.send(); if (x.status === 200) (0, eval)(x.responseText); });
const lib = () => ['page', 'flights', 'variant', 'grab'].map(name => readFileSync(`${here}${name}.js`, 'utf8')).join('\n');
// The changed shaders of vars1.py or vars2.py; without the file none.
let vars = () => { const file = process.env.VARS ?? `${here}vars.json`; return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {}; };
createServer(async (request, response) => {
    let body = ''; for await (const part of request) body += part;
    const say = value => response.end((typeof value === 'string' ? value : JSON.stringify(value)) + '\n');
    try {
        if (request.url === '/open') {
            writeFileSync(`${here}../../work/builds/hook.js`, `window.__VAR = ${JSON.stringify(vars())};\n${readFileSync(`${here}hook.js`, 'utf8')}`);
            await page.goto(`${origin}/${body}`);
            await page.waitForFunction(() => window.trailView, null, { timeout: 120000 });
            await page.addStyleTag({ content: '#hud, #credits { display: none !important; }' });
            await page.evaluate(lib());
            say('open');
        } else if (request.url === '/lib') { await page.evaluate(lib()); say('ok'); }
        else if (request.url === '/shot') { await page.screenshot({ path: body }); say('ok'); }
        // {"dir":"…","as":"name", …of frames()}: saves the frames as dir/name-KEY.png
        else if (request.url === '/frames') {
            const { dir, as, js = '', ...job } = JSON.parse(body);
            const got = await page.evaluate(`(async()=>{${js}; return await frames(${JSON.stringify(job)})})()`);
            for (const [k, data] of Object.entries(got)) writeFileSync(`${dir}/${as}-${k}.png`, Buffer.from(data, 'base64'));
            say(Object.keys(got).join(' '));
        }
        else if (request.url === '/net') { say(net); }
        else if (request.url === '/meter') {
            const { s, label } = JSON.parse(body);
            execFile(`${here}../viewer/meter0`, [String(s), label], { env: { ...process.env, ROOT: String(process.pid) } }, (error, out) => say(error ? String(error) : out.trim()));
        } else if (request.url === '/quit') { say('bye'); await context.close(); process.exit(); }
        else say(await page.evaluate(`(async()=>{${body}\n})()`) ?? null);
    } catch (error) { say('ERR ' + String(error).slice(0, 1500)); }
}).listen(port, '127.0.0.1', () => console.log('ready', origin));
