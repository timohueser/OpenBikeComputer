import assert from 'node:assert/strict';
import {test} from 'node:test';
import {openRegion} from '../installation.mjs';
import {search} from '../web/engine.mjs';
import {fixture,observe} from './cost-work.mjs';
import {workload} from './cost-cases.mjs';
import {validateInput} from '../validation.mjs';

test('work counters see scores before the SQL limit and preserve answers', t => {
  const data = fixture(500);
  t.after(data.close);
  const {db} = openRegion(data.dir,'cost');
  t.after(db.close);
  const probe = observe(data.files);
  t.after(probe.close);
  for (const q of ['St','Steinbergmatte']) {
    const input = {q,view:[7.98,46.98,8.02,47.02],limit:6};
    const work = probe.reset();
    const results = search(probe.db,input).results;
    assert.deepEqual(results,search(db,input).results);
    if (q === 'St') {
      assert.deepEqual(results.map(p => p.source),['n1','n2','n3','n4','n5','n6']);
      assert.equal(work.namePrefix.scored,506);
      assert.equal(work.globalFTS.scored,506);
      assert.equal(work.localFTS.scored,6);
      assert.equal(work.hydrate.rows,400);
    } else {
      assert.equal(results.length,0);
      assert.equal(work.trigram.scored,506);
      assert.equal(work.trigram.rows,256);
    }
  }
});

test('the same spelling scored in two databases costs two lookups', t => {
  const files = [fixture(1),fixture(2)];
  for (const data of files) t.after(data.close);
  const probe = observe(files.flatMap(data=>data.files));
  t.after(probe.close);
  const work = probe.reset();
  search(probe.db,{q:'Steinbergmatte'});
  assert.equal(work.trigram.scored,7+8);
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
