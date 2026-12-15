// Prints the comparison by phase of one run, or of two runs of one build each: `node perf/report.mjs RUN [RUN]`.
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';

const read = path => JSON.parse(readFileSync(statSync(path).isDirectory() ? join(path, 'run.json') : path, 'utf8'));
const runs = process.argv.slice(2).filter(argument => !argument.startsWith('--')).map(read);
const families = process.argv.includes('--families');
if (!runs.length || runs.length > 2) throw new Error('usage: node perf/report.mjs RUN [RUN] [--families]');
for (const key of ['release', 'line']) {
  if (runs.some(run => run[key] !== runs[0][key])) throw new Error(`the runs differ in ${key} (${runs.map(run => run[key]).join(', ')}): their bytes and times do not compare`);
}
// Two runs are base and head in the order given; one run holds its builds under their labels.
const samples = runs.flatMap((run, index) => run.samples.map(sample => ({ ...sample, build: runs.length === 2 ? ['base', 'head'][index] : sample.build })));
const builds = [...new Set(samples.map(sample => sample.build))];

const sum = (rows, field) => Object.values(rows).reduce((total, row) => total + (typeof row[field] === 'number' ? row[field] : 0), 0);
const mb = bytes => (bytes / 1e6).toFixed(2);
const median = values => values.toSorted((a, b) => a - b)[Math.floor((values.length - 1) / 2)];
/** A figure that does not vary: the one of the first sample. A time: the median, with its range when there are more samples. */
const spread = values => {
  const known = values.filter(value => value !== null && value !== undefined);
  if (!known.length) return '–';
  if (known.some(value => Number.isNaN(Number(value)))) return [...new Set(known)].join(' / ');
  return known.length === 1 || Math.min(...known) === Math.max(...known) ? `${known[0]}` : `${median(known)} [${Math.min(...known)}–${Math.max(...known)}]`;
};
/** The value of each build, `base → head`. */
const cell = (phases, value) => builds.map(build => spread((phases[build] ?? []).map(value))).join(' → ');
const COLUMNS = [
  ['cache', phases => Object.values(phases)[0][0].cache],
  ['MB', phases => cell(phases, phase => mb(sum(phase.delivered, 'bytes')))],
  ['requests', phases => cell(phases, phase => sum(phase.delivered, 'requests'))],
  ['cache hits', phases => cell(phases, phase => Object.values(phase.cached).reduce((total, count) => total + count, 0))],
  ['terrain MB (tiles)', phases => cell(phases, phase => phase.delivered.terrain ? `${mb(phase.delivered.terrain.bytes)} (${phase.delivered.terrain.tiles})` : '0')],
  ['long tasks ms', phases => cell(phases, phase => phase.work.longTaskMs)],
  ['heap MB', phases => cell(phases, phase => phase.memoryMB['v8/main/heap'] === undefined ? null : Math.round(phase.memoryMB['v8/main/heap'] + phase.memoryMB['v8/workers/heap']))],
  ['buffers MB', phases => cell(phases, phase => phase.memoryMB['partition_alloc/partitions/array_buffer'] === undefined ? null : Math.round(phase.memoryMB['partition_alloc/partitions/array_buffer']))],
  ['GPU asked MB', phases => cell(phases, phase => phase.memoryMB.webgl === undefined ? null : Math.round(phase.memoryMB.webgl + (phase.memoryMB['process:gpu/shared_images'] ?? 0)))],
  ['nodes', phases => cell(phases, phase => phase.dom.nodes)],
  ['first frame ms', phases => cell(phases, phase => phase.response?.screen.feedback ?? phase.reached?.controls?.painted)],
  ['complete ms', phases => cell(phases, phase => phase.response?.screen.complete ?? phase.reached?.basemap?.painted ?? phase.reached?.map?.painted)],
];

const first = runs[0], shown = samples[0];
console.log(`# Planner measurement\n`);
console.log(`- Commit ${runs.map(run => run.commit.slice(0, 8)).join(' and ')}, release \`${first.release?.slice(0, 8)}…\`, ${first.line} line${Object.keys(first.delays ?? {}).length ? `, late: ${JSON.stringify(first.delays)}` : ''}, builds: ${builds.join(', ')}.`);
console.log(`- ${first.machine}. ${shown.browser ? `Chromium ${shown.browser}, ` : ''}renderer: ${shown.renderer}.`);
console.log(`- Samples of each journey: ${Math.max(...samples.map(sample => sample.sample)) + 1}. A range in brackets is the lowest and the highest sample. The run took ${runs.map(run => `${run.seconds} s`).join(' and ')}.`);
console.log(`- "GPU asked" is what the page asked the GPU process for (WebGL and shared images), after a garbage collection. It is no measurement of a graphics card.`);
console.log(`- Provider operations (Worker invocations, storage reads): unknown. The origin counts HTTP requests.`);
const check = samples.flatMap(sample => sample.phases.map(phase => phase.check));
const tally = names => Object.entries(Object.groupBy(names, name => name || 'the page')).map(([name, all]) => `${name} ×${all.length}`).join(', ') || 'nothing';
console.log(`- Trace check: the origin delivered ${check.reduce((total, item) => total + item.originRequests, 0)} requests and ${mb(check.reduce((total, item) => total + item.originBytes, 0))} MB of bodies; the page counted ${check.reduce((total, item) => total + item.browserRequests, 0)} requests and ${mb(check.reduce((total, item) => total + item.browserBytes, 0))} MB with headers, ${check.reduce((total, item) => total + item.workerRequests, 0)} of its requests from workers. Not in the trace of the page: ${tally(check.flatMap(item => item.onlyOrigin))}. Not in the log of the origin: ${tally(check.flatMap(item => item.onlyBrowser ?? []))}.`);
const failures = samples.flatMap(sample => sample.failures.map(failure => `${sample.journey}, ${sample.viewport}, ${sample.build} #${sample.sample}: ${failure}`));
console.log(`- Failures: ${failures.length ? `\n  - ${failures.join('\n  - ')}` : 'none'}.`);
const path = build => JSON.stringify(Object.fromEntries(samples.filter(sample => sample.build === build).flatMap(sample => sample.phases).flatMap(phase => Object.entries(phase.delivered)).filter(([, row]) => row.ranges).map(([name]) => [name, 'ranges'])));
if (builds.some(build => path(build) !== path(builds[0]))) console.log(`- **The builds differ in delivery path** (families read by range: ${builds.map(build => `${build} ${path(build)}`).join(', ')}): compare their requests as HTTP requests, not as tiles.`);

const groups = [...new Set(samples.map(sample => `${sample.journey} · ${sample.viewport}`))];
for (const group of groups) {
  const mine = samples.filter(sample => `${sample.journey} · ${sample.viewport}` === group);
  const names = [...new Set(mine.flatMap(sample => sample.phases.map(phase => phase.name)))];
  const of = name => Object.fromEntries(builds.map(build => [build, mine.filter(sample => sample.build === build).flatMap(sample => sample.phases.filter(phase => phase.name === name))]).filter(([, phases]) => phases.length));
  console.log(`\n## ${group}\n\n| phase | ${COLUMNS.map(([title]) => title).join(' | ')} |\n| --- | ${COLUMNS.map(() => '---').join(' | ')} |`);
  for (const name of names) console.log(`| ${name} | ${COLUMNS.map(([, value]) => value(of(name))).join(' | ')} |`);
  const notes = [];
  for (const name of names) for (const [build, phases] of Object.entries(of(name))) {
    const phase = phases[0], rows = Object.entries(phase.delivered), label = builds.length > 1 ? `${name} (${build})` : name;
    const trouble = ['aborted', 'retries', 'duplicates', 'failed'].filter(field => sum(phase.delivered, field)).map(field => `${sum(phase.delivered, field)} ${field}${field === 'aborted' ? ` with ${mb(sum(phase.delivered, 'abortedBytes'))} MB sent` : ''} (${rows.filter(([, row]) => row[field]).map(([family]) => family).join(', ')})`);
    if (phase.check.givenUp) trouble.push(`${spread(phases.map(item => item.check.givenUp))} requests given up by the page`);
    if (trouble.length) notes.push(`${label}: ${trouble.join('; ')}`);
    if (phase.idleMainFrames) notes.push(`${label}: ${spread(phases.map(item => item.idleMainFrames))} main frames in the idle second after it`);
    const split = phase.response;
    if (split?.service !== undefined) notes.push(`${label}: handlers ${spread(phases.map(item => item.response?.dispatch))} ms, service ${spread(phases.map(item => item.response?.service))} ms, then scripts ${spread(phases.map(item => item.response?.parse))} ms and rendering ${spread(phases.map(item => item.response?.render))} ms to the last frame`);
    const probes = Object.keys(split ?? {}).filter(key => typeof split[key] === 'object' && split[key] && key !== 'screen');
    if (probes.length) notes.push(`${label}, first and last frame where the answer shows: ${probes.map(probe => `${probe} ${spread(phases.map(item => item.response?.[probe]?.feedback))} and ${spread(phases.map(item => item.response?.[probe]?.complete))} ms`).join('; ')}`);
    if (families || phase.cache === 'cold') notes.push(`${label}, by family (MB, HTTP requests, tiles): ${rows.filter(([, row]) => row.requests).sort((a, b) => b[1].bytes - a[1].bytes).map(([family, row]) => `${family} ${mb(row.bytes)}, ${row.requests}${row.tiles ? `, ${row.tiles}` : ''}`).join('; ')}`);
  }
  // Two builds in pairs: the difference of each pair, which a drift of the machine does not move.
  if (builds.length === 2) for (const name of names) {
    const pairs = mine.filter(sample => sample.build === builds[0]).map(base => [base, mine.find(head => head.build === builds[1] && head.sample === base.sample)]).filter(([, head]) => head)
      .map(pair => pair.map(sample => sample.phases.find(phase => phase.name === name)?.response?.screen.complete)).filter(pair => pair.every(value => typeof value === 'number'));
    if (pairs.length > 1) notes.push(`${name}: complete, ${builds[1]} minus ${builds[0]} in ${pairs.length} pairs: ${spread(pairs.map(([base, head]) => head - base))} ms`);
  }
  if (notes.length) console.log(`\n${notes.map(note => `- ${note}`).join('\n')}`);
}
