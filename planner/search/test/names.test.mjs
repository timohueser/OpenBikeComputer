import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {openRegion} from '../installation.mjs';
import {openCells} from '../cells.mjs';
import {search,norm} from '../web/engine.mjs';
import {suggest} from '../suggest.mjs';
import {exact} from '../web/text.mjs';
import {retrieval} from '../web/retrieval.mjs';
import {answerQuery} from '../query.mjs';
import {openingHours} from '../hours.mjs';
import {names,localQueries} from './name-cases.mjs';

const view=[7.9,47.9,8.1,48.1];

test('the writer and offline packer serve the same mapped names in each script',async t=>{
  const dir=mkdtempSync(join(tmpdir(),'obc-names-'));
  const records=names.map(([name,,,tags,country_code],i)=>({object_id:i+1,country_code,osm_key:'place',osm_value:'city',
    address_type:'city',name:{name,...tags}}));
  const address={city:'नई दिल्ली','city:en':'New Delhi',street:'चाँदनी चौक'};
  records.push(
    {object_id:30,osm_key:'shop',osm_value:'bakery',name:{name:'Lotus'},address},
    {object_id:21,object_type:'W',osm_key:'highway',osm_value:'residential',address_type:'street',
      name:{name:address.street,'name:en':'Chandni Chowk'},address},
    {object_id:22,osm_key:'building',osm_value:'yes',address,housenumber:'12'},
    {object_id:23,object_type:'W',country_code:'ie',postcode:'D02 X285',osm_key:'highway',osm_value:'residential',address_type:'street',
      name:{name:'Shop Street','name:ga':'Sráid na Siopaí'}},
    {object_id:24,country_code:'ie',postcode:'D02 X285',osm_key:'building',osm_value:'yes',address:{street:'Shop Street'},housenumber:'7'});
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  execFileSync('python3',['-c',`import json,sys
from pathlib import Path
from tools.planner_grid_search import search_lookup, search_shard, search_metadata
sys.path.insert(0,'planner/search')
from writer import Writer
records=json.load(sys.stdin)
root=Path(sys.argv[1])
for component in ('pois','addresses'):
    writer=Writer('test',root/component,component)
    for p in records:
        writer.add({'object_type':'N','centroid':[8,48],'country_code':'in',**p})
    writer.finish({'bounds':[7,47,9,49]})
    lookup=root/(component+'.lookup')
    search_lookup(writer.path,lookup)
    search_shard(writer.path,lookup,root/(component+'.sqlite'),[7.9,47.9,8.1,48.1],search_metadata(writer.path))
`,dir],{cwd:new URL('../../..',import.meta.url),input:JSON.stringify(records)});
  const whole=openRegion(dir,'test').db;
  const cells=openCells(['pois','addresses'].map(c=>join(dir,c+'.sqlite')));
  t.after(()=>{whole.close();cells.close();});
  for(const db of [whole,cells]) {
    const keys=db.rows({sql:'SELECT term,source FROM {c}.names JOIN {c}.places ON id=place_id'});
    const compact=db.rows({sql:'SELECT term,source FROM {c}.compact_names JOIN {c}.places ON id=place_id'});
    const check=(q,source,name,kind)=>{
      const result=search(db,{q,view}).results[0];
      assert.deepEqual([result?.source,result?.name,result?.kind],[source,name,kind],q);
      if(db===whole) {
        const first=suggest(db,{suggest:q,view}).results[0];
        assert.deepEqual([first?.source,first?.precision,first?.lon,first?.lat],
          [source,result.precision,result.lon,result.lat],q);
      }
      return result;
    };
    for(const [i,[name,folded,queries]] of names.entries()) {
      const source='n'+(i+1);
      const terms=keys.filter(r=>r.source===source).map(r=>r.term);
      assert.equal(norm(name),folded);
      assert.ok(terms.includes(exact(name)),name);
      for(const key of [exact(name),folded])
        assert.ok(compact.some(r=>r.source===source&&r.term===key.replaceAll(' ','')),key);
      if(exact(name)!==folded)assert.ok(!terms.includes(folded),folded);
      for(const q of [name,...queries])check(q,source,name,'city');
    }
    assert.equal(check('New Delhi','n1','नई दिल्ली','city').aliases,'नई दिल्ली;New Delhi');
    for(const alias of ['Мюнхен','Historical','Metadata','Beograd'])
      assert.ok(!keys.some(r=>r.term===norm(alias)),alias);
    assert.deepEqual(db.rows({sql:'SELECT rowid AS id FROM {c}.terms WHERE terms MATCH ?',
      params:['name : "दिल्"*']}).map(r=>r.id),[1]);
    // A correction probes only compact_names. FTS and the local scan cannot mask a bad upper bound.
    assert.deepEqual(retrieval(db,view)('山𠀀','山𠀀',64),[[13]]);
    assert.equal(check('水𠀀𠀁𠀂𠀃','n13','山𠀀𠀁𠀂𠀃','city').why.correction,1);
    check('Chandni Chowk','s49e528f4a300a16c786e',address.street,'street');
    for(const street of [address.street,'Chandni Chowk'])
      check(street+' 12','n22',address.street+' 12','address');
    for(const street of ['Shop Street','Sráid na Siopaí'])
      for(const suffix of ['',' D02 X285']) check(street+' 7'+suffix,'n24','Shop Street 7','address');
    for(const q of localQueries) {
      const reply=await answerQuery(db,{q,view},{},openingHours('Europe/Berlin'));
      assert.equal(reply.request.near?.name,'नई दिल्ली',q);
      assert.equal(reply.results[0]?.source,'n30',q);
    }
  }
});
