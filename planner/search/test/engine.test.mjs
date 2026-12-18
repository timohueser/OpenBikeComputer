import {test} from 'node:test';
import assert from 'node:assert/strict';
import {search,norm,simpleRequest,rank,routePositions,distance} from '../web/engine.mjs';
import {streetNorm,compact} from '../web/text.mjs';
import {lengths} from '../web/geography.mjs';
import {federate} from '../federation.mjs';
import {DatabaseSync} from 'node:sqlite';

import {database} from './database.mjs';
import {answerQuery} from '../query.mjs';
import {openingHours} from '../hours.mjs';
const {db,conn,records}=database();
const view=[7.8,47.9,7.95,48.05];

test('a station represents its own stops before paging, with every source still selectable',async t=>{
  const {db,conn}=database([
    ['n30','Engelberg','village',8.4,47,'Engelberg',.2],
    ['n31','Engelberg','train_station',8.4,47,'Engelberg',0],
    ['n32','Engelberg','platform',8.398,47,'Engelberg',0],
    ['n33','Engelberg','stop',8.399,47,'Engelberg',0],
    ['n34','Engelberg','information',8.398,47,'Engelberg',0],
    ['n35','Engelberg','restaurant',8.401,47,'Engelberg',0],
    ['n36','Engelberg','platform',8.4,47,'Elsewhere',0],
    ['n37','Engelberg','stop',8.43,47,'Engelberg',0],
    ['n38','Engelberg Trail','information',8.4,47,'Engelberg',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  for(const x of [8.398,8.1]) {
    const view=[x-.01,46.99,x+.01,47.01];
    const sources=limit=>search(db,{q:'Engelberg',view,limit}).results.map(p=>p.source);
    assert.deepEqual(sources(3),['n30','n31','n35']);
    const all=sources(100);
    assert.deepEqual(all.slice(0,3),sources(3));
    assert.deepEqual(all.slice(3).sort(),['n34','n36','n37','n38']);
    assert.equal(search(db,{q:'Engelberg Trail',view}).results[0].source,'n38');
  }
  const selected=await answerQuery(db,{source:'n32',q:''},{},openingHours('Europe/Zurich'));
  assert.equal(selected.results[0].source,'n32');
});

test('whole settlement aliases beat regions and nearby businesses without merging namesakes', t=>{
  const {db,conn}=database([
    ['n30','Luzern','state',8.17,47,'Ruswil',.55,'Lucerne;Kanton Luzern'],
    ['n31','Luzern','city',8.31,47,'Luzern',.35,'Lucerne'],
    ['n32','Lucerne','hotel',8.17,47,'Ruswil',1],
    ['n33','Lucerne','hotel',8.1701,47,'Ruswil',0],
    ['n34','Luzern','village',8.8,47,'Luzern',.2],
  ]);
  t.after(()=>{db.close();conn.close();});
  const sources=q=>search(db,{q,view:[8.16,46.99,8.18,47.01]}).results.map(p=>p.source);
  assert.deepEqual(sources('Lucerne'),['n31','n30','n32','n33']);
  assert.equal(sources('Kanton Luzern')[0],'n30');
  assert.deepEqual(sources('Luzern').slice(0,2),['n31','n34']);
  assert.deepEqual(sources('Lucerne Ruswil').filter(id=>id==='n32'||id==='n33'),['n32','n33']);
});

test('distant named results survive local matches; ambiguity uses proximity',()=>{
  assert.equal(search(db,{q:'Kandel',view}).results[0].source,'n6');
  assert.equal(search(db,{q:'Kandel',view:[8.1,49,8.3,49.2]}).results[0].source,'r7');
  assert.equal(search(db,{q:'Hotel Krone',view}).results.length,2);
  assert.equal(search(db,{q:'Munich',view}).results[0].source,'r5');
});
test('a short city name outranks a nearby district with default geographic importance',()=>{
  const {db,conn}=database([
    ['r30','Freiburg im Breisgau','city',7.8494,47.9961,'',.24],
    ['r31','Freiburg','locality',7.7713,47.9958,'',.067],
  ]);
  for(const q of ['Freiburg','Freibug','Xreiburg'])
    assert.equal(search(db,{q,view}).results[0].source,'r30',q);
  conn.close();
});
test('free-form addresses retain house precision and label fallback',()=>{
  const house=search(db,{q:'12 Kaiser Joseph Str Freiburg',view});
  assert.equal(house.results[0].source,'w123');
  assert.equal(house.results[0].precision,'house');
  const missing=search(db,{q:'Kaiser Joseph Str 999 Freiburg',view});
  assert.equal(missing.results[0].precision,'street');
  assert.match(missing.note,/House number not found on the streets checked/);
  assert.match(missing.results[0].why.house,/not found on this street/);
});
test('a building and its address node agree on street and number, while a separate house survives', t=>{
  const {db,conn}=database();
  t.after(()=>{db.close();conn.close();});
  conn.exec("INSERT INTO addresses VALUES (10,'12',7.8511,47.991,'n41'),(10,'12',7.86,47.991,'n42')");
  const result=search(db,{q:'Kaiser Joseph Str 12 Freiburg',view}).results;
  assert.equal(result.length,2);
  assert.ok(result.some(p=>p.source==='n42'));
});
test('SQL-looking input stays data',()=>{
  assert.doesNotThrow(()=>search(db,{q:'" OR 1=1; DROP TABLE places --',view}));
  assert.equal(conn.prepare('SELECT count(*) n FROM places').get().n,records.length);
});
test('ordinary place names and categories do not depend on word count',()=>{
  assert.equal(simpleRequest('bakery').type,'places');
  assert.equal(simpleRequest('Statue of Liberty').type,'place');
  assert.equal(simpleRequest('Lidl').type,'place');
  assert.deepEqual(simpleRequest('Döner near me').where,{scope:'here'});
});
test('street abbreviations match in both directions; addresses follow the map or explicit city',()=>{
  for(const q of ['Habsburgerstr 10','Habsburgerstr. 10','Habsburgerstraße 10']) {
    assert.equal(search(db,{q,view}).results[0].source,'w14',q);
    assert.equal(search(db,{q,view:[11.5,48.1,11.6,48.2]}).results[0].source,'w15',q);
    assert.equal(search(db,{q:q+' München',view}).results[0].source,'w15',q);
  }
  assert.equal(search(db,{q:'Habsburgerstr 10',view:[7.85,48.025,7.86,48.035]}).results[0].source,'w141');
});
test('nearby street groups collapse but a summit and pass stay distinct',()=>{
  const r=search(db,{q:'Kandel',view}).results;
  assert.equal(r.filter(p=>p.kind==='street').length,1);
  assert.ok(r.some(p=>p.kind==='pass'));
  assert.ok(r.some(p=>p.kind==='summit'));
  assert.ok(r.some(p=>p.kind==='city'));
});
test('spacing and punctuation work across arbitrary names, including explicit cities',()=>{
  for(const q of ['Media Markt','Media-Markt','MediaMarkt Freiburg','Media Markt Freiburg'])
    assert.equal(search(db,{q,view}).results[0]?.source,'n22',q);
  assert.equal(search(db,{q:'MediaMarkt München',view}).results[0]?.source,'n23');
  for(const q of ['Silber Fuchs','Silber-Fuchs','SilberFuchs'])
    assert.equal(search(db,{q,view}).results[0]?.source,'n24',q);
  assert.equal(search(db,{q:'Rathauspl. Freiburg',view}).results[0]?.source,'s26');
});
test('a search prepares the same statements in every view',()=>{
  const {file,conn}=database(),connection=new DatabaseSync(':memory:'),prepared=new Set();
  connection.prepare('ATTACH DATABASE ? AS c0').run(file);
  const cells=federate({groups:()=>[['c0']],run:(group,sql,params)=>{prepared.add(sql);return connection.prepare(sql).all(...params);}});
  const statements=view=>{prepared.clear();search(cells,{q:'Kandel',view});return [...prepared].sort();};
  assert.deepEqual(statements([8.1,49,8.3,49.2]),statements(view));
  connection.close();conn.close();
});
test('spelling retrieval tolerates first-letter errors and two edits without a prefix lock',()=>{
  for(const [q,source] of [['NediaMarkt','n22'],['Mdeia Mrkt','n22'],['Silbr Fxchs','n24']]) {
    const r=search(db,{q,view}).results;
    assert.equal(r[0]?.source,source,q);
    assert.ok(r[0].why.correction,q);
  }
  assert.equal(search(db,{q:'zzzxq',view}).results.length,0);
});
test('equivalent named destinations use distance despite unequal importance and spelling',()=>{
  for(const [q,expected] of [['Hotel Krone','n8'],['MediaMarkt','n22'],['Media Markt','n22'],['NediaMarkt','n22']]) {
    const all=search(db,{q,view}).results;
    assert.equal(all[0]?.source,expected,q);
    assert.equal(search(db,{q,view,limit:1}).results[0]?.source,expected,q);
    assert.equal(rank([...all].reverse())[0]?.source,expected,q);
    assert.equal(all[0].why.importance,0);
  }
  assert.equal(search(db,{q:'Hotel Krone München',view}).results[0]?.source,'n9');
  const near={source:'near',name:'Example',kind:'hotel',precision:'place',score:101,distance:1,why:{match:100}};
  const far={...near,source:'far',score:120,distance:200};
  const other={...near,source:'other',name:'Different',score:110};
  assert.deepEqual(rank([other,near,far]).map(p=>p.source),['far','other','near']);
});
test('route positions equal a scan of every segment and read only nearby segments',()=>{
  const route=Array.from({length:20000},(_,i)=>[7+i*1e-4,48+.01*Math.sin(i/50)]),ds=lengths(route);
  const scan=point=>{
    let best={distance:Infinity,along:0},along=0;
    for(let i=1;i<route.length;i++) {
      const a=route[i-1],b=route[i],cos=Math.cos(point[1]*Math.PI/180),len=ds[i]-ds[i-1];
      const vx=(b[0]-a[0])*cos,vy=b[1]-a[1],wx=(point[0]-a[0])*cos,wy=point[1]-a[1];
      const t=Math.max(0,Math.min(1,(vx*wx+vy*wy)/(vx*vx+vy*vy||1)));
      const d=distance(point,[a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1])]);
      if(d<best.distance)best={distance:d,along:along+t*len};
      along+=len;
    }
    return {...best,total:along};
  };
  let reads=0;
  const position=routePositions(new Proxy(route,{get(target,key) {
    if(/^\d+$/.test(String(key)))reads++;
    return target[key];
  }}),ds);
  const near=Array.from({length:300},(_,i)=>{
    const [x,y]=route[i*6151%route.length];
    return [x+(i%7-3)*.002,y+(i%5-2)*.004];
  });
  reads=0;
  for(const point of near)assert.deepEqual(position(point),scan(point));
  assert.ok(reads<near.length*route.length/10,`${reads} route reads`);
  for(const point of near.slice(0,50).map(([x,y],i)=>[x+(i%3-1)*.3,y+(i%4-1.5)*.2]))
    assert.deepEqual(position(point),scan(point));
});

test('a late exact name keeps a slot behind a full page of nearer prefixes', t=>{
  const nearby=Array.from({length:450},(_,i)=>['n'+(100+i),'Linde'+i,'hotel',8+.00001*i,47,'',1]);
  const {db,conn}=database([...nearby,['n600','Linde','hotel',11,49,'',0]]);
  t.after(()=>{db.close();conn.close();});
  const result=search(db,{q:'Linde',view:[7.95,46.95,8.05,47.05]});
  assert.equal(result.results[0].source,'n600');
  assert.equal(result.hasMore,true);
});

test('geographic prefixes cannot fill the shortlist for an exact name', t=>{
  const nearby=Array.from({length:700},(_,i)=>['n'+(100+i),'Linde'+i,'village',8+.00001*i,47,'',0]);
  const {db,conn}=database([...nearby,['n900','Linde','hotel',10,49,'',0]]);
  t.after(()=>{db.close();conn.close();});
  assert.equal(search(db,{q:'Linde',view:[7.95,46.95,8.05,47.05]}).results[0].source,'n900');
});

test('short prefixes also match a word inside a nearby name', t=>{
  const {db,conn}=database([['n100','Hotel Steinberg','hotel',8,47,'',0]]);
  t.after(()=>{db.close();conn.close();});
  assert.equal(search(db,{q:'St',view:[7.95,46.95,8.05,47.05]}).results[0].source,'n100');
});

test('a saturated three-character index still finds longer local word prefixes', t=>{
  const common=Array.from({length:641},(_,i)=>['n'+(100+i),'Alpine '+i,'hotel',10,49,'Luzern',0]);
  const {db,conn}=database([...common,['n900','Alpenhotel Berg','hotel',8,47,'',0],
    ['n901','Hotel Luzernerhof','hotel',10,49,'',0]]);
  t.after(()=>{db.close();conn.close();});
  assert.equal(search(db,{q:'Berg Alpenho',view:[7.95,46.95,8.05,47.05]}).results[0].source,'n900');
  assert.equal(search(db,{q:'Luzerner',view:[7.95,46.95,8.05,47.05]}).results[0].source,'n901');
});

test('street abbreviations keep the full canonical match ahead of nearby prefixes', t=>{
  const streets=Array.from({length:450},(_,i)=>['s'+(100+i),'Bergstrasse '+i,'street',8,47,'',0]);
  const {db,conn}=database([...streets,['s900','Bergstraße','street',10,49,'',0]]);
  t.after(()=>{db.close();conn.close();});
  assert.equal(search(db,{q:'Bergstr',view:[7.95,46.95,8.05,47.05]}).results[0].source,'s900');
});

test('a mapped spelling beats a closer keyboard alternative in either direction',t=>{
  for(const [a,b] of [['Bodo','Bodø'],['Müller','Mueller'],['Cafe','Café']]) {
    const {db,conn}=database([['n100',a,'village',8,48,'',0],['n101',b,'city',11,49,'',1]]);
    t.after(()=>{db.close();conn.close();});
    assert.equal(search(db,{q:a,view:[10,48,12,50],limit:1}).results[0]?.source,'n100',a);
    assert.equal(search(db,{q:b,view,limit:1}).results[0]?.source,'n101',b);
  }
});

test('a full shortlist of folded matches keeps a place for the typed spelling',t=>{
  for(const size of [450,640]) {
    const nearby=Array.from({length:size},(_,i)=>['n'+(100+i),'Bodø','hotel',8,47,'',0]);
    const {db,conn}=database([...nearby,['n900','Bodo','hotel',11,49,'',0]]);
    t.after(()=>{db.close();conn.close();});
    assert.equal(search(db,{q:'Bodo',view:[7.95,46.95,8.05,47.05],limit:1}).results[0]?.source,'n900');
  }
});

test('a short accented prefix still finds distant keyboard spellings',t=>{
  const {db,conn}=database([['n100','Mueller','hotel',11,49,'',0]]);
  t.after(()=>{db.close();conn.close();});
  for(const q of ['Mü','Mu'])assert.ok(search(db,{q,view}).results.some(p=>p.source==='n100'),q);
});

test('corridor visits match a segment scan across block boundaries, crossings and hairpins',()=>{
  const line=[[0,0],[.1,0],[.1,.001],[0,.001],[.05,-.05],[.05,.05],[0,0]];
  const ds=lengths(line), project=routePositions(line,ds);
  // A vertex within the circle connects its two segments into one encounter.
  for(const point of [[.05,0],[.099,0],[0,0],[.08,.001],[.2,0]]) {
    for(const radius of [.05,.25,1]) {
      const expected=[];
      const off=([x,y])=>6371*Math.PI/180*Math.hypot((x-point[0])*Math.cos(point[1]*Math.PI/180),y-point[1]);
      for(let i=1;i<line.length;i++) {
        const a=line[i-1],b=line[i], c=Math.cos(point[1]*Math.PI/180);
        const dx=(b[0]-a[0])*c,dy=b[1]-a[1];
        const f=Math.max(0,Math.min(1,((point[0]-a[0])*c*dx+(point[1]-a[1])*dy)/(dx*dx+dy*dy)));
        const d=off(a.map((x,j)=>x+(b[j]-x)*f));
        if(d>radius) continue;
        const hit={distance:d,along:ds[i-1]+f*(ds[i]-ds[i-1]),total:ds.at(-1)};
        if(!expected.length || off(a)>radius) expected.push(hit);
        else if(d<expected.at(-1).distance)expected[expected.length-1]=hit;
      }
      assert.deepEqual(project(point,radius),expected);
    }
  }
  const crossing=routePositions(line,ds,[ds[4],ds[5]])([.05,0]);
  assert.ok(Math.abs(crossing.along-(ds[4]+ds[5])/2)<1e-8);
  assert.equal(project([.05,0]).along,ds[1]/2);
});

test('a single visit near a shared endpoint stays on the same side of a cut after simplification',()=>{
  for (const route of [[[0,0],[.1,0]],[[0,0],[.05,0],[.1,0]]]) {
    const ds=route.map(p=>p[0]*100);
    const before=routePositions(route,ds,[0,5]), after=routePositions(route,ds,[5,10]);
    for(const x of [.049,.051]) {
      assert.equal(before([x,0],.25).length,Number(x<.05));
      assert.equal(after([x,0],.25).length,Number(x>.05));
    }
  }
});
