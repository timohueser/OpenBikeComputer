import {setTimeout as wait} from 'node:timers/promises';
import assert from 'node:assert/strict';

const origin='http://127.0.0.1:'+Number(process.argv[2]||8710);
const {active:{id}}=await (await fetch(origin+'/planner/catalog.json')).json();
assert.match(id,/^[a-f0-9]{64}$/);
const url=origin+'/planner-api/releases/'+id+'/search/query';
const view=[8.15,46.7,8.23,46.76];
console.log(url);

let sent=0;
async function post(input,signal,second=false) {
  const start=performance.now(), n=++sent;
  const response=await fetch(url,{method:'POST',signal,body:JSON.stringify({...input,view}),
    headers:{'content-type':'application/json','x-forwarded-for':second?'192.0.2.2':'192.0.2.1',
      'x-replay-id':String(n),'x-replay-sent':String(Date.now()),
      'x-replay-slow':process.argv.includes('--slow')?'1':'0'}});
  const body=await response.json();
  if (response.status===429) assert.equal(response.headers.get('retry-after'),'1');
  if (response.ok) assert.ok(Array.isArray(body.results));
  else assert.equal(body.code,'busy');
  return {n,status:response.status,ms:performance.now()-start};
}

async function burst() {
  let q='',controller;
  const pending=[];
  // 20 edits, 60 ms between keys, 180 ms debounce, Enter just after the final dispatch.
  for (const chunk of ['St','einb','erg','ma','tx','<tx<ex<']) {
    controller?.abort();
    for (const key of chunk) {
      q=key==='<' ? q.slice(0,-1) : q+key;
      await wait(60);
    }
    await wait(120);
    controller=new AbortController();
    pending.push(post({suggest:q},controller.signal).catch(e=>{
      if(e.name!=='AbortError') throw e;
      return {status:'aborted'};
    }));
    if(q==='Steinbergmatte')break;
    await wait(45);
  }
  assert.equal(q,'Steinbergmatte');
  await wait(5);
  controller.abort();
  const [typing,enter,other]=await Promise.all([
    Promise.all(pending),post({q}),post({q:'Brunnen'},undefined,true),
  ]);
  return {typing,enter,other};
}

function report(label,rows) {
  const times=rows.filter(r=>r.status===200).map(r=>r.ms).sort((a,b)=>a-b);
  console.log(label,Object.fromEntries([...Map.groupBy(rows,r=>r.status)].map(([k,v])=>[k,v.length])),
    'p95 ms',times[Math.ceil(times.length*.95)-1]??'no completions');
}

if (process.argv.includes('--overload')) {
  const pending=Array.from({length:36},()=>post({suggest:'Dorfstrasse'}));
  await wait(20);
  const other=await post({q:'Brunnen'},undefined,true);
  report('overload',await Promise.all(pending));
  console.log('other client',other);
} else {
  const trials=[];
  for(let i=0;i<4;i++) trials.push(await burst());
  report('typing',trials.flatMap(r=>r.typing));
  console.log('Enter and second client ms',trials.map(({enter,other})=>[enter,other]));
}
