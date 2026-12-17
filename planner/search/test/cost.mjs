import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createReadStream,readFileSync,statSync} from 'node:fs';
import {cpus,totalmem} from 'node:os';
import {join,resolve} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {setTimeout as delay} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {openRegion} from '../installation.mjs';
import {searchRuntime} from '../runtime.mjs';
import {openingHours} from '../hours.mjs';
import {parserProcess} from '../parser.mjs';
import {snapshot} from './relevance-cases.mjs';
import {explicit,villages,workload} from './cost-cases.mjs';
import {fixture,observe} from './cost-work.mjs';
import {blocking,serve,session} from './cost-http.mjs';

const {values:{swiss,germany,replay}} = parseArgs({options:{
  swiss:{type:'boolean'},germany:{type:'boolean'},replay:{type:'boolean'}}});
if (swiss && germany || replay && !swiss && !germany) throw Error('Choose one installation for replay.');
const print = row => console.log(JSON.stringify(row,(_,v)=>typeof v==='number'?Math.round(v*100)/100:v));
const git = (...args) => execFileSync('git',args,{encoding:'utf8'}).trim();
const revision = git('rev-parse','HEAD') + (git('status','--porcelain','.') ? '+dirty' : '');
print({revision,node:process.version,sqlite:process.versions.sqlite,cpu:cpus()[0].model,threads:cpus().length,totalmem:totalmem()});

function stats(values) {
  values.sort((a,b)=>a-b);
  const n = values.length;
  const at = p => values[Math.ceil(p*n)-1];
  return {n,median:at(.5),p95:n>=20?at(.95):undefined,max:at(1)};
}
function quality(c,a) {
  if (a.canRetry || a.type!=='places') throw Error(c.id+': '+(a.notice || a.note || a.type));
  return {count:a.results.length,check:c.check(a.results,a),model:a.parserMs>0};
}

async function direct({dir,region,files,cases},parser) {
  const open = () => openRegion(dir,region).db;
  const db = open(), probe = observe(files);
  let parserMs;
  const timed = {async parse(q) {
    const start = performance.now();
    const result = await parser.parse(q);
    parserMs = performance.now()-start;
    return result;
  }};
  const runtime = db => searchRuntime({db,parser:timed,hours:openingHours(db.metadata.time_zone)});
  const warm = runtime(db), counted = runtime(probe.db);
  try {
    for (const c of cases) {
      const cold = open();
      let first;
      try {
        const run = runtime(cold), start = performance.now();
        first = await run.query(c.input);
        print({cold:c.id,family:c.family,ms:performance.now()-start,...quality(c,first)});
      } finally { cold.close(); }
      await warm.query(c.input);
      const times = [], cpu = [], inference = [], wait = [];
      for (let i=0;i<5;i++) {
        const before = process.cpuUsage(), start = performance.now();
        const a = await warm.query(c.input);
        times.push(performance.now()-start);
        const {user,system} = process.cpuUsage(before);
        cpu.push((user+system)/1000);
        if (a.parserMs) {
          inference.push(a.parserMs);
          wait.push(parserMs-a.parserMs);
        }
      }
      const work = probe.reset(), start = performance.now();
      const answer = await counted.query(c.input);
      const instrumentedMs = performance.now()-start;
      assert.deepEqual(answer.results,first.results,c.id);
      print({direct:c.id,ms:stats(times),nodeCpuMs:stats(cpu),inferenceMs:stats(inference),waitMs:stats(wait),instrumentedMs,vmSteps:probe.steps(),work});
    }
  } finally { db.close(); probe.close(); }
}

async function identity(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  const db = new DatabaseSync(file,{readOnly:true});
  try {
    const pages = db.prepare('SELECT name,sum(pgsize) bytes FROM dbstat GROUP BY name').all();
    return {sha256:hash.digest('hex'),bytes:statSync(file).size,
      storage:Object.fromEntries(pages.map(r=>[r.name,r.bytes]))};
  } finally { db.close(); }
}

async function regional() {
  if (!process.env.OBC_SEARCH_DATA) throw Error('Set OBC_SEARCH_DATA to RELEASE/search');
  const dir = resolve(process.env.OBC_SEARCH_DATA);
  const region = germany ? 'germany' : snapshot.region;
  const files = [];
  const release = readFileSync(join(dir,'../installed'),'utf8').trim();
  for (const part of ['pois','addresses']) {
    const file = join(dir,part,region+'.sqlite');
    const info = await identity(file);
    if (swiss) assert.equal(info.sha256,snapshot[part]);
    print({release,region,part,...info});
    files.push(file);
  }
  const {db} = openRegion(dir,region);
  const {cases,sessions} = workload(db,germany);
  const varied = replay ? villages(db) : [];
  if (replay) assert.equal(varied.length,200);
  print({metadata:db.metadata,km:sessions.nights[0].plan.km.at(-1)});
  db.close();
  const python = process.env.OBC_SEARCH_PYTHON || resolve(import.meta.dirname,'../.venv/bin/python');
  const parser = parserProcess(python,join(dir,'model'),console.error);
  try {
    for (let i=0;i<300 && !parser.status().ready;i++) await delay(50);
    if (!parser.status().ready) throw Error(parser.status().message);
    print({parser:parser.status()});
    await direct({dir,region,files,cases},parser);
  } finally { parser.close(); }

  for (const name of ['typing','enter','nights']) await serve(region,async server=>{
    for (const cache of ['cold','warm']) {
      print({session:name,cache,...await session(server,sessions[name])});
      if (name==='nights') print({session:'edited',cache,...await session(server,sessions.edited)});
    }
  });
  await serve(region,async server=>{
    const {query,memory} = server;
    const samples = [];
    for (const c of cases) {
      const {answer,ms,serverMs,tx,rx,plan} = await query(c.input);
      print({first:c.id,family:c.family,ms,serverMs,tx,rx,plan,...quality(c,answer)});
    }
    for (let i=0;i<(replay?1000:cases.length*5);i++) {
      const extra = replay ? Math.floor(i/5) : 0;
      const c = replay && i%5===4 ? varied[extra] : cases[(i-extra)%cases.length];
      const input = {...c.input};
      if (replay) input.view = input.view.map((x,j)=>x+.004*Math.sin(i*3+(j%2)));
      const {ms,serverMs,answer} = await query(input);
      samples.push({id:c.id,family:c.family,ms,serverMs,...quality(c,answer)});
      if ((i+1)%100===0) print({completed:i+1,...memory()});
    }
    for (const key of ['id','family']) for (const [name,rows] of Map.groupBy(samples,r=>r[key])) {
      const times = stats(rows.map(r=>r.ms));
      const target = key==='family' ? (name==='smart'?200:100) : undefined;
      print({[key]:name,httpMs:times,serverMs:stats(rows.map(r=>r.serverMs)),target,over500:rows.filter(r=>r.ms>=500).length,
        checks:Object.fromEntries([...Map.groupBy(rows,r=>JSON.stringify(r.check))].map(([k,v])=>[k,v.length]))});
    }
    print({end:memory()});
  },true);
  await serve(region,async server=>{
    const input = id => cases.find(c=>c.id===id).input;
    const cheap = input(germany?'Frei':'lucerne-canton-explicit');
    await server.query(cheap);
    print({idleCheapMs:(await server.query(cheap)).ms});
    for (const id of ['St','long']) {
      await server.query(input(id));
      for (const abandon of [false,true]) print({heavy:id,...await blocking(server,input(id),cheap,abandon)});
    }
  });
}

if (swiss || germany) await regional();
else for (const [size,local] of [[1500,6],[6000,6],[6000,2000]]) {
  const data = fixture(size,local);
  try {
    print({distant:size,local,...await identity(data.files[0])});
    const cases = ['St','Steinbergmatte'].map(q=>({id:q,input:{...explicit(q),view:[7.98,46.98,8.02,47.02]},
      check:r=>q==='St'?r.map(p=>p.source).join() === 'n1,n2,n3,n4,n5,n6':!r.length}));
    if (local===6) cases.push({...cases[0],id:'empty-view',
      input:{...explicit('St'),view:[7.88,46.98,7.92,47.02]}});
    await direct({...data,region:'cost',cases},{parse(){throw Error('Unexpected inference');}});
  } finally { data.close(); }
}
