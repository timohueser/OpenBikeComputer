// Reads a Chromium trace of one journey: what the browser saw of the network, the work of its threads, its frames
// and its memory dumps. Times are in ms since the epoch, by the mark that the page set at a known time.

const MB = 1e6;
/** The events of a rider's input; a `load` or a `transitionend` is dispatched too, and is none. */
const INPUT = /^(pointer|mouse|key|touch)|^(click|dblclick|wheel|input|change|contextmenu)$/;
/** The events of the main thread that are one kind of work. An event inside another of its kind is counted once. */
const WORK = {
  scriptMs: ['EvaluateScript', 'FunctionCall', 'TimerFire', 'EventDispatch', 'FireAnimationFrame', 'RunMicrotasks', 'v8.callFunction', 'XHRReadyStateChange', 'MajorGC', 'MinorGC'],
  layoutMs: ['Layout', 'UpdateLayoutTree'],
  paintMs: ['PrePaint', 'Paint', 'Layerize', 'Commit'],
};
/** The memory of a dump by allocator root; the size of a root is the sum of its leaves. */
function allocators(dump, roots) {
  const all = dump.args.dumps.allocators ?? {}, names = Object.keys(all), out = Object.fromEntries(roots.map(root => [root, 0]));
  for (const name of names) {
    const root = roots.find(root => name === root || name.startsWith(`${root}/`));
    const size = all[name].attrs?.size;
    if (root && size && !names.some(other => other.startsWith(`${name}/`))) out[root] += parseInt(size.value, 16);
  }
  return Object.fromEntries(Object.entries(out).map(([root, bytes]) => [root, Math.round(bytes / MB * 100) / 100]));
}

/**
 * `events` of the trace and the page's mark `{ name, epoch }`. Returns `network` (one entry per request the page's renderer
 * made), `between(from, to)` with the work and frames of a window, `dispatch(from, to)`, `split(from, to)` and `memory(index)`.
 */
export function readTrace(events, mark) {
  const marked = events.find(event => event.name === mark.name && event.cat?.includes('blink.user_timing'));
  if (!marked) throw new Error('the trace has no mark of the page');
  const pid = marked.pid, epoch = ts => mark.epoch + (ts - marked.ts) / 1000;
  const threads = new Map(events.filter(event => event.name === 'thread_name' && event.pid === pid).map(event => [event.tid, event.args.name]));
  const processes = new Map(events.filter(event => event.name === 'process_name').map(event => [event.pid, event.args.name]));
  const own = events.filter(event => event.pid === pid);
  const main = [...threads].find(([, name]) => name === 'CrRendererMain')[0];

  const requests = new Map();
  for (const event of own) {
    const data = event.args?.data, id = data?.requestId;
    if (event.name === 'ResourceSendRequest' && data.url.startsWith('https://')) requests.set(id, { url: data.url, method: data.requestMethod, worker: event.tid !== main, start: epoch(event.ts), cached: false, encoded: 0, finished: false });
    else if (event.name === 'ResourceReceiveResponse' && requests.has(id)) Object.assign(requests.get(id), { cached: data.fromCache, status: data.statusCode });
    else if (event.name === 'ResourceFinish' && requests.has(id)) Object.assign(requests.get(id), { encoded: data.encodedDataLength, finished: !data.didFail, failed: !!data.didFail, end: epoch(event.ts) });
  }

  const tasks = own.filter(event => event.name === 'RunTask' && event.ph === 'X').map(event => ({ worker: event.tid !== main && threads.get(event.tid)?.startsWith('DedicatedWorker'), main: event.tid === main, start: epoch(event.ts), ms: event.dur / 1000 }));
  const handled = own.filter(event => event.name === 'EventDispatch' && event.tid === main && event.ph === 'X' && INPUT.test(event.args.data.type)).map(event => ({ type: event.args.data.type, start: epoch(event.ts), end: epoch(event.ts + event.dur) }));
  const frames = own.filter(event => event.name === 'BeginMainThreadFrame').map(event => epoch(event.ts));
  const dumps = events.filter(event => event.ph === 'v' && Object.keys(event.args.dumps.allocators ?? {}).length);
  // The id that the request for a dump returns is not the id in the trace, so a dump is known by its place in the order.
  const dumpIds = [...new Set(dumps.sort((a, b) => a.ts - b.ts).map(dump => dump.id))];
  const within = (list, from, to) => list.filter(item => item.start >= from && item.start < to);
  const work = Object.fromEntries(Object.entries(WORK).map(([kind, names]) => {
    const spans = [];
    for (const event of own.filter(event => event.tid === main && event.ph === 'X' && names.includes(event.name)).sort((a, b) => a.ts - b.ts)) {
      if (!spans.length || event.ts >= spans.at(-1).until) spans.push({ start: epoch(event.ts), ms: event.dur / 1000, until: event.ts + event.dur });
    }
    return [kind, spans];
  }));
  // The outermost calls into a script, by its file: which part of the app the main thread ran.
  const calls = [];
  for (const event of own.filter(event => event.tid === main && event.ph === 'X' && event.name === 'FunctionCall' && event.args?.data?.url).sort((a, b) => a.ts - b.ts)) {
    if (!calls.length || event.ts >= calls.at(-1).until) calls.push({ start: epoch(event.ts), ms: event.dur / 1000, until: event.ts + event.dur, file: event.args.data.url.split('/').at(-1).replace(/-[\w-]{8}(\.\w+)$/, '$1') });
  }
  const spent = (kind, from, to) => Math.round(within(work[kind], from, to).reduce((sum, span) => sum + span.ms, 0));

  return {
    network: [...requests.values()],
    between(from, to) {
      const inside = within(tasks, from, to), long = inside.filter(task => task.main && task.ms >= 50);
      return {
        ...Object.fromEntries(Object.keys(WORK).map(kind => [kind, spent(kind, from, to)])),
        longTasks: long.length, longTaskMs: Math.round(long.reduce((sum, task) => sum + task.ms, 0)), longestTaskMs: Math.round(Math.max(0, ...long.map(task => task.ms))),
        workerMs: Math.round(inside.filter(task => task.worker).reduce((sum, task) => sum + task.ms, 0)),
        mainFrames: frames.filter(at => at >= from && at < to).length,
        scripts: Object.entries(Object.groupBy(within(calls, from, to), call => call.file)).map(([file, all]) => [file, Math.round(all.reduce((sum, call) => sum + call.ms, 0))])
          .filter(([, ms]) => ms >= 20).sort((a, b) => b[1] - a[1]).slice(0, 4),
      };
    },
    /** The time from an answer to the frame that shows it: scripts of the main thread, and the rest. */
    split: (from, to) => ({ parse: spent('scriptMs', from, to), render: Math.round(to - from - spent('scriptMs', from, to)) }),
    /** The end of the last handler of the input events that started in the window. */
    dispatch: (from, to) => Math.max(0, ...within(handled, from, to).map(event => event.end)) || null,
    /** The memory after the garbage collection of the dump number `index`, in MB. The GPU figures are what the page asked the GPU process for. */
    memory(index) {
      const of = name => dumps.find(dump => dump.id === dumpIds[index] && (name === 'page' ? dump.pid === pid : processes.get(dump.pid) === name));
      const page = of('page'), gpu = of('GPU Process');
      return {
        ...page && allocators(page, ['v8/main/heap', 'v8/workers/heap', 'partition_alloc/partitions/array_buffer', 'blink_gc', 'webgl', 'canvas']),
        ...gpu && Object.fromEntries(Object.entries(allocators(gpu, ['gpu/shared_images', 'gpu/gl', 'gpu/transfer_memory'])).map(([root, mb]) => [`process:${root}`, mb])),
      };
    },
  };
}
