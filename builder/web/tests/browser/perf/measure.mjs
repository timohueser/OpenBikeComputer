// One journey in a fresh browser on the delivery origin, measured in phases. The origin log says what was delivered,
// the Chromium trace what the browser did, and the screencast which frames changed on the screen.
import { writeFileSync } from 'node:fs';
import { chromium } from '@playwright/test';
import { family, tile } from './families.mjs';
import { SITE } from './origin.mjs';
import { readTrace } from './trace.mjs';

const CATEGORIES = ['devtools.timeline', 'disabled-by-default-devtools.timeline', 'disabled-by-default-devtools.timeline.frame', 'blink.user_timing', 'disabled-by-default-memory-infra'];
const CLOCK = 'obc-perf-clock';
/**
 * A screen is still, and a line quiet, after this long with no frame and no transfer; a phase that never rests ends at the cap.
 * On the slow line the megabytes of a cold visit take most of a minute.
 */
const PART = 24;
const STILL_MS = 500, CAP_MS = 20_000, SLOW_CAP_MS = 90_000, IDLE_MS = 1000;
/** An answer after which the same request is a retry; after any other answer it is a duplicate. */
const REFUSED = new Set([0, 429, 503]);

/** The page keeps the times of the rider's inputs: an event of the browser, not of a script. */
const INIT = () => {
  const inputs = [];
  for (const type of ['pointerdown', 'keydown', 'wheel']) {
    addEventListener(type, event => { if (event.isTrusted) inputs.push(performance.timeOrigin + event.timeStamp); }, { capture: true, passive: true });
  }
  window.obcPerfInputs = inputs;
  // A visible caret would change the picture twice a second, and no screen with a focused field would ever be still.
  addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'), { textContent: '* { caret-color: transparent !important; }' })));
};

/** Chromium with every host name on the origin, and no proxy of the environment between them. */
function launch(origin) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/proxy/i.test(name)));
  return chromium.launch({ env, args: [`--host-resolver-rules=MAP * 127.0.0.1:${origin.port}`, `--ignore-certificate-errors-spki-list=${origin.spki}`] });
}

/** A second browser that compares frames, so the measured one does no work for the measure. */
export async function darkroom() {
  const browser = await chromium.launch(), page = await browser.newPage();
  const compare = ({ frames, clip, width }) => page.evaluate(async ({ frames, clip, width }) => {
      const canvas = new OffscreenCanvas(1, 1), context = canvas.getContext('2d', { willReadFrequently: true });
      const changed = [];
      let before;
      for (const { at, data } of frames) {
        const image = await createImageBitmap(await (await fetch(`data:image/jpeg;base64,${data}`)).blob());
        const scale = image.width / width;
        canvas.width = Math.max(1, Math.round(clip.width * scale));
        canvas.height = Math.max(1, Math.round(clip.height * scale));
        context.drawImage(image, -Math.round(clip.x * scale), -Math.round(clip.y * scale));
        const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
        // A JPEG block of an unchanged part is the same in both frames, so a few clearly different pixels are a change.
        let differ = 0;
        for (let i = 0; before && i < pixels.length; i += 4) {
          if (Math.abs(pixels[i] - before[i]) + Math.abs(pixels[i + 1] - before[i + 1]) + Math.abs(pixels[i + 2] - before[i + 2]) > 48) differ++;
        }
        if (differ >= 8) changed.push(at);
        before = pixels;
      }
      return changed;
    }, { frames, clip, width });
  return {
    /** The times of the frames that differ from the frame before them inside `clip` (CSS pixels of a viewport `width` wide). */
    async changes(frames, clip, width) {
      // A long phase has more pictures than one message to the page carries: a part starts with the last frame of the part before.
      const changed = [];
      for (let at = 0; at < frames.length; at += PART) changed.push(...await compare({ frames: frames.slice(Math.max(0, at - 1), at + PART), clip, width }));
      return changed;
    },
    close: () => browser.close(),
  };
}

const round = value => value === null || value === undefined ? null : Math.round(value);

/** What the origin delivered in a phase, by family. A cache hit of the browser is in `browser`, never here. */
function delivered(log) {
  const families = {}, asked = new Map();
  for (const entry of log) {
    const row = families[family(entry)] ??= { requests: 0, bytes: 0, tiles: new Set(), ranges: 0, notModified: 0, aborted: 0, abortedBytes: 0, failed: 0, retries: 0, duplicates: 0 };
    const key = `${entry.method} ${entry.host}${entry.path} ${entry.range ?? ''} ${entry.question ?? ''}`;
    if (asked.has(key)) row[REFUSED.has(asked.get(key)) ? 'retries' : 'duplicates']++;
    asked.set(key, entry.state === 'done' ? entry.status : 0);
    row.requests++;
    if (entry.range) row.ranges++;
    else if (tile(entry)) row.tiles.add(tile(entry));
    if (entry.state === 'aborted') { row.aborted++; row.abortedBytes += entry.bytes; }
    else if (entry.state !== 'done' || entry.status >= 500) row.failed++;
    else if (entry.status === 304) row.notModified++;
    else row.bytes += entry.bytes;
  }
  // The logical tiles of a family that is read by range are not on the wire.
  for (const row of Object.values(families)) row.tiles = row.ranges ? 'unknown' : row.tiles.size;
  return families;
}

/**
 * Runs `journey({ page, phase, emptyCache, line, address })` for `build` at `viewport` and returns the sample.
 * `phase(name, act, options)` measures one step: `press` is the locator of one press of the pointer in place of `act`, `cache` names the cache state, `probes` maps a name to the locator of a
 * rectangle where the answer to the input shows (the whole screen is always one), `service` lists the families whose answer
 * completes it, and `reach` maps a milestone to the locator that shows it.
 * `keep` is the start of the path of the trace and of the picture of a journey that stopped.
 */
export async function measure(origin, room, { build, viewport, keep }, journey) {
  const browser = await launch(origin);
  const sample = { build, viewport, phases: [], failures: [] }, taken = [];
  let frames = [];
  try {
    const tracing = await browser.newBrowserCDPSession();
    await tracing.send('Tracing.start', { transferMode: 'ReturnAsStream', traceConfig: { includedCategories: CATEGORIES, memoryDumpConfig: { triggers: [] } } });
    const context = await browser.newContext({ viewport: { width: viewport.width, height: viewport.height }, deviceScaleFactor: viewport.dpr });
    const page = await context.newPage();
    await page.addInitScript(INIT);
    page.on('pageerror', error => sample.failures.push(`page error: ${error.message}`));
    const cdp = await context.newCDPSession(page);
    cdp.on('Page.screencastFrame', frame => {
      // A caret that blinks, even an invisible one, sends the same picture twice a second: that is no frame.
      if (frame.data !== frames.at(-1)?.data) frames.push({ at: frame.metadata.timestamp * 1000, data: frame.data });
      cdp.send('Page.screencastFrameAck', { sessionId: frame.sessionId }).catch(() => {});
    });
    await cdp.send('Page.startScreencast', { format: 'jpeg', quality: 70, maxWidth: viewport.width, maxHeight: viewport.height });

    const capMs = origin.line.down === Infinity ? CAP_MS : SLOW_CAP_MS;
    // From now on: what an input starts may show a moment after it.
    const still = async () => {
      const cap = Date.now() + capMs, since = Date.now();
      const moving = () => origin.log.some(entry => entry.state === 'open') || Date.now() - Math.max(since, frames.at(-1)?.at ?? 0, origin.log.at(-1)?.end ?? 0) < STILL_MS;
      while (moving() && Date.now() < cap) await page.waitForTimeout(100);
      return Date.now() < cap;
    };

    async function phase(name, act, { cache = 'warm', probes = {}, service = [], reach = {}, press } = {}) {
      // The pointer first rests on what it will press: the frame of the hover is not the answer to the press.
      if (press) await press.first().hover();
      await still();
      const clips = { screen: { x: 0, y: 0, width: viewport.width, height: viewport.height } };
      for (const [probe, locator] of Object.entries(probes)) clips[probe] = await locator.first().boundingBox();
      // The last frame before the phase is the ground that its first frame is compared with.
      frames = frames.slice(-1);
      // The mark names the phase in a kept trace.
      await page.evaluate(name => { if (window.obcPerfInputs) window.obcPerfInputs.length = 0; performance.mark(`obc-perf ${name}`); }, name);
      const from = origin.log.length, start = Date.now(), reached = {};
      if (press) { await page.mouse.down(); await page.mouse.up(); } else await act();
      // In their order: the first milestone is one that only the new page has.
      for (const [milestone, locator] of Object.entries(reach)) {
        await locator.first().waitFor({ timeout: capMs });
        reached[milestone] = { at: Date.now(), clip: await locator.first().boundingBox() };
      }
      const rested = await still(), end = Date.now();
      if (!rested) sample.failures.push(`${name}: the screen or the line did not rest in ${capMs / 1000} s`);
      await page.waitForTimeout(IDLE_MS);
      const idle = Date.now();
      const input = await page.evaluate(() => window.obcPerfInputs?.[0] ?? null);
      const dom = await page.evaluate(() => ({
        nodes: document.getElementsByTagName('*').length, listItems: document.getElementsByTagName('li').length,
        canvases: document.getElementsByTagName('canvas').length, canvasPixels: [...document.getElementsByTagName('canvas')].reduce((sum, canvas) => sum + canvas.width * canvas.height, 0),
      }));
      await tracing.send('Tracing.requestMemoryDump', { deterministic: true, levelOfDetail: 'detailed' });
      const log = origin.log.slice(from).map(entry => ({ ...entry }));
      const painted = {};
      for (const [probe, clip] of Object.entries(clips)) painted[probe] = clip ? await room.changes(frames, clip, viewport.width) : [];
      for (const milestone of Object.values(reached)) {
        // The frame that shows a milestone is the first change of its rectangle from just before the page had it.
        milestone.changes = milestone.clip ? await room.changes(frames, milestone.clip, viewport.width) : [];
        milestone.painted = milestone.changes.find(at => at >= milestone.at - 100) ?? milestone.changes.at(-1) ?? null;
      }
      taken.push({ name, cache, start, end, idle, input, dom: { ...dom, workers: page.workers().length }, log, painted, reached, service, frames: frames.length - 1 });
    }

    // After the library is filled through a page of the app, the next visit is still the first one for the HTTP cache.
    // The filling page first comes to rest: what its workers still ask for would count as the visit's.
    const emptyCache = async () => {
      await still();
      await page.goto('about:blank');
      await still();
      await cdp.send('Network.clearBrowserCache');
    };
    try {
      await journey({ page, phase, emptyCache, line: origin.line, address: `https://${SITE}/plan/${build}/` });
    } catch (error) {
      sample.failures.push(`the journey stopped after ${taken.length} phases: ${error.message.split('\n')[0]}`);
      if (keep) await page.screenshot({ path: `${keep}-stopped.png` }).catch(() => {});
    }
    await still();
    const mark = await page.evaluate(name => performance.timeOrigin + performance.mark(name).startTime, CLOCK);
    const complete = new Promise(resolve => tracing.once('Tracing.tracingComplete', resolve));
    await tracing.send('Tracing.end');
    const { stream } = await complete;
    let text = '';
    for (let part = { eof: false }; !part.eof;) {
      part = await tracing.send('IO.read', { handle: stream });
      text += part.data;
    }
    if (keep) writeFileSync(`${keep}-trace.json`, text);
    const trace = readTrace(JSON.parse(text).traceEvents, { name: CLOCK, epoch: mark });
    sample.renderer = await page.evaluate(() => {
      const gl = document.createElement('canvas').getContext('webgl2');
      return gl?.getParameter(gl.getExtension('WEBGL_debug_renderer_info')?.UNMASKED_RENDERER_WEBGL ?? gl.RENDERER) ?? 'none';
    });
    sample.browser = browser.version();
    sample.phases = taken.map((step, index) => summary(step, index, trace, build));
  } catch (error) {
    sample.failures.push(`the measure failed: ${error.message.split('\n')[0]}`);
  } finally {
    await browser.close();
  }
  return sample;
}

/** The figures of one phase. Times are ms; a time after an input counts from the input, else from the start of the phase. */
function summary(step, index, trace, build) {
  const { start, end, idle, input, log } = step;
  const seen = trace.network.filter(request => request.start >= start && request.start < idle);
  // A hit of the memory cache carries no mark of the cache: it is a finished request that moved no byte.
  for (const request of seen) request.cached ||= request.finished && !request.encoded;
  const site = url => url.hostname === SITE && url.pathname.startsWith(`/plan/${build}/`) ? 'site' : 'capture';
  const cached = {}, urls = new Set(seen.map(request => request.url));
  for (const request of seen.filter(request => request.cached)) {
    const url = new URL(request.url), name = family({ host: url.hostname, path: url.pathname, source: site(url) });
    cached[name] = (cached[name] ?? 0) + 1;
  }
  const out = {
    name: step.name, cache: step.cache, ms: end - start,
    delivered: delivered(log),
    connections: Object.fromEntries([...new Set(log.map(entry => entry.host))].map(host => [host, new Set(log.filter(entry => entry.host === host).map(entry => entry.connection)).size])),
    cached,
    // The two sides of one transfer: the body bytes the origin wrote, and the bytes with headers that the browser counted.
    check: {
      originRequests: log.length, originBytes: log.reduce((sum, entry) => sum + entry.bytes, 0),
      browserRequests: seen.filter(request => !request.cached).length, browserBytes: seen.reduce((sum, request) => sum + (request.cached ? 0 : request.encoded), 0),
      workerRequests: seen.filter(request => request.worker).length,
      // On loopback an answer is written before the page gives it up, so the origin calls it done: the page knows better.
      givenUp: seen.filter(request => request.failed).length,
      // The browser fetches the script of a worker outside the page, so the trace of the page does not have it.
      onlyOrigin: log.filter(entry => !urls.has(`https://${entry.host}${entry.path}`)).map(entry => entry.path.split('/').at(-1)),
      onlyBrowser: seen.filter(request => !request.cached && !log.some(entry => request.url === `https://${entry.host}${entry.path}`)).map(request => new URL(request.url).pathname.split('/').at(-1)),
    },
    work: trace.between(start, end),
    idleMainFrames: trace.between(end, idle).mainFrames,
    memoryMB: trace.memory(index),
    dom: step.dom,
    frames: step.frames,
  };
  if (Object.keys(step.reached).length) out.reached = Object.fromEntries(Object.entries(step.reached).map(([milestone, { at, painted }]) => [milestone, { page: at - start, painted: round(painted && painted - start) }]));
  // The basemap is useful at the first change of the map after the last answer of its tiles, glyphs and sprites.
  const basemap = Math.max(0, ...log.filter(entry => ['basemap', 'glyphs', 'sprites'].includes(family(entry))).map(entry => entry.end ?? 0));
  const drawn = basemap && step.reached.map?.changes.find(at => at >= basemap);
  if (drawn) out.reached.basemap = { painted: round(drawn - start) };
  if (input) {
    const waited = log.filter(entry => step.service.includes(family(entry)) && entry.end).sort((a, b) => a.end - b.end);
    const answer = waited.at(-1), handled = trace.dispatch(input, end), shown = step.painted.screen.filter(at => at >= input).at(-1);
    out.response = {
      dispatch: round(handled && handled - input),
      ...Object.fromEntries(Object.entries(step.painted).map(([probe, changes]) => {
        const after = changes.filter(at => at >= input);
        return [probe, { feedback: round(after.length ? after[0] - input : null), complete: round(after.length ? after.at(-1) - input : null) }];
      })),
      // `asked`: from the input to the first question that reaches the origin; `service`: from there to the last answer.
      ...answer && { asked: round(Math.min(...waited.map(entry => entry.start)) - input), service: answer.end - Math.min(...waited.map(entry => entry.start)), ...shown > answer.end && trace.split(answer.end, shown) },
    };
  }
  return out;
}
