import {test} from 'node:test';
import assert from 'node:assert/strict';
import {database} from './database.mjs';
import {suggest} from '../suggest.mjs';
import {RequestError} from '../validation.mjs';
import {search} from '../web/engine.mjs';

const view=[7.8,47.9,7.95,48.05];

test('a suggestion needs only the local database and preserves selectable points',t=>{
  const {db,conn}=database([
    ['n27','Brunnen','village',7.9,48,'Brunnen',.2],
    ['n28','Engelberg','village',7.9,48,'Engelberg',.2],
    ['n29','東京都','city',139.69,35.68,'Tokyo',.8],
    ['n30','が','village',139.69,35.68,'Tokyo',.2],
  ]);
  t.after(()=>{db.close();conn.close();});
  conn.exec("INSERT INTO place_content VALUES(8,'invalid JSON','Q8')");
  const network=t.mock.method(globalThis,'fetch',()=>assert.fail('unexpected network request'));
  const lookup=q=>suggest(db,{suggest:q,view});
  assert.deepEqual(lookup('Hotel Kr'),{
    results:[
      ['n8','Freiburg',7.86,47.99],
      ['n9','München',11.57,48.13],
    ].map(([source,city,lon,lat])=>({
      source,name:'Hotel Krone',kind:'hotel',precision:'place',
      lon,lat,city,postcode:'',region:'',country:'de',west:lon,south:lat,east:lon,north:lat,
    })),
    attribution:['OSM contributors'],
  });
  assert.deepEqual(lookup('Kaiser-Joseph-Straße 12'),{results:[{
    source:'w123',name:'Kaiser-Joseph-Straße 12',kind:'address',precision:'house',
    lon:7.851,lat:47.991,city:'Freiburg',postcode:'',region:'',country:'de',
  }],attribution:['OSM contributors']});
  assert.deepEqual(lookup('Atlantis'),{results:[],attribution:['OSM contributors']});
  for (const [q,source] of [['Brunnen','n27'],['Engleberg','n28'],['東','n29'],['か\u3099','n30'],
    ['Kaiser-Joseph-Straße 77','s10'],['Kandel','n6']]) {
    const {source:id,precision,lon,lat}=lookup(q).results[0];
    const submitted=search(db,{q,view}).results[0];
    assert.equal(id,source,q);
    assert.deepEqual([id,precision,lon,lat],[submitted.source,submitted.precision,submitted.lon,submitted.lat],q);
  }
  assert.equal(network.mock.callCount(),0);
});

test('reject extra context and excessive input, skip short fragments before lookup',()=>{
  const db={metadata:{}};
  for (const extra of [{plan:{}},{here:[8,47]},{request:{}},{q:'anything'},{limit:7},
    {startDate:'2026-01-01'},{history:[]},{suggest:null},{suggest:'x'.repeat(241)},
    {view:[7.8123,47.9,8,48]},{view:[8,47,7,48]}])
    assert.throws(()=>suggest(db,{suggest:'Brunnen',view,...extra}),RequestError);
  for (const q of ['','...','S','a\u0308','7!','Б'])
    assert.deepEqual(suggest(db,{suggest:q,view}).results,[]);
});

test('a settlement prefix remains visible among exact namesakes in either search',t=>{
  const hotels=Array.from({length:8},(_,i)=>['n'+(100+i),'Engel','hotel',7.88+i*.01,48,'',0]);
  const {db,conn}=database([...hotels,['n27','Engelberg','village',8.4,47,'',.2]]);
  t.after(()=>{db.close();conn.close();});
  const rows=suggest(db,{suggest:'Engel',view}).results;
  assert.deepEqual(rows.map(p=>p.source),['n100','n27','n101','n102','n103','n104']);
  const submitted=search(db,{q:'Engel',view}).results;
  assert.deepEqual(rows.map(p=>p.source),submitted.slice(0,6).map(p=>p.source));
  assert.equal(submitted.length,9);
});
