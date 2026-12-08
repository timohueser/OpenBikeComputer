// PROTOTYPE (#4054): the GPU time of the main pass per set of water switches, on one loaded view.
//
//   node prototype-water-time.mjs --page DIR --views FILE --only NAME,… [--variants 'name=spec;…'] [--rounds 3] [--frames 120] [--base DIR]
//
// The view sways by half a degree so that every frame draws. The variants take turns, `rounds` times: the GPU's
// clock moves between runs, so only variants measured in turn compare. `wide` shapes the lake beds at the start and
// is not timed here: it changes no shader of the frame. --base DIR times the page of another build (the code before
// the prototype) on the same view, in turn with the first variant.
import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { chromium } from 'playwright';
import { GPU, serve } from './harness.js';

const { values } = parseArgs({
    options: {
        page: { type: 'string' },
        base: { type: 'string' },
        views: { type: 'string' },
        only: { type: 'string' },
        variants: { type: 'string', default: 'before=;waves=waves;shore=waves,shore;horizon=waves,shore,horizon;mirror=waves,shore,mirror;march=waves,shore,mirror,march;all2=all2' },
        fixed: { type: 'boolean', default: false },
        rounds: { type: 'string', default: '3' },
        frames: { type: 'string', default: '120' },
    },
});
const variants = values.variants.split(';').map(text => text.split('=')).map(([name, spec = '']) => ({ name, spec }));
const views = JSON.parse(readFileSync(values.views, 'utf8')).filter(({ name }) => !values.only || values.only.split(',').includes(name));
const dir = path => (path.endsWith('/') ? path : `${path}/`);
const served = [await serve(dir(values.page)), ...(values.base ? [await serve(dir(values.base))] : [])];
const browser = await chromium.launch({ channel: 'chromium', headless: true, args: GPU });
const median = list => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];

/** As `heat` of flight.mjs: a compute load before each submit keeps the GPU at its high clock. */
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

/** The median GPU times of the main pass and the resolve over `frames` swaying frames. */
const run = (page, spec, frames) => page.evaluate(async ({ spec, frames }) => {
    const tv = window.trailView, start = { ...tv.view }, terrain = [], resolve = [];
    tv.setWater?.(spec);
    for (let i = 0; i < frames + 20; i++) {
        tv.view = { ...start, heading: start.heading + 0.5 * Math.sin(i * 0.1) };
        await tv.nextFrame();
        const { gpu } = tv.stats();
        if (i >= 20 && gpu.terrain !== undefined) terrain.push(gpu.terrain);
        if (i >= 20 && gpu.resolve !== undefined) resolve.push(gpu.resolve);
    }
    tv.view = start;
    const median = list => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
    return { terrain: median(terrain), resolve: median(resolve) };
}, { spec, frames });

// As WATER_SWITCHES and WATER_SETS of engine.ts.
const SWITCHES = ['waves', 'shore', 'horizon', 'mirror', 'march', 'bands', 'wide'];
const SETS = { all1: ['waves', 'shore', 'horizon'], all2: ['waves', 'shore', 'horizon', 'mirror'], all3: ['waves', 'shore', 'horizon', 'mirror', 'bands', 'wide'] };
const bits = spec => spec.split(',').flatMap(name => SETS[name] ?? [name]).reduce((sum, name) => sum | (SWITCHES.includes(name) ? 1 << SWITCHES.indexOf(name) : 0), 0);

async function open(origin, view) {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2 });
    await page.goto(`${origin}/trailview.html${view}`);
    await page.waitForFunction(() => window.trailView, null, { timeout: 180_000 });
    await page.evaluate(() => window.trailView.waitForIdle());
    await page.evaluate(heat);
    return page;
}

try {
    for (const { name, view } of views) {
        // The turns of a round: the other build first, then each variant, on its own page with --fixed.
        const turns = [];
        if (served[1]) turns.push({ variant: 'develop', page: await open(served[1].origin, view), spec: '' });
        const shared = values.fixed ? null : await open(served[0].origin, view);
        for (const { name: variant, spec } of variants) turns.push({ variant, page: shared ?? await open(served[0].origin, `${view}&waterfixed=${bits(spec)}`), spec });
        const pages = [...new Set(turns.map(turn => turn.page))];
        const times = {};
        let front = null;
        for (let round = 0; round < Number(values.rounds); round++) {
            for (const { variant, page, spec } of turns) {
                if (front !== page) await page.bringToFront();
                front = page;
                (times[variant] ??= []).push(await run(page, spec, Number(values.frames)));
            }
        }
        const first = Object.keys(times)[0], base = median(times[first].map(t => t.terrain));
        console.log(JSON.stringify({
            view: name,
            ms: Object.fromEntries(Object.entries(times).map(([variant, list]) => [variant, { terrain: +median(list.map(t => t.terrain)).toFixed(3), delta: +(median(list.map(t => t.terrain)) - base).toFixed(3), rounds: list.map(t => +t.terrain.toFixed(3)), resolve: +median(list.map(t => t.resolve)).toFixed(3) }])),
        }));
        for (const page of pages) await page.close();
    }
} finally {
    await browser.close();
    for (const { close } of served) close();
}
