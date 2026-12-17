import {test} from 'node:test';
import assert from 'node:assert/strict';
import {database} from './database.mjs';
import {fixture, settlements} from './relevance-cases.mjs';
import {measure, score, summarize} from './relevance.mjs';

test('fixture cases run through validation and both controls without a model', async t => {
  const {db,cases} = fixture();
  t.after(() => db.close());
  const parser = {parse() { throw new Error('No model'); }};
  assert.equal(new Set(cases.map(c => c.id)).size,cases.length);
  for (const c of cases) {
    const row = await measure(db,parser,c);
    assert.ok(row.submitted && row.resolved && row.literal);
    assert.equal(typeof row.metrics.interpretation,'boolean');
  }
  const invalid = {...cases[0],input:{q:'x'.repeat(241),view:cases[0].input.view}};
  await assert.rejects(measure(db,parser,invalid),/Invalid planner search request/);
});

test('settlement eligibility uses full normalized names before either view and ignores businesses', t => {
  const {db,conn} = database([
    ['n30','Kándel','hamlet',8,48,'',0],
    ['n31','Kandel Dorf','village',8,48,'',0],
    ['n32','München','restaurant',8,48,'',0],
  ]);
  t.after(() => { db.close(); conn.close(); });
  const {cases,distinct,excludedPlaces,excludedNames} = settlements(db);
  assert.deepEqual([distinct,excludedPlaces,excludedNames],[2,2,1]);
  assert.deepEqual(cases.map(c => c.input.q),['Kandel Dorf','Kandel Dorf','München','München']);
  assert.notDeepEqual(cases[0].input.view,cases[1].input.view);
});

test('the first wrong stage is independent of the destination rank and of legitimate alternatives', () => {
  const request = {type:'place',name:'A'};
  const city = {source:'n1',kind:'city',precision:'place'};
  const state = {...city,kind:'state',source:'n2'};
  const c = {meaning:request,allow:[city],tolerate:[state]};
  const assess = (results, sources=[]) => score(c,{request,results},new Set(sources));
  assert.equal(assess([]).stage,'candidate');
  assert.equal(assess([],['n1']).stage,'scoring or filtering');
  const second = assess([state,city]);
  assert.equal(second.stage,'ranking');
  assert.equal(second.misleading,false);
  assert.equal(second.top5,true);
  assert.equal(assess([...Array(5).fill(state),city]).top5,false);
  const wrong = score(c,{request:{type:'none'},results:[city]},new Set());
  assert.equal(wrong.stage,'interpretation');
  assert.equal(wrong.top1,true);
  assert.equal(assess([{...city,precision:'street'}]).misleading,true);
});

test('the same source on the wrong leg misses, and negatives have no destination denominator', () => {
  const request = {type:'places',what:['water'],where:{day:2}};
  const tap = {source:'n1',kind:'drinking_water',precision:'place'};
  const c = {meaning:request,allow:[tap],along:[1,2]};
  const answer = {request,results:[{...tap,position:{along:.5}}]};
  const metrics = score(c,answer,new Set(['n1']));
  assert.equal(metrics.stage,'occurrence');
  assert.equal(metrics.top5,false);
  const negative = score({meaning:request,allow:[]},{request,results:[]},new Set());
  const report = summarize([{family:'a',metrics},{family:'a',metrics:negative},{family:'a',ambiguity:'two',metrics}]);
  assert.deepEqual(report.a,{interpretation:[2,2],top1:[0,1],top5:[0,1],misleading:[1,2],empty:[1,2]});
  assert.deepEqual(report['a (ambiguous)'].empty,[0,1]);
});
