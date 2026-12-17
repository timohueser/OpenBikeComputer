import {fork} from 'node:child_process';
import {once} from 'node:events';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';

const proc = path => readFileSync('/proc/'+path,'utf8').trim();
const rss = pid => Number(proc(pid+'/status').match(/VmRSS:\s+(\d+)/)[1]);
const cpu = pid => Number(proc(pid+'/schedstat').split(' ')[0])/1e6;
const bytes = s => Buffer.byteLength(s);

// The client runs outside the server event loop, including for the blocked-client probe.
export async function serve(region,run,measure=false) {
  const start = performance.now();
  const child = fork(new URL(measure?'cost-server.mjs':'../server.mjs',import.meta.url),{
    env:{...process.env,OBC_SEARCH_PORT:'0',OBC_SEARCH_REGIONS:region},stdio:['ignore','pipe','inherit','ipc']});
  const exit = once(child,'exit');
  try {
    const [line] = await Promise.race([once(child.stdout,'data'),exit.then(()=>{throw Error('Server exited');})]);
    const url = String(line).match(/http:\/\/127\.0\.0\.1:\d+/)[0]+'/api/planner-search/';
    let status;
    do {
      status = await (await fetch(url+'status')).json();
      if (status.parser.ready) break;
      await delay(25);
    } while (performance.now()-start < 15000);
    if (!status.parser.ready) throw Error(status.parser.message);
    const node = child.pid, python = Number(proc(node+'/task/'+node+'/children'));
    const memory = () => ({nodeKiB:rss(node),pythonKiB:rss(python)});
    console.log(JSON.stringify({readyMs:performance.now()-start, ...memory(),model:status.parser.model}));
    async function query(input,signal) {
      const body = JSON.stringify(input);
      const timing = measure && once(child,'message',{signal:AbortSignal.timeout(60000)});
      const start = performance.now();
      const response = await fetch(url+'query',{method:'POST',headers:{'Content-Type':'application/json'},body,signal});
      const text = await response.text();
      const ms = performance.now()-start;
      const answer = JSON.parse(text);
      if (!response.ok || answer.canRetry) throw Error(answer.error || answer.notice);
      return {ms,serverMs:measure ? (await timing)[0] : undefined,answer,tx:bytes(body),rx:bytes(text),plan:input.plan ? bytes(JSON.stringify(input.plan)) : 0};
    }
    const usage = () => ({node:cpu(node),python:cpu(python)});
    await run({query,memory,usage});
  } finally {
    child.kill();
    await exit;
  }
}

export async function session({query,usage},inputs) {
  const before = usage(), rows = [];
  for (const input of inputs) rows.push(await query(input));
  const after = usage();
  const sum = key => rows.reduce((n,r)=>n+r[key],0);
  return {requests:rows.length,tx:sum('tx'),rx:sum('rx'),plan:sum('plan'),ms:sum('ms'),
    nodeMs:after.node-before.node,pythonMs:after.python-before.python,
    inference:rows.filter(r=>r.answer.parserMs>0).length,
    results:rows.map(r=>r.answer.results.length),times:rows.map(r=>r.ms)};
}

export async function blocking({query,usage},heavy,cheap,abandon) {
  const controller = new AbortController();
  const before = usage();
  const pending = query(heavy,controller.signal).catch(e=>{
    if (e.name!=='AbortError') throw e;
  });
  await delay(5);
  if (abandon) controller.abort();
  const atCheap = usage();
  const [{ms},other] = await Promise.all([query(cheap),pending]);
  return {aborted:!other,heavyMs:other?.ms,cheapMs:ms,nodeMs:usage().node-before.node,
    nodeMsAfterCheapSent:usage().node-atCheap.node};
}
