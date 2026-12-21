import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,rmSync,mkdirSync,writeFileSync,copyFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {answerQuery} from '../query.mjs';
import {openRegion} from '../installation.mjs';
import {openCells} from '../cells.mjs';
import {search} from '../web/engine.mjs';
import {reverseAddress} from '../web/reverse.mjs';
import {openingHours} from '../hours.mjs';

const hours=openingHours('Europe/Berlin');
// Builds Photon place records into DIRECTORY/test.sqlite and opens it read-only.
function writePlaces(directory,records) {
  execFileSync('python3',['-c',`import json,sys
sys.path.insert(0,sys.argv[1])
from pathlib import Path
from writer import Writer
writer=Writer('test',Path(sys.argv[2]))
for place in json.load(sys.stdin): writer.add(place)
writer.finish({'bounds':[7,47,9,49]})`,new URL('..',import.meta.url).pathname,directory],{input:JSON.stringify(records)});
  return new DatabaseSync(join(directory,'test.sqlite'),{readOnly:true});
}

test('the POI builder retains contact aliases and descriptions for named and unnamed places',async()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-poi-details-'));
  const records=[
    {object_id:1,osm_key:'tourism',osm_value:'hotel',name:{name:'Hotel'},extra:{website:' https://hotel.example ',
      'contact:website':'https://other.example',phone:' +49 123 ','contact:phone':'+49 999',description:'Tents welcome.','description:en':'Other text'}},
    {object_id:2,osm_key:'natural',osm_value:'spring',kind:'spring',extra:{'website':' ','contact:website':'water.example',
      'contact:phone':'+33 456','description:fr':'Petite source avec robinet.'}},
    {object_id:3,osm_key:'tourism',osm_value:'camp_site',kind:'campsite',extra:{'description:en':'Small tents only.\nAsk at the farm.','description:de':'Nur kleine Zelte.'}},
    {object_id:4,osm_key:'amenity',osm_value:'drinking_water',extra:{}},
    {object_id:5,osm_key:'natural',osm_value:'spring',name:{name:'Unknown spring'}},
    {object_id:6,osm_key:'man_made',osm_value:'water_tap',kind:'undrinkable_water',name:{name:'Wash tap'}},
  ].map(p=>({object_type:'N',centroid:[8,48],...p}));
  let connection,db;
  try {
    connection=writePlaces(directory,records);
    db=openCells([join(directory,'test.sqlite')]);
    assert.equal(db.metadata.schema,7);
    const rows=connection.prepare('SELECT website,phone,description FROM places ORDER BY id').all().map(row=>({...row}));
    assert.deepEqual(rows,[
      {website:'https://hotel.example',phone:'+49 123',description:'Tents welcome.'},
      {website:'water.example',phone:'+33 456',description:'Petite source avec robinet.'},
      {website:'',phone:'',description:'Small tents only.\nAsk at the farm.'},
      {website:'',phone:'',description:''},
    ]);
    const result=await answerQuery(db,{source:'n2',q:'',view:[7,47,9,49]},
      {parse(){throw new Error('An ID lookup must not run the model');}},hours);
    assert.equal(result.results.length,1);
    assert.equal(result.results[0].description,rows[1].description);
    assert.equal(result.results[0].source,'n2');
    assert.equal((await answerQuery(db,{source:'n99',q:''},{},hours)).results.length,0);
  } finally {db?.close();connection?.close();rmSync(directory,{recursive:true,force:true});}
});

test('only mapped names reach the server and regenerated cell name indexes',async t=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-poi-names-'));
  t.after(()=>rmSync(directory,{recursive:true,force:true}));
  writePlaces(directory,[
    {object_id:1,osm_value:'restaurant'},
    {object_id:2,osm_value:'restaurant',name:{name:'Restaurant'}},
    {object_id:3,osm_value:'drinking_water'},
  ].map(p=>({object_type:'N',osm_key:'amenity',centroid:[8,48],...p}))).close();
  execFileSync('python3',['-c',`import sys
from pathlib import Path
from tools.planner_grid_search import search_lookup,search_shard,search_metadata
root=Path(sys.argv[1])
source,lookup=root/'test.sqlite',root/'lookup.sqlite'
search_lookup(source,lookup)
search_shard(source,lookup,root/'cell.sqlite',[7,47,9,49],search_metadata(source))
`,directory],{cwd:new URL('../../..',import.meta.url)});
  for(const file of ['test.sqlite','cell.sqlite']) {
    const db=openCells([join(directory,file)]),view=[7.99,47.99,8.01,48.01];
    try {
      for(const index of ['names','compact_names'])
        assert.deepEqual(db.rows({sql:`SELECT place_id,term FROM {c}.${index}`}).map(p=>[p.place_id,p.term]),[[2,'restaurant']]);
      assert.deepEqual(db.rows({sql:'SELECT term FROM {c}.lexicon'}).map(p=>p.term),['restaurant']);
      assert.deepEqual(db.rows({sql:"SELECT rowid FROM {c}.terms WHERE terms MATCH 'name:restaurant OR name:water'"}).map(p=>p.rowid),[2]);
      for(const q of ['Restaurant','Restau rant','Restaurrant','Re'])
        assert.deepEqual(search(db,{q,view}).results.map(p=>p.source),['n2'],q);
      assert.deepEqual(search(db,{q:'drinking water',view}).results,[]);
      const category=async kind=>(await answerQuery(db,{q:kind,view,request:{type:'places',what:[kind]}},{},hours)).results;
      assert.deepEqual((await category('restaurant')).map(p=>p.source),['n1','n2']);
      assert.deepEqual((await category('water')).map(p=>[p.source,p.name]),[['n3','drinking water']]);
    } finally {db.close();}
  }
});

test('a place keeps the tag ele as its height only when the tag is a plain number of metres',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-heights-'));
  const heights=[['1234',1234],[' 1234.5 ',1234.5],['1234 m',null],['-12',null],['+12',null],['1234,5',null],
    ['1234;1240',null],['1.2.3',null],['35000',null],['1'.repeat(21),null],['',null],[undefined,null]];
  const records=heights.map(([ele],i)=>({object_type:'N',object_id:i+1,centroid:[8,48],osm_key:'natural',osm_value:'peak',kind:'summit',
    name:{name:`Peak ${i}`},extra:ele===undefined?{}:{ele}}));
  let connection;
  try {
    connection=writePlaces(directory,records);
    assert.deepEqual(connection.prepare('SELECT ele FROM places ORDER BY id').all().map(row=>row.ele),heights.map(([,ele])=>ele));
  } finally {connection?.close();rmSync(directory,{recursive:true,force:true});}
});

test('caravan sites and shelters that give a rider no shelter get no record',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-unusable-'));
  const place=(object_id,osm_key,osm_value,kind)=>({object_type:'N',object_id,centroid:[8,48],osm_key,osm_value,kind,
    name:{name:`Place ${object_id}`}});
  const records=[place(1,'tourism','caravan_site','caravan_site'),place(2,'tourism','camp_site','caravan_site'),
    place(3,'amenity','shelter','other_shelter'),place(4,'tourism','camp_site','campsite'),place(5,'amenity','shelter','shelter')];
  let connection;
  try {
    connection=writePlaces(directory,records);
    assert.deepEqual(connection.prepare('SELECT kind,name FROM places ORDER BY id').all().map(row=>({...row})),[
      {kind:'campsite',name:'Place 4'},{kind:'shelter',name:'Place 5'},
    ]);
  } finally {connection?.close();rmSync(directory,{recursive:true,force:true});}
});

test('Swiss places keep the German canton name that selects cantonal holidays',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-cantons-'));
  const records=[
    {object_id:1,address:{state:'Graubünden/Grischun/Grigioni','state:de':'Graubünden','state:it':'Grigioni'}},
    {object_id:2,address:{state:'St. Gallen','state:de':'St. Gallen'}},
  ].map(p=>({object_type:'N',osm_key:'shop',osm_value:'bakery',name:{name:`Bakery ${p.object_id}`},centroid:[9.53,46.85],
    country_code:'ch',extra:{opening_hours:'Mo-Su 08:00-18:00; PH off'},...p}));
  let connection;
  try {
    connection=writePlaces(directory,records);
    const places=connection.prepare('SELECT * FROM places ORDER BY id').all();
    assert.deepEqual(places.map(p=>p.region),['Graubünden','Sankt Gallen']);
    const goodFriday={openDate:'2026-04-03'};
    for(const place of places)assert.equal(openingHours('Europe/Zurich').openingState(place,{},goodFriday),'closed');
  } finally {connection?.close();rmSync(directory,{recursive:true,force:true});}
});

test('each search component builds without the other writer or its policy files',()=>{
  for(const component of ['pois','addresses']) {
    const directory=mkdtempSync(join(tmpdir(),'obc-search-writer-'));
    let db;
    try {
      const files=['build.py','writer.py','records.py',`${component}.py`,'storage.py','index.py','schema.sql','indexes.sql','web/address-terms.json'];
      if(component==='pois')files.push('content.py','query/contract.json','place-kinds.json');
      for(const file of files) {
        mkdirSync(dirname(join(directory,file)),{recursive:true});
        copyFileSync(new URL('../'+file,import.meta.url),join(directory,file));
      }
      execFileSync('uv',['run','--locked','--project',new URL('../../..',import.meta.url).pathname,'--group','planner-search','python','-c',`import json,sys,zstandard
from pathlib import Path
from zoneinfo import ZoneInfo
sys.path.insert(0,sys.argv[1])
from build import build
root=Path(sys.argv[1])
records=[{'type':'NominatimDumpFile','content':{'data_timestamp':'2026-01-01T00:00:00Z'}},
 {'type':'Place','content':[{'object_type':'N','object_id':1,'osm_key':'tourism','osm_value':'camp_site','kind':'campsite',
  'centroid':[8,48],'country_code':'de','address':{'street':'Main','city':'Town'},'housenumber':'12'}]}]
dump=root/'source.jsonl.zst'
dump.write_bytes(zstandard.ZstdCompressor().compress(('\\n'.join(map(json.dumps,records))+'\\n').encode()))
build(dump,dump.name,root,sys.argv[2],'test',[7,47,9,49],['de'],ZoneInfo('Europe/Berlin'),'OSM')`,directory,component]);
      db=openCells([join(directory,'test.sqlite')]);
      if(component==='pois')assert.deepEqual(db.rows({sql:'SELECT kind FROM {c}.places'}).map(p=>p.kind),['campsite']);
      else assert.equal(reverseAddress(db,[8,48]),'Main 12, Town');
    } finally {db?.close();rmSync(directory,{recursive:true,force:true});}
  }
});

test('independent POI and address inputs preserve search, locality ownership and disjoint numeric identities',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-search-components-'));
  let installed;
  try {
    execFileSync('uv',['run','--locked','--project',new URL('../../..',import.meta.url).pathname,'--group','planner-search','python','-c',`import io,json,sys
sys.path.insert(0,sys.argv[1])
from pathlib import Path
from writer import Writer
from split import split_lines
common={'object_type':'N','centroid':[8,48],'country_code':'de','address':{'city':'Testville'}}
records=[
 {**common,'object_id':1,'osm_key':'place','osm_value':'city','address_type':'city','name':{'name':'Testville'}},
 {**common,'object_id':2,'osm_key':'highway','osm_value':'residential','address_type':'street','name':{'name':'Main Street'}},
 {**common,'object_id':3,'osm_key':'building','osm_value':'yes','housenumber':'12','address':{'city':'Testville','street':'Main Street'}},
 {**common,'object_id':4,'osm_key':'tourism','osm_value':'hotel','name':{'name':'Hotel View'},'housenumber':'14','address':{'city':'Testville','street':'Main Street'},'extra':{'description':'Tents welcome.'}},
 {**common,'object_id':5,'osm_key':'natural','osm_value':'spring','kind':'spring'}]
header={'type':'NominatimDumpFile','content':{'data_timestamp':'2026-01-01T00:00:00Z'}}
outputs={c:io.BytesIO() for c in ('pois','addresses')}
counts=split_lines([json.dumps(header),json.dumps({'type':'Place','content':records})],outputs)
assert counts=={'pois':3,'addresses':3},counts
single={c:io.BytesIO() for c in outputs}
def packed(obj):
 return json.dumps(obj,ensure_ascii=False,separators=(',',':')).encode()+b'\\n'
singles=[packed(header)]+[packed({'type':'Place','content':[record]}) for record in records]
assert split_lines(singles,single)==counts
for component,output in outputs.items():
 selected=[1,4,5] if component=='pois' else [2,3,4]
 assert single[component].getvalue()==singles[0]+b''.join(singles[i] for i in selected)
 lines=[json.loads(line) for line in output.getvalue().splitlines()]
 assert lines[0]==header
 writer=Writer('test',Path(sys.argv[2])/component,component)
 for p in lines[1]['content']: writer.add(p)
 writer.finish({'bounds':[7,47,9,49],'osm_sha256':'a'*64})
`,new URL('..',import.meta.url).pathname,directory]);
    installed=openRegion(directory,'test');
    const places=installed.db.rows({sql:'SELECT p.* FROM {c}.places p'});
    assert.equal(places.filter(p=>p.kind==='city').length,1);
    assert.equal(places.filter(p=>p.kind==='street').length,1);
    assert.equal(new Set(places.map(p=>p.id)).size,4);
    assert.ok(places.every(p=>p.country==='de'));
    for(const p of places)assert.ok(Number.isSafeInteger(p.id)&&p.id>0);
    assert.ok(places.find(p=>p.kind==='street').id>2**52);
    assert.ok(places.find(p=>p.kind==='hotel').id<2**52);
    assert.equal(search(installed.db,{q:'Hotel View',view:[7,47,9,49]}).results[0].description,'Tents welcome.');
    const reverse=reverseAddress(installed.db,[8,48]);
    assert.equal(reverse,'Main Street 12, Testville');
    const copy=new DatabaseSync(join(directory,'addresses/test.sqlite'));
    copy.prepare("UPDATE metadata SET value=? WHERE key='osm_sha256'").run(JSON.stringify('b'.repeat(64)));
    copy.close();
    assert.throws(()=>openRegion(directory,'test'),/one OSM source/);
  } finally {installed?.db.close();rmSync(directory,{recursive:true,force:true})}
});

test('street representatives, aliases and extents do not depend on source record order',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-street-groups-'));
  const connections=[];
  try {
    execFileSync('python3',['-c',`import sys
sys.path.insert(0,sys.argv[1])
from pathlib import Path
from writer import Writer
common={'object_type':'W','country_code':'de','address':{'city':'Testville','street':'Main Street'},'osm_key':'highway','osm_value':'residential','address_type':'street'}
records=[
 {**common,'object_id':20,'centroid':[8.02,48.01],'name':{'name':'Main Street','alt_name':'Main Road'}},
 {**common,'object_id':10,'centroid':[8,48],'name':{'name':'Main Street','name:de':'Hauptstraße'}},
 {**common,'object_id':10,'centroid':[8,48],'name':{'name':'Main Street'},'address':{**common['address'],'locality':'North'}},
 {**common,'object_id':30,'centroid':[8,48],'name':{'name':'A|B'},'address':{'city':'C'}},
 {**common,'object_id':31,'centroid':[8,48],'name':{'name':'A'},'address':{'city':'B|C'}},
 {**common,'object_id':40,'country_code':'at','centroid':[8.04,48.04],'name':{'name':'Main Street'}},
 {**common,'object_type':'N','object_id':1,'osm_key':'building','osm_value':'yes','address_type':'house','centroid':[8.01,48.02],'housenumber':'12'}]
for name,rows in [('forward',records),('reverse',list(reversed(records)))]:
 writer=Writer(name,Path(sys.argv[2]),'addresses')
 for row in rows: writer.add(row)
 writer.finish({'bounds':[7,47,9,49]})
`,new URL('..',import.meta.url).pathname,directory]);
    const read=name=>{
      const conn=new DatabaseSync(join(directory,`${name}.sqlite`),{readOnly:true});connections.push(conn);
      assert.equal(conn.prepare('SELECT count(*) n FROM place_contexts WHERE id NOT IN (SELECT context_id FROM place_records)').get().n,0);
      return conn.prepare('SELECT source,name,aliases,lon,lat,city,postcode,context,country,west,south,east,north FROM places ORDER BY name,country').all().map(r=>({...r}));
    };
    const forward=read('forward');
    assert.deepEqual(forward,read('reverse'));
    assert.equal(forward.length,4);
    const main=forward.find(r=>r.name==='Main Street'&&r.country==='de');
    const other=forward.find(r=>r.name==='Main Street'&&r.country==='at');
    assert.notEqual(main.source,other.source);
    assert.equal(other.lon,8.04);
    assert.equal(main.aliases,'Hauptstraße;Main Road;Main Street');
    assert.ok(!main.context.includes('North'));
    assert.equal(main.lon,8);
    assert.equal(main.lat,48);
    assert.equal(main.east,8.02);
    assert.equal(main.north,48.02);
  } finally {for(const c of connections)c.close();rmSync(directory,{recursive:true,force:true})}
});

test('the search step reads the landmark and peak content of every step that holds it',()=>{
  const directory=mkdtempSync(join(tmpdir(),'obc-search-step-'));
  const root=new URL('../../..',import.meta.url).pathname;
  const python=['run','--locked','--project',root,'--group','planner-search','python'];
  const attribution={source_url:'https://en.wikipedia.org/?oldid=1',revision:'1',license_url:'https://creativecommons.org/licenses/by-sa/4.0/'};
  const article={default_language:'en',variants:[{language:'en',text_pages:['A short article.'],attribution}]};
  let db;
  try {
    writeFileSync(join(directory,'content.json'),JSON.stringify({records:[
      {...article,qid:'Q1',name:'Castle',category:2,latitude:48,longitude:8},
      {...article,qid:'Q3',name:'Hot spring',category:16,latitude:48,longitude:8},
    ]}));
    writeFileSync(join(directory,'peaks.json'),JSON.stringify({records:[{...article,id:'Q2',name:'Peak'}],
      associations:[{node_id:2,article_id:'Q2',latitude:48.01,longitude:8.01}]}));
    execFileSync('uv',[...python,'-c',`import json,sys,zstandard
from pathlib import Path
records=[{'type':'NominatimDumpFile','content':{'data_timestamp':'2026-01-01T00:00:00Z'}},
 {'type':'Place','content':[{'object_type':'N','object_id':2,'osm_key':'natural','osm_value':'peak','kind':'summit',
  'name':{'name':'Peak'},'centroid':[8.01,48.01],'country_code':'de'}]}]
Path(sys.argv[1]).write_bytes(zstandard.ZstdCompressor().compress(('\\n'.join(map(json.dumps,records))+'\\n').encode()))`,join(directory,'pois.jsonl.zst')]);
    const request={step:'planner/search/pois',snapshots:{},layer_files:{},
      layers:{'planner/search/records':{'pois.jsonl.zst':join(directory,'pois.jsonl.zst')},
        'device/landmark-content/europe/test':{'landmarks/content.json':join(directory,'content.json')},
        'device/peak-content/europe/test':{'peaks/peaks.json':join(directory,'peaks.json')}},
      options:{component:'pois',region:'test',bounds:[7,47,9,49],countries:['DE'],time_zone:'Europe/Berlin',attribution:'OSM'},
      output:join(directory,'out'),metrics:join(directory,'metrics.json')};
    execFileSync('uv',[...python,'planner/search/build.py','--step'],{cwd:root,input:JSON.stringify(request)});
    db=new DatabaseSync(join(directory,'out/pois/test.sqlite'),{readOnly:true});
    const content=db.prepare('SELECT r.source,c.landmark_id FROM place_content c JOIN place_records r ON r.id=c.place_id ORDER BY r.source').all();
    assert.deepEqual(content.map(row=>[row.source,row.landmark_id]),[['Q1','Q1'],['Q3','Q3'],['n2',null]]);
    assert.equal(db.prepare("SELECT kind FROM place_records WHERE source='Q3'").get().kind,'attraction');
  } finally {db?.close();rmSync(directory,{recursive:true,force:true});}
});
