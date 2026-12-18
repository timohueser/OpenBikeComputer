import {test} from 'node:test';
import assert from 'node:assert/strict';
import {database} from './database.mjs';
import {search} from '../web/engine.mjs';
import {searchRuntime} from '../runtime.mjs';
import {openingHours} from '../hours.mjs';

const view = [7.9,46.9,8.1,47.1];

test('the street, municipality and postcode agree before a house can become a destination', async t=>{
  const {db,conn} = database([
    ['s27','Dorfstrasse','street',8,47,'Meiringen',0,'','','3860','ch'],
    ['s28','Dorfstrasse','street',8.4,47,'Engelberg',0,'Dorfweg','','6390','ch'],
    ['s29','Dorfstrasse','street',8.41,47,'Engelberg',0,'','','6391','ch'],
    ['n30','Engelberg','village',8.42,47,'Engelberg',.2,'','','6390','ch'],
    ['s31','Engelberg','street',8,47,'Eriz',0,'','','3619','ch'],
  ]);
  t.after(()=>{db.close();conn.close();});
  conn.exec(`INSERT INTO addresses VALUES (27,'5',8,47,'n1'),(28,'5',8.401,47,'n2'),
    (28,'6390',8.402,47,'n3'),(31,'6390',8,47,'n4')`);
  const runtime = searchRuntime({db,hours:openingHours('Europe/Zurich'),parser:{parse(){assert.fail()}}});
  for (const [q,source,precision,lon] of [
    ['Dorfstrasse 5, Engelberg','n2','house',8.401],
    ['Dorfstrasse 5, 6390 Engelberg','n2','house',8.401],
    ['5 Dorfstr. 6390 Engelberg','n2','house',8.401],
    ['Dorfweg 5 Engelberg 6390','n2','house',8.401],
    ['6390 Engelberg Dorfstrasse 5','n2','house',8.401],
    ['Dorfstrasse 5, 6391 Engelberg','s29','street',8.41],
    ['6390 Engelberg','n30','place',8.42],
  ]) {
    for (const request of [undefined,{type:'place',name:q}]) {
      const answer=await runtime.query({q,view,request});
      const p=answer.results[0];
      assert.deepEqual([p?.source,p?.precision,p?.lon,p?.lat],[source,precision,lon,47],q);
      assert.equal(!!answer.note,precision==='street',q);
      assert.equal(answer.notice,'',q);
    }
    const route=await runtime.query({q,view,here:[8,47],request:{type:'route',to:{name:q}}});
    const p=route.changes[0].points.at(-1);
    assert.deepEqual([p.source,p.precision,p.coordinate],[source,precision,[lon,47]],q);
    assert.equal(p.detail.includes('Street location only'),precision==='street');
  }
  const q='Dorfstrasse 5, 3860 Engelberg';
  const wrong=await runtime.query({q,view});
  assert.deepEqual(wrong.results,[]);
  assert.match(wrong.note,/postcode/);
  assert.equal(wrong.notice,'');
  assert.equal((await runtime.query({q,view,here:[8,47],request:{type:'route',to:{name:q}}})).type,'unresolved');
  assert.equal(runtime.reverse([8.401,47]).label,'Dorfstrasse 5, Engelberg');
});

test('numbers in names, long houses and compound house labels survive postcode matching',t=>{
  const {db,conn}=database([
    ['s27','Rue du 8 Mai','street',8,47,'Paris',0,'','','75001','fr'],
    ['s28','Studio','street',8,47,'Paris',0],
    ['n29','Studio 54','hotel',9,47,'Paris',0],
    ['s30','King Street','street',8,47,'London',0,'','','SW1A 1AA','gb'],
  ]);
  t.after(()=>{db.close();conn.close();});
  conn.exec(`INSERT INTO addresses VALUES (27,'12345',8,47,'n40'),(27,'5a',8,47,'n41'),
    (27,'5 7',8,47,'n42'),(27,'5 2b',8,47,'n43'),(28,'54',8,47,'n44'),(30,'1234',8,47,'n45')`);
  for (const [number,source] of [['12345','n40'],['5A','n41'],['5-7','n42'],['5/2b','n43']]) {
    const q=number+' Rue du 8 Mai, 75001 Paris';
    const p=search(db,{q,view}).results[0];
    assert.deepEqual([p?.source,p?.name],[source,'Rue du 8 Mai '+number],q);
  }
  assert.equal(search(db,{q:'Studio 54',view}).results[0].source,'n29');
  assert.equal(search(db,{q:'1234 King Street, London SW1A 1AA',view}).results[0].source,'n45');
});
