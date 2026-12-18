import assert from 'node:assert/strict';
import {test} from 'node:test';
import {openRegion} from '../installation.mjs';
import {suggest} from '../suggest.mjs';
import {search} from '../web/engine.mjs';
import {localQuery,localities} from '../local-query.mjs';
import {database} from './database.mjs';
import {fixture,observe} from './cost-work.mjs';
import {workload} from './cost-cases.mjs';
import {validateInput} from '../validation.mjs';

const view = [7.98,46.98,8.02,47.02];

test('distant matches cannot grow scoring, hydration or SQLite work on either B1 branch', t => {
  for (const size of [1500,6000]) {
    const data = fixture(size);
    t.after(data.close);
    const {db} = openRegion(data.dir,'cost');
    t.after(db.close);
    const probe = observe(data.files);
    t.after(probe.close);
    for (const q of ['St','Steinbergmatte','Stein-berg, matte!']) {
      const input = {q,view,limit:6};
      const work = probe.reset();
      const results = search(probe.db,input).results;
      assert.deepEqual(results,search(db,input).results);
      if (q === 'St') {
        // Every name has the same match and importance. Distance alone decides.
        assert.deepEqual(results.map(p => p.source),['n1','n2','n3','n4','n5','n6']);
        assert.equal(work.score.scored,6);
        assert.equal(work.hydrate.rows,6);
        assert.equal(work.compactPrefix.rows,641);
      } else {
        assert.equal(results.length,0);
        assert.ok(work.trigram.rows<=12*65);
        assert.ok(!work.score && !work.hydrate);
      }
      // Allow different SQLite plans, but less than one VM loop per distant
      // record in the larger fixture (even a bare rowid scan takes three steps).
      assert.ok(probe.steps()<18000, q+' '+size);
    }
  }
});

test('the same spelling read from two databases costs two lookups', t => {
  const files = [fixture(1),fixture(2)];
  for (const data of files) t.after(data.close);
  const probe = observe(files.flatMap(data=>data.files));
  t.after(probe.close);
  const work = probe.reset();
  search(probe.db,{q:'Steinbergmatte'});
  // Seven shared trigrams per term, before federating duplicate spellings.
  assert.equal(work.trigram.rows,7*(7+8));
});

test('the Germany replay sends valid requests and a changed plan to every unpinned night', () => {
  const {cases,sessions} = workload(null,true);
  for (const {input} of cases) validateInput(input);
  for (const inputs of Object.values(sessions)) inputs.forEach(validateInput);
  const {nights,edited} = sessions;
  assert.equal(nights.length,13);
  assert.equal(edited.length,13);
  assert.equal(new Set(nights.map(i=>JSON.stringify(i.request.where))).size,13);
  for (const input of edited) assert.notDeepEqual(input.plan.coordinates,nights[0].plan.coordinates);
});

test('replay checks the house and route location as well as result kinds', () => {
  const {cases} = workload(null,true);
  const check = id => cases.find(c=>c.id===id).check;
  const house = {precision:'house',name:'Habsburgerstraße 10',city:'Freiburg im Breisgau',lon:7.85434,lat:48.01003};
  assert.ok(check('address-free')([house]));
  assert.equal(check('address-free')([{...house,lon:7.85}]),false);
  const restaurant = {kind:'restaurant',position:{distance:.2,along:10}};
  assert.ok(check('long')([restaurant]));
  assert.equal(check('section')([restaurant]),false);
  assert.equal(check('long')([{kind:'restaurant'}]),false);
  assert.equal(check('long')([{...restaurant,position:{distance:2,along:10}}]),false);
});

test('a dense view narrows before scoring and keeps the nearest page', t=>{
  const data = fixture(6000,2000);
  t.after(data.close);
  const probe = observe(data.files);
  t.after(probe.close);
  const work = probe.reset();
  const result = search(probe.db,{q:'St',view,limit:100});
  assert.deepEqual(result.results.map(p=>p.source),Array.from({length:100},(_,i)=>'n'+(i+1)));
  assert.ok(result.hasMore);
  assert.ok(work.local.queries>1);
  assert.ok(work.score.scored<=1536);
  assert.equal(work.hydrate.rows,400);
  const typing=probe.reset();
  const suggestions=suggest(probe.db,{suggest:'St',view});
  assert.deepEqual(suggestions.results.map(p=>p.source),result.results.slice(0,6).map(p=>p.source));
  assert.equal(typing.brief.rows,64);
  assert.ok(!typing.hydrate && !typing.trigram);
});

test('a distant locality stays known and the selected streets share one house probe', t=>{
  const streets = Array.from({length:800},(_,i)=>['s'+(100+i),'Alpine','street',10,49,'',0]);
  const cities = Array.from({length:129},(_,i)=>['n'+(1000+i),'Town '+i,'city',9+i*.001,49,'',0]);
  const fixture = database([...streets,...cities,['n901','Alpine','city',11,49,'',1],
    ['s902','Alpine','street',8,47,'',0],['s903','Alpine','street',8.01,47,'',0]]);
  fixture.conn.exec("INSERT INTO addresses SELECT id,'10',lon,lat,'w'||source FROM places WHERE kind='street'");
  const probe = observe([fixture.file]);
  t.after(()=>{probe.close();fixture.db.close();fixture.conn.close();});
  const work = probe.reset();
  assert.equal(localQuery(probe.db,'restaurant in Alpine').request.where.near[0].name,'Alpine');
  const result = search(probe.db,{q:'Alpine 10',view});
  assert.equal(result.results[0].source,'ws902');
  assert.equal(work.house.queries,1);
  assert.equal(work.house.rows,2);
  assert.ok(work.score.scored<=3);
});

test('a saturated locality name uses geographic candidates before scoring',t=>{
  const towns=Array.from({length:1500},(_,i)=>['n'+(100+i),'Alpine','town',10+i*.001,49,'',0]);
  const data=database([...towns,['n40','Alpine','town',8,47,'',0],['n41','Alpine','shop',8,47,'',0]]);
  const probe=observe([data.file]);
  t.after(()=>{probe.close();data.db.close();data.conn.close();});
  const work=probe.reset();
  const found=localities(probe.db,'Alpine',[8,47]);
  assert.equal(found[0].source,'n40');
  assert.ok(found.every(p=>p.kind==='town'));
  assert.ok(work.category.scored<=130);
});

test('ambiguous numbers share one shortlist and one indexed house lookup on a common street',t=>{
  for (const size of [1500,6000]) {
    const streets=Array.from({length:size},(_,i)=>['s'+(100+i),'Alpine 8','street',10,49,'Far',0]);
    const data=database([...streets,
      ['s27','Alpine 8','street',8,47,'Here',0,'','','6390'],
      ['s28','Alpine 10','street',8,47,'Here',0,'','','6390']]);
    data.conn.exec("INSERT INTO addresses SELECT id,'10',lon,lat,'w'||source FROM places WHERE kind='street'");
    const probe=observe([data.file]);
    t.after(()=>{probe.close();data.db.close();data.conn.close();});
    const work=probe.reset();
    const result=search(probe.db,{q:'Alpine 8 10 6390 Here',view});
    assert.equal(result.results[0]?.source,'ws27');
    assert.equal(work.house.queries,1);
    assert.equal(work.house.rows,1);
    assert.match(work.house.plans[0],/address_lookup .*street_id=.*house=/);
    assert.ok(work.score.scored<=2);
    assert.equal(work.hydrate.rows,2);
    assert.ok(work.globalFTS.queries<=3);
  }
});

test('an overflowing house list never selects an arbitrary address or claims it is missing',t=>{
  const data=database();
  data.conn.exec(`WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1500)
    INSERT INTO addresses SELECT 10,'12',8,47,'n'||n FROM seq`);
  const probe=observe([data.file]);
  t.after(()=>{probe.close();data.db.close();data.conn.close();});
  const work=probe.reset();
  const result=search(probe.db,{q:'Kaiser Joseph Str 12',view});
  assert.deepEqual(result.results,[]);
  assert.match(result.note,/Too many houses/);
  assert.equal(work.house.rows,641);
});
