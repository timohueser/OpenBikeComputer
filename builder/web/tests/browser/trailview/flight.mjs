// Flies scripted paths through the built TrailView page, one frame per step, and prints per flight
// the GPU time per pass, the CPU time, the terrain selection, nodes, triangles and pages, the
// ground plan's meshes, and the requests.
//
//   npm run pretest:trailview --prefix builder/web/tests/browser     # build against the fixture
//   node builder/web/tests/browser/trailview/flight.mjs --gpu [--flights FILE] [--tiles FILE] [--ground DIR] [--colour V] [--features DIR] [--catalog URL] [--cracks N] [--audit N] [--resolve MS] [--query Q]
//
// A pass prints its median, p95 and max over the frames that ran it, their number, and `amortized`,
// its time summed over the flight per frame: the `ground` compute runs only on frames with arriving pages.
//
// --flights is a JSON list of {name, from, to, frames, viewport?}: a view as a query string, the
// lat, lon, heading, pitch and height where the flight ends, the frames between (default:
// flights.json), and the CSS pixels of the page (default 1280 × 800). --tiles serves a
// `planner-dem` MBTiles instead of the fixture, --ground the TrailView bakes of a folder and --colour
// its colour variant, --features a folder of feature tiles `z/x/y.bin`. The stamp line pairs the GPU
// time of each timed frame with that frame's own stamp jobs, as the readback of its timestamps returns
// them frames later: the time per job, the time per job of the frames that stamp near pages only (a
// dense village node is one such page), and the jobs by kind. --cracks N
// draws with the red clear colour and counts the red pixels of every Nth frame as it is, pages in
// flight too: the flight must look down on known terrain. --audit N waits until every Nth frame is
// idle and adds up its invariant audit (`trailView.audit()`). --resolve names the expected median of the
// `resolve` pass, a fixed load per pixel: a flight past RESOLVE_DRIFT_MS prints `valid: false`. --gpu
// draws 2560 × 1600 pixels on the machine's GPU, headless on Linux and in a window on macOS, with exact
// timestamps. Without it SwiftShader draws on the CPU, and its times say nothing about a GPU. A line holds the
// cells whose meshes draw, their triangles and slots in view, and their bytes.
// --catalog answers the page's request for the planner catalogue with the one at URL, as in shoot.mjs.
// --query Q appends `&Q` to the start view of each flight, such as `finest=17`.

import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { launch, redPixels, routeFixture, serve } from './harness.js';

const { values } = parseArgs({
    options: {
        flights: { type: 'string', default: new URL('./flights.json', import.meta.url).pathname },
        tiles: { type: 'string' },
        ground: { type: 'string' },
        colour: { type: 'string' },
        features: { type: 'string' },
        catalog: { type: 'string' },
        cracks: { type: 'string' },
        audit: { type: 'string' },
        resolve: { type: 'string' },
        gpu: { type: 'boolean' },
        query: { type: 'string' },
    },
});
/** The owner's limit: past it, the GPU clock moved or another job ran, and the flight does not count. */
const RESOLVE_DRIFT_MS = 0.02;
const flights = JSON.parse(readFileSync(values.flights, 'utf8'));
const { origin, close } = await serve();
const browser = await launch(values.gpu);
/**
 * Keeps the GPU at its high clock: macOS and the NVIDIA driver lower the clock while a frame leaves the GPU time to spare, so
 * a pass then measures much longer than its work. Before each submit of the engine, a compute load
 * writes the node buffer without a change, so the terrain pass waits for it and never overlaps it. It reaches into the engine, so it lives here and not in the engine.
 */
function heat() {
    const device = window.trailView.gpuState.gpu.device, nodes = window.trailView.terrain.resources.nodes;
    const module = device.createShaderModule({ code: `
@group(0) @binding(0) var<storage, read_write> nodes: array<u32>;
@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3u) {
    var x = f32(id.x) * 1e-6;
    for (var i = 0u; i < 80000u; i++) { x = fma(x, 0.999999, 1e-7); }
    nodes[id.x % 1024u] = nodes[id.x % 1024u] | select(0u, 1u, x < -1.0);
}` });
    const pipeline = device.createComputePipeline({ layout: 'auto', compute: { module, entryPoint: 'main' } });
    const group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: [{ binding: 0, resource: { buffer: nodes } }] });
    const submit = device.queue.submit.bind(device.queue);
    device.queue.submit = buffers => {
        const encoder = device.createCommandEncoder(), pass = encoder.beginComputePass();
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, group);
        pass.dispatchWorkgroups(1024);
        pass.end();
        submit([encoder.finish(), ...buffers]);
    };
}

/** The stamp time per job of each timed frame, once per frame: a readback that no newer one replaced shows in several records. */
function stampLine(frames) {
    const stamped = [...new Map(frames.filter(({ gpu, timed }) => gpu.stamp !== undefined && timed).map(({ gpu, timed }) => [timed.frame, { ms: gpu.stamp, ...timed }])).values()];
    const jobs = ({ near, coarse, masks }) => near + coarse + masks;
    return {
        frames: stamped.length,
        msPerJob: summary(stamped.filter(frame => jobs(frame) > 0).map(frame => frame.ms / jobs(frame))),
        msPerNearJob: summary(stamped.filter(frame => frame.near > 0 && frame.coarse + frame.masks === 0).map(frame => frame.ms / frame.near)),
        jobs: Object.fromEntries(['near', 'coarse', 'masks'].map(kind => [kind, stamped.reduce((sum, frame) => sum + frame[kind], 0)])),
    };
}

const median = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const summary = (list) => {
    const sorted = [...list].sort((a, b) => a - b), at = (q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
    return sorted.length ? { median: +median(list).toFixed(2), p95: +at(0.95).toFixed(2), max: +sorted.at(-1).toFixed(2) } : null;
};
/** A pass that not every frame runs: its times on the frames that ran it, how many, and their sum per frame of the flight. */
const timed = (list, frames) => list.length ? { ...summary(list), frames: list.length, amortized: +(list.reduce((a, b) => a + b, 0) / frames).toFixed(3) } : null;
try {
    for (const flight of flights) {
        const [width, height] = flight.viewport ?? [1280, 800];
        const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
        await routeFixture(page, values.tiles, values.ground, values.colour, values.features);
        // Registered last, so it wins over the fixture's route.
        if (values.catalog) await page.route(url => url.pathname.endsWith('/planner/catalog.json'), async route => route.fulfill({ response: await route.fetch({ url: values.catalog }) }));
        await page.goto(`${origin}/trailview.html${flight.from}${values.cracks ? '&debug=cracks' : ''}${values.query ? `&${values.query}` : ''}`);
        await page.waitForFunction(() => window.trailView, null, { timeout: 60_000 });
        await page.evaluate(() => window.trailView.waitForIdle());
        if (values.cracks) await page.addStyleTag({ content: '#hud { display: none; }' });
        if (values.gpu) await page.evaluate(heat);
        const start = await page.evaluate(() => ({ ...window.trailView.view }));
        const frames = [], red = [], audit = { checks: {}, levels: { lakes: 0, mixed: 0 }, rivers: { checked: 0, rising: 0 }, apron: { checked: 0, differ: 0 }, found: [] };
        const stops = [values.cracks, values.audit].filter(Boolean).map(Number);
        // The frames run in the page, one per display frame, as a rider's flight does: a round trip per
        // frame leaves the GPU idle, and macOS then lowers its clock. Only a crack count or an audit leaves the page.
        for (let i = 0; i <= flight.frames;) {
            const until = Math.min(flight.frames, ...stops.map(n => Math.ceil(i / n) * n));
            frames.push(...await page.evaluate(async ({ start, to, frames, from, until }) => {
                const tv = window.trailView, end = { ...start, ...to }, out = [];
                for (let i = from; i <= until; i++) {
                    const t = i / frames, mix = (a, b) => a + (b - a) * t;
                    // A flight that climbs or sinks changes its height by the same share each frame.
                    const height = start.mode === 'fly' ? start.height * (end.height / start.height) ** t : mix(start.height, end.height);
                    tv.view = { ...start, lat: mix(start.lat, end.lat), lon: mix(start.lon, end.lon), heading: mix(start.heading, end.heading), pitch: mix(start.pitch, end.pitch), height };
                    await tv.nextFrame();
                    const { gpu, timed, cpu, drawn, requests, bytes, terrain, ground } = tv.stats();
                    out.push({ gpu, timed, cpu, drawn, requests, bytes, terrain, ground });
                }
                return out;
            }, { ...flight, start, from: i, until }));
            if (values.cracks && until % Number(values.cracks) === 0) red.push(await redPixels(page));
            if (values.audit && until % Number(values.audit) === 0) {
                const result = await page.evaluate(async () => {
                    await window.trailView.waitForIdle();
                    return window.trailView.audit();
                });
                for (const [name, check] of Object.entries(result.checks)) {
                    const sum = audit.checks[name] ??= { checked: 0, violations: 0, conflicts: 0, junctions: 0, largest: 0, junctionLargest: 0 };
                    for (const key of ['checked', 'violations', 'conflicts', 'junctions']) sum[key] += check[key];
                    for (const key of ['largest', 'junctionLargest']) sum[key] = Math.max(sum[key], check[key]);
                }
                for (const part of ['levels', 'rivers', 'apron']) for (const key of Object.keys(audit[part])) audit[part][key] += result[part][key];
                audit.found.push(...result.found.slice(0, 8 - audit.found.length));
            }
            i = until + 1;
        }
        const passes = [...new Set(frames.flatMap(frame => Object.keys(frame.gpu)))];
        const last = frames.at(-1), stats = await page.evaluate(() => ({ ...window.trailView.stats(), pools: [...window.trailView.stats().pools] }));
        const of = key => frames.map(frame => frame.terrain[key]);
        const ran = pass => frames.map(frame => frame.gpu[pass]).filter(ms => ms !== undefined);
        // A flight with no `resolve` is not valid.
        const valid = Math.abs(median(ran('resolve')) - Number(values.resolve)) <= RESOLVE_DRIFT_MS;
        console.log(JSON.stringify({
            flight: flight.name, adapter: stats.adapter, frames: frames.length,
            ...(values.resolve ? { valid } : {}),
            gpu: Object.fromEntries(passes.map(pass => [pass, timed(ran(pass), frames.length)])),
            stamp: stampLine(frames),
            cpu: summary(frames.map(frame => frame.cpu)), selection: summary(of('selection')),
            nodes: summary(of('nodes')), triangles: summary(of('triangles')), quality: summary(of('quality')),
            pages: { stored: Math.max(...of('resident').map(r => r.stored)), synth: Math.max(...of('resident').map(r => r.synth)), capacity: last.terrain.capacity },
            pieces: { drawn: summary(of('pieces').map(p => p.drawn)), triangles: summary(of('pieces').map(p => p.triangles)), steps: summary(of('pieces').map(p => p.steps)), megabytes: +(last.terrain.pieces.bytes / 2 ** 20).toFixed(1) },
            ground: { wanted: summary(frames.map(frame => frame.ground.wanted)), short: summary(frames.map(frame => frame.ground.shortage)), capacity: last.ground.capacity, colour: last.ground.colour },
            poolMegabytes: Object.fromEntries(stats.pools.map(([pool, bytes]) => [pool, +(bytes / 2 ** 20).toFixed(1)])),
            requests: last.requests, megabytes: +(last.bytes / 2 ** 20).toFixed(2),
            ...(values.cracks ? { redPixels: red } : {}),
            ...(values.audit ? { audit } : {}),
        }));
        await page.close();
    }
} finally {
    await browser.close();
    close();
}
