// The measurement run of the planner: `npm run perf:planner`. perf/README.md has the options and what the figures mean.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { cpus, totalmem } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { JOURNEYS } from './journeys.mjs';
import { darkroom, measure } from './measure.mjs';
import { startOrigin } from './origin.mjs';

const here = dirname(fileURLToPath(import.meta.url)), root = resolve(here, '../../../../..');
const VIEWPORTS = { desktop: { width: 1366, height: 820, dpr: 1 }, phone: { width: 390, height: 844, dpr: 2 } };
/** The slow line: 2 Mbit/s down, 1 Mbit/s up, a round trip of 150 ms. */
const LINES = { fast: { down: Infinity, up: Infinity, latency: 0 }, slow: { down: 250_000, up: 125_000, latency: 150 } };

const { values: options } = parseArgs({ options: {
  samples: { type: 'string', default: '1' }, line: { type: 'string', default: 'fast' }, only: { type: 'string' }, viewport: { type: 'string' },
  delay: { type: 'string', default: '' },
  builds: { type: 'string', default: `head=${resolve(here, '../../../dist/perf')}` }, out: { type: 'string' }, keep: { type: 'boolean' },
} });
const sites = Object.fromEntries(options.builds.split(',').map(pair => [pair.split('=')[0], resolve(pair.split('=')[1])]));
const dir = join(root, '.artifacts/web-builder/planner-perf');
const out = resolve(options.out ?? join(dir, 'runs', new Date().toISOString().replace(/[:.]/g, '-')));
mkdirSync(out, { recursive: true });

const origin = await startOrigin({ dir, sites, offline: !!process.env.OBC_PERF_OFFLINE });
// `--delay route=800,pictures=2000`: a family answers that many ms late in every phase, as a slow service would.
const delays = Object.fromEntries(options.delay.split(',').filter(Boolean).map(pair => [pair.split('=')[0], Number(pair.split('=')[1])]));
Object.assign(origin.line, LINES[options.line], { delays });
const room = await darkroom(), started = Date.now();
const journeys = Object.entries(JOURNEYS).filter(([name]) => !options.only || options.only.split(',').includes(name));
const viewports = Object.entries(VIEWPORTS).filter(([name]) => !options.viewport || name === options.viewport);
const run = {
  commit: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' }).trim(),
  machine: `${cpus()[0].model}, ${cpus().length} cores, ${Math.round(totalmem() / 2 ** 30)} GB, ${process.platform}`,
  line: options.line, delays, samples: [],
};
for (let sample = 0; sample < Number(options.samples); sample++) {
  // Base, head, head, base: a drift of the machine falls on both builds.
  const order = sample % 2 ? Object.keys(sites).reverse() : Object.keys(sites);
  for (const [journey, steps] of journeys) for (const [viewport, size] of viewports) for (const build of order) {
    for (let attempt = 0; attempt < 2; attempt++) {
      const from = origin.log.length, at = Date.now();
      const result = await measure(origin, room, { build, viewport: size, keep: options.keep && join(out, `${journey}-${viewport}-${build}-${sample}`) }, steps);
      const live = origin.log.slice(from).filter(entry => entry.source === 'live').length;
      const missing = origin.log.slice(from).filter(entry => entry.state === 'missing').map(entry => `not in the capture: ${entry.method} ${entry.host}${entry.path}`);
      console.log(`${journey} ${viewport} ${build} #${sample}: ${result.phases.length} phases, ${Math.round((Date.now() - at) / 1000)} s${live ? `, ${live} answers fetched live: a priming sample, run again` : ''}${missing.length && !attempt ? `, ${missing.length} answers not in the capture: run again` : ''}${result.failures.length + missing.length ? `\n  ${[...result.failures, ...missing].join('\n  ')}` : ''}`);
      // A view that landed elsewhere asks what the capture does not hold; the app decides some views by its timing.
      if ((live || missing.length) && !attempt) continue;
      run.samples.push({ ...result, journey, viewport: `${viewport} ${size.width}x${size.height} @${size.dpr}x`, sample, failures: [...result.failures, ...missing] });
      break;
    }
  }
}
run.release = origin.release ?? origin.log.map(entry => entry.path.match(/^\/releases\/([0-9a-f]{64})\//)?.[1]).find(Boolean) ?? null;
run.seconds = Math.round((Date.now() - started) / 1000);
writeFileSync(join(out, 'run.json'), JSON.stringify(run));
console.log(`${run.seconds} s, ${out}/run.json`);
// A browser that died in the run does not answer a close, and the run is written: leave.
process.exit(0);
