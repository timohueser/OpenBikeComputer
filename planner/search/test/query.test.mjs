import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {DatabaseSync} from 'node:sqlite';
import {database} from './database.mjs';
import categoryCases from './category-cases.json' with {type:'json'};
import {interpret,readings} from '../web/phrases.mjs';
import {localQuery} from '../local-query.mjs';
import {answerQuery} from '../query.mjs';
import {validateRequest,validateInput} from '../validation.mjs';
import {searchRuntime} from '../runtime.mjs';
import {nativeSearch} from '../native.mjs';
import {openingHours} from '../hours.mjs';
const {db}=database();
const input={q:'Kandel',view:[7.8,47.9,7.95,48.05]};
const never={parse(){throw new Error('Model must not run');}};
const hours=openingHours('Europe/Berlin');

test('shared runtime supplies one clock and explicit calendar capability for filtering and status', async()=>{
  const times=[], now=Date.parse('2026-09-28T10:00:00Z');
  const hours={
    openingState(_place,_filter,context){times.push(Date.parse(context.now));return 'open';},
    currentOpening(_place,time){times.push(time);return {state:'open'};}};
  assert.throws(()=>searchRuntime({db,parser:never}),/opening-hours adapters/);
  const runtime=searchRuntime({db,parser:never,hours,clock:()=>now});
  const result=await runtime.query({...input,q:'hotel',request:{type:'places',what:['hotel'],open:{now:true}}});
  assert.ok(result.results.length);assert.ok(times.length>result.results.length);
  assert.ok(times.every(time=>time===now));
  assert.deepEqual(result.results[0].hoursStatus,{state:'open'});
});

test('native JSON capabilities preserve complete replies, metadata and errors', async()=>{
  const fixture=database(), connection=new DatabaseSync(':memory:');
  connection.prepare('ATTACH DATABASE ? AS c0').run(fixture.file);
  const groups=()=>JSON.stringify([['c0']]);
  const native=nativeSearch({groups,
    run:(_group,sql,params)=>JSON.stringify({rows:connection.prepare(sql).all(...JSON.parse(params))})});
  const answer=await native.query({...input,q:'reverse this route',now:'2026-09-28T10:00:00Z'});
  assert.match(answer.notice,/structured request/);assert.equal(answer.canRetry,true);
  assert.deepEqual(answer.attribution,['OSM contributors']);
  fixture.conn.exec("UPDATE place_records SET website='https://bakery.example',phone='+49 123',description='Bread and coffee.' WHERE source='n1'");
  const details=await native.query({...input,q:'',source:'n1'});
  assert.equal(details.notice,undefined);
  assert.equal(details.results[0].website,'https://bakery.example');
  assert.equal(details.results[0].phone,'+49 123');
  assert.equal(details.results[0].description,'Bread and coffee.');
  for(const source of ['n1 OR 1=1','poi-1',4,'w0'])assert.throws(()=>validateInput({...input,source}));
  assert.throws(()=>nativeSearch({groups,run:()=>JSON.stringify({error:'Cannot read cell'})}),/Cannot read cell/);
  connection.close();fixture.db.close();fixture.conn.close();
});

test('exact names and typed chip edits bypass the model, sentences invoke it',async()=>{
  const exact=await answerQuery(db,input,never,hours);
  assert.equal(exact.notice,'');assert.equal(exact.request.type,'place');
  const edited=await answerQuery(db,{...input,q:'a different typed sentence',request:{type:'place',name:'Kandel'}},never,hours);
  assert.equal(edited.notice,'');assert.equal(edited.results[0].name,'Kandel');
  let text;
  const parsed=await answerQuery(db,{...input,q:'reverse the route'}, {async parse(q){text=q;return {request:{type:'reverse'},elapsed:12};}},hours);
  assert.equal(text,'reverse the route');assert.equal(parsed.request.type,'reverse');
  assert.equal(parsed.type,'unresolved');assert.match(parsed.note,/route first/);
});
test('a search near the rider without a position tells the client to ask for it',async()=>{
  const answer=await answerQuery(db,{...input,q:'bakery near me',request:{type:'places',what:['bakery'],where:{scope:'here'}}},never,hours);
  assert.equal(answer.type,'unresolved');assert.equal(answer.code,'location');
});
test('sentences stop at 80 characters and literal searches at 240',async t=>{
  const q='Please reverse the planned route so that I can ride back home the very same way.';
  const parser={parse:t.mock.fn(()=>({request:{type:'reverse'},elapsed:1}))};
  const name='Auberge de la vallée '.repeat(11)+'des Alpes';
  const {db,conn}=database([['n29',name,'hotel',7.85,47.99,'Freiburg',0]]);
  t.after(()=>{db.close();conn.close();});
  const {query}=searchRuntime({db,parser,hours});
  assert.equal(q.length,80);
  assert.equal((await query({...input,q})).request.type,'reverse');
  const long=await query({...input,q:q+'!'});
  assert.match(long.notice,/80 characters/);
  assert.deepEqual(long.request,{type:'place',name:q+'!'});
  assert.equal(name.length,240);
  const literal=await query({...input,q:name});
  assert.equal(literal.results[0].name,name);
  assert.equal((await query({...input,q:name,request:{type:'place',name:'Kandel'}})).notice,'');
  await assert.rejects(query({...input,q:name+'x'}),/Invalid planner search request/);
  assert.equal(parser.parse.mock.callCount(),1);
});
test('token overflow and incomplete edits cannot propose changes on a real plan',async()=>{
  const plan={coordinates:[[7.85,47.99],[7.86,47.99]],days:[]};
  // The pinned tokenizer puts the day number just outside the 64-token window.
  const q='reverse '+'.'.repeat(58)+' only day 2';
  const overflow=await answerQuery(db,{...input,q,plan},{parse:()=>({
    request:{type:'none',ignored:[q]},overflow:true,elapsed:0,
  })},hours);
  assert.match(overflow.notice,/entire sentence/);
  assert.equal(overflow.canRetry,false);
  assert.deepEqual(overflow.request,{type:'place',name:q,ignored:[q]});
  const partial=await answerQuery(db,{...input,q:'reverse only day 2',plan},{parse:()=>({
    request:{type:'reverse',ignored:['only day 2']},elapsed:1,
  })},hours);
  assert.match(partial.notice,/route change/);
  assert.deepEqual(partial.request.ignored,['only day 2']);
  assert.equal(partial.request.type,'place');
  assert.equal(partial.changes,undefined);
});
test('out-of-domain and unavailable-model results stay visible and cannot edit the plan',async t=>{
  const out=await answerQuery(db,{...input,q:'write me a poem'}, {async parse(){return {request:{type:'none',ignored:['poem']},elapsed:1};}},hours);
  assert.equal(out.type,'places');assert.match(out.notice,/not understood/);assert.deepEqual(out.request.ignored,['poem']);
  const offline=await answerQuery(db,{...input,q:'show water after day two'}, {async parse(){throw new Error('Runtime stopped.');}},hours);
  assert.match(offline.notice,/Runtime stopped/);assert.equal(offline.canRetry,true);assert.equal(offline.type,'places');
  const log=t.mock.method(console,'error',()=>{});
  const drifted=await answerQuery(db,{...input,q:'show water after day two'}, {async parse(){return {request:{type:'places',what:['moon_base']},elapsed:1};}},hours);
  assert.match(drifted.notice,/unsupported request/);assert.equal(drifted.canRetry,false);assert.equal(drifted.type,'places');
  assert.equal(log.mock.callCount(),1);
});
test('the API accepts every archived decoder request in all four evaluation languages',()=>{
  for(const language of ['en','de','fr','it']) {
    const rows=readFileSync(new URL(`../query/testset/${language}.jsonl`,import.meta.url),'utf8').trim().split('\n').map(JSON.parse);
    for(const row of rows)validateRequest(row.request);
  }
});

test('plain categories inherit pointing and cuisine filters stay visible and removable',async()=>{
  const category=await answerQuery(db,{...input,q:'hotel',pointing:{anchor:[11.57,48.13]}},never,hours);
  assert.equal(category.results[0].city,'München');
  const pizza=await answerQuery(db,{...input,q:'pizza'},never,hours);
  assert.equal(pizza.request.cuisine,'pizza');assert.ok(pizza.results.some(p=>p.name==='La Luna'));
  const request={...pizza.request};delete request.cuisine;
  const anyFood=await answerQuery(db,{...input,q:'pizza',request},never,hours);
  assert.ok(anyFood.results.some(p=>p.name==='Asia Wok'));assert.equal(anyFood.request.cuisine,undefined);
  const doner=await answerQuery(db,{...input,q:'Döner'},never,hours);
  assert.deepEqual(new Set(doner.results.map(p=>p.source)),new Set(['n17','n19']));
});

test('literal names and bilingual categories keep an explicit locality without the model', async () => {
  const {db} = database([
    ['r27','Teningen','town',7.81,48.13,'Teningen',.2],
    ['n28','Lidl','supermarket',7.815,48.129,'Teningen',0],
    ['n29','ALDI Süd','supermarket',7.845,48.117,'Emmendingen',0],
    ['n30','ALDI','supermarket',9.18,48.77,'Stuttgart',0],
    ['n31','Berggasthaus Kandelhof','restaurant',8.018,48.063,'Waldkirch',0],
  ]);
  for (const q of ['Lidl in Teningen', 'Lidl Teningen', 'Aldi in Teningen']) {
    const r = await answerQuery(db, {...input, q}, never,hours);
    assert.equal(r.notice, '');
    assert.equal(r.request.type, 'place');
    assert.ok(r.results.length);
    assert.ok(r.results.every(p => p.distance < 5));
    assert.match(r.area, /Teningen/);
    assert.ok(r.results.every(p => p.city !== 'Stuttgart'));
  }
  for (const q of ['Shop Teningen', 'Shop in Teningen', 'Supermarkt Teningen', 'shops in Teningen']) {
    const r = await answerQuery(db, {...input, q}, never,hours);
    assert.equal(r.notice, '');
    assert.ok(r.results.some(p => p.name === 'Lidl'));
    assert.ok(r.results.every(p => p.kind === 'supermarket' && p.distance < 5));
  }
  const inn = await answerQuery(db, {...input, q:'Berggasthaus Kandel'}, never,hours);
  assert.equal(inn.request.type, 'place');
  assert.equal(inn.results[0].name, 'Berggasthaus Kandelhof');
  assert.equal(inn.notice, '');
});

test('category searches include the shared device service subtypes', async () => {
  const {db,conn}=database([
    ['n90','Tap','water_tap',7.85,47.99,'Freiburg',.1],
    ['n92','Motel','motel',7.85,47.99,'Freiburg',.1],
  ]);
  assert.ok((await answerQuery(db,{...input,q:'water'},never,hours)).results.some(p=>p.source==='n90'));
  assert.ok((await answerQuery(db,{...input,q:'accommodation'},never,hours)).results.some(p=>p.source==='n92'));
  conn.close();
});

test('submitted categories agree with structured searches without inference', async t=>{
  const {db,conn}=database([
    ['n30','Brunnen','village',11.576,48.137,'Brunnen',0],
    ['n31','Brunnen','fountain',7.85,48,'Freiburg',0],
    ['n32','Brunnen','summit',7.85,48,'Freiburg',.9],
    ['n33','Meiringen','village',7.85,48,'Meiringen',.2],
    ['n34','Meiringen','train_station',7.851,48,'Meiringen',0],
    ['n39','Meiringen Station Restaurant','restaurant',7.81,47.91,'Freiburg',0],
    ['n35','Station','hamlet',11.57,48,'Station',0],
    ['n37','Brunnen','locality',7.85,48,'Freiburg',0],
    ['n38','Engelberg','village',7.85,48,'Engelberg',.2],
    ['n36','Restaurant','restaurant',7.81,47.91,'Freiburg',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const parser=t.mock.method(never,'parse');
  const runtime=searchRuntime({db,parser:never,hours});
  for (const [q,kind,anchor,source] of [
    ['restaurants in Brunnen','restaurant','Brunnen','n21'],
    ['Brunnen Restaurants','restaurant','Brunnen','n21'],
    ['Engelberg Hotels','hotel','Engelberg','n8'],
    ...['Meiringen station','station in Meiringen','Bahnhof Meiringen','Meiringen Bahnhof',
      'gare de Meiringen','Meiringen gare','stazione di Meiringen','Meiringen stazione']
      .map(q=>[q,'train_station','Meiringen','n34']),
    ['restaurrant','restaurant',null,'n16'],
  ]) await t.test(q,async()=>{
    const request={type:'places',what:[kind],...(anchor && {where:{near:[{name:anchor}]}})};
    const submitted=await runtime.query({...input,q});
    const control=await runtime.query({...input,q,request});
    assert.deepEqual(submitted.request,request);
    assert.deepEqual(submitted.results.map(p=>p.source),control.results.map(p=>p.source));
    assert.equal(submitted.results[0]?.source,source);
    assert.equal(parser.mock.callCount(),0);
  });
});

test('whole-word corrections work with and without indexed display labels and never propose edits', async t=>{
  const parser={parse:t.mock.fn(()=>({request:{type:'reverse'}}))};
  for(const extra of [[],[['n37','Restaurant','restaurant',7.85,48,'Freiburg',0]]]) {
    const {db,conn}=database(extra);
    t.after(()=>{db.close();conn.close();});
    for(const [q,kind] of Object.entries(categoryCases)) {
      const result=await answerQuery(db,{...input,q},parser,hours);
      assert.deepEqual(result.request,{type:'places',what:[kind]},q);
      assert.equal(result.type,'places');
    }
  }
  assert.equal(parser.parse.mock.callCount(),0);
  for(const q of ['Bern','Gars','Restauranthof','Angerberg'])assert.equal(interpret(q).request.type,'place',q);
});

test('whole mapped destinations outrank guesses and retain explicit alternatives', async t=>{
  const names=['Engelberg','Angerberg','Alpnach Dorf','St. Niklaus','Hotel Bellevue Engelberg',
    'Bellevue','Restaurat','Brunnen','Hotel Engelberg'];
  const {db,conn}=database(names.map((name,i)=>['n'+(100+i),name,name.startsWith('Hotel')?'hotel':'village',7.85,48,'',.2]));
  t.after(()=>{db.close();conn.close();});
  const runtime=searchRuntime({db,parser:never,hours});
  for (const q of [...names,'Engleberg']) {
    const result=await runtime.query({...input,q});
    assert.equal(result.notice,'');
    assert.deepEqual(result.request,{type:'place',name:q},q);
    assert.equal(result.results[0]?.name,q==='Engleberg'?'Engelberg':q,q);
  }
  const q='Brunnen';
  const [alternative]=(await runtime.query({...input,q})).alternatives;
  assert.deepEqual(alternative,{type:'places',what:['fountain']});
  assert.deepEqual((await runtime.query({...input,q,request:alternative})).request,alternative);
  assert.equal((await runtime.query({...input,q:'hotel',source:'n104'})).results[0].name,names[4]);
});

test('qualified searches expose actual namesakes and an explicit source wins or fails closed',async t=>{
  const {db,conn}=database([
    ['n50','Brunnen','village',7.85,48,'Freiburg',0],
    ['n51','Brunnen','town',11.576,48.137,'München',0],
    ['n52','Brunnen','fountain',7.85,48,'Freiburg',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const runtime=searchRuntime({db,parser:never,hours});
  const q='Restaurants in Brunnen';
  const {request,anchor}=await runtime.query({...input,q});
  assert.equal(anchor.source,'n50');
  assert.deepEqual(anchor.alternatives.map(a=>a.source),['n51']);
  const choose=source=>runtime.query({...input,q,request:{...request,where:{near:[{name:'Brunnen',source}]}}});
  assert.equal((await choose('n51')).results[0].source,'n21');
  assert.equal((await choose('n52')).anchor.kind,'fountain');
  assert.equal((await choose('n53')).type,'unresolved');
  await assert.rejects(choose('n0'),/Invalid/);
});

test('the same spans drive local interpretation and preserve cuisine and connector meaning',async()=>{
  for(const [connector,relation] of [['a','at'],['vicino a','near']]) {
    const q='  pizzerie '+connector+'  München ';
    const {reading}=localQuery(db,q);
    assert.equal(reading.relation,relation);
    assert.equal(q.slice(...reading.place),'München');
    assert.equal(q.slice(...reading.category),'pizzerie');
    const result=await answerQuery(db,{...input,q},never,hours);
    assert.equal(result.request.cuisine,'pizza');
    assert.deepEqual(result.results.map(p=>p.source),['n21']);
  }
  const text='🚲  gare de St.  Niklaus';
  const reading=[...readings(text)].find(r=>r.kind==='train_station');
  assert.deepEqual(reading.place,[12,text.length]);
  assert.equal(text.slice(...reading.place),'St.  Niklaus');
});

test('short day and distance searches preserve the complete filter without inference',async()=>{
  const km=value=>({value,unit:'km'});
  const end={along:{ref:'end',to:km(9)}};
  for(const [q,kind,where,radius] of [
    ['fast fod 9km before finish','fast_food',end],
    ['9 km vor Ziel Apotheke','pharmacy',end],
    ['Apotheke 9 km vor Tourende','pharmacy',end],
    ['boulangerie 9 derniers km','bakery',end],
    ['ultimi 9km acqua','water',end],
    ['bakery last 9km to the finish','bakery',end],
    ['Apotheke auf den letzten 9km bis zum Ziel','pharmacy',end],
    ['café sur les 9 derniers km du parcours','cafe',end],
    ["acqua ultimi 9km prima dell’arrivo",'water',end],
    ['eau dans les 3km à venir','water',{along:{ref:'here',to:km(3)}}],
    ['acqua nei 3km a venire','water',{along:{ref:'here',to:km(3)}}],
    ['pharmacie à 450m max de moi','pharmacy',{scope:'here'},km(.45)],
    ["café à moins de 450m d'ici",'cafe',{scope:'here'},km(.45)],
    ['acqua entro 450m da qui','water',{scope:'here'},km(.45)],
    ['water within 450m from my location','water',{scope:'here'},km(.45)],
    ['acqua nei dintorni della partenza','water',{scope:'route',part:'start'}],
    ['café à proximité du départ','cafe',{scope:'route',part:'start'}],
    ['farmacia più vicina a me','pharmacy',{scope:'here'}],
    ['eau sur la fin du parcours','water',{scope:'route',part:'end',section:true}],
    ['water next 3km','water',{along:{ref:'here',to:km(3)}}],
    ['bike shop 450m','bike_shop',{scope:'here'},km(.45)],
    ['bikeshop 650 meters','bike_shop',{scope:'here'},km(.65)],
    ['bakeshop 650 meters','bakery',{scope:'here'},km(.65)],
    ['pharmacy within 215m','pharmacy',{scope:'here'},km(.215)],
    ['unter 2km Wasser','water',{scope:'here'},km(2)],
    ['eau à moins de 800m','water',{scope:'here'},km(.8)],
    ['acqua entro 350m','water',{scope:'here'},km(.35)],
    ['raggio 1,75km acqua','water',{scope:'here'},km(1.75)],
    ['Wasser 250 Meter Umkreis','water',{scope:'here'},km(.25)],
    ['eau 4 prochains kilomètres','water',{along:{ref:'here',to:km(4)}}],
    ['first 4km water','water',{along:{ref:'start',to:km(4)}}],
    ['first kilometers water','water',{scope:'route',part:'start',section:true}],
    ['water first leg','water',{day:1}],
    ['bakery last 10km day 2','bakery',{day:2,along:{ref:'end',to:km(10)}}],
    ['bakery last 10km of day two','bakery',{day:2,along:{ref:'end',to:km(10)}}],
    ['food 500m off route','food',{scope:'route'},km(.5)],
    ['water after km 30','water',{along:{ref:'km',from:km(30)}}],
    ['toilettes avant km 12','toilets',{along:{ref:'km',to:km(12)}}],
    ['Tag 3 erste 4 km Apotheke','pharmacy',{day:3,along:{ref:'start',to:km(4)}}],
    ['eau jour 2 dans les 8 derniers km','water',{day:2,along:{ref:'end',to:km(8)}}],
    ['acqua negli ultimi 6 km giorno 4','water',{day:4,along:{ref:'end',to:km(6)}}],
    ['water between km 40 and 60','water',{along:{ref:'km',from:km(40),to:km(60)}}],
    ['km 3,5–7 Bäckerei','bakery',{along:{ref:'km',from:km(3.5),to:km(7)}}],
    ['supermarket near end of day two','supermarket',{day:2,part:'end'}],
    ['café près du point de départ','cafe',{scope:'route',part:'start'}],
    ['Apotheke beim Zielpunkt','pharmacy',{scope:'route',part:'end'}],
    ['coffee near my current position','cafe',{scope:'here'}],
    ['acqua nei primi km del percorso','water',{scope:'route',part:'start',section:true}],
    ['eau dans les 9km avant la fin','water',end],
    ['coffee first half day one','cafe',{day:1,before:{day:1,part:'middle'}}],
    ['day two second half coffee','cafe',{day:2,after:{day:2,part:'middle'}}],
    ['Kaffee erste Hälfte Tag 2','cafe',{day:2,before:{day:2,part:'middle'}}],
    ['café première moitié du jour 2','cafe',{day:2,before:{day:2,part:'middle'}}],
    ['acqua seconda metà giorno 2','water',{day:2,after:{day:2,part:'middle'}}],
    ['pharmacy last few miles','pharmacy',{scope:'route',part:'end',section:true}],
    ['auf dem ersten Teilstück Wasser','water',{scope:'route',part:'start',section:true}],
    ['Wasser im Schlussabschnitt','water',{scope:'route',part:'end',section:true}],
    ['Wasser zu Beginn der Tour','water',{scope:'route',part:'start',section:true}],
    ["eau fin d'itinéraire",'water',{scope:'route',part:'end',section:true}],
    ['acqua nel tratto iniziale','water',{scope:'route',part:'start',section:true}],
    ['cycle shop at start','bike_shop',{scope:'route',part:'start'}],
    ['cycle shop first stretch','bike_shop',{scope:'route',part:'start',section:true}],
    ['am Start Bäckerei','bakery',{scope:'route',part:'start'}],
    ['Bäckerei am Anfang','bakery',{scope:'route',part:'start',section:true}],
    ['café au départ','cafe',{scope:'route',part:'start'}],
    ['café au début','cafe',{scope:'route',part:'start',section:true}],
    ['acqua alla partenza','water',{scope:'route',part:'start'}],
    ['acqua ultimo tratto','water',{scope:'route',part:'end',section:true}],
    ['1,25 km Wasser','water',{scope:'here'},km(1.25)],
    ['bakery km 20','bakery',{along:{ref:'km',at:km(20)}}],
    ['cafe d2','cafe',{day:2}], ['Tag 3 Wasser','water',{day:3}],
    ['j4 pharmacie','pharmacy',{day:4}], ['acqua g5','water',{day:5}],
  ]) {
    const answer=await answerQuery(db,{...input,q},never,hours);
    assert.equal(answer.notice,'',q);
    assert.deepEqual(answer.request,{type:'places',what:[kind],where,...(radius && {radius})},q);
    validateRequest(answer.request);
  }
  for(const q of ['Hotel D2','Cafe 450m','Bar km 5','Cafe Last Mile','Hotel First Section','Hotel am Start'])
    assert.deepEqual(interpret(q,{whole:true}).request,{type:'place',name:q});
  for(const q of ['water 20','hotel 48 Main St','water -4km','cafe d2 open','water 1km 2km','coffee first half day one open now',
    'coffee first half day -1','water 1km uphill','water 100001km','bike shop 450m open today','water 24 hours','water last 8km closed',
    'water km 9–4','water day 2 5km','water day 3 next 8km','water last 8km day 2 after lunch',
    'water first 9km before finish','water last 9km from me','café à 300m max de Paris','water 9km from finish',
    'water 9km here of the route'])
    assert.equal(interpret(q).request.type,'place',q);
});

test('a calendar day needs a trip date and never supplies a presumed overnight destination',async()=>{
  const plan={coordinates:[[7.82,47.99],[7.9,47.99]],km:[0,6],days:[{number:1,from:0,to:2},{number:2,from:2,to:6}]};
  const dated={...input,plan,startDate:'2026-03-01',now:'2026-03-02T12:00:00Z',timeZone:'UTC'};
  for(const q of ['coffee tonight','Kaffee heute Abend','café ce soir','caffè stasera']) {
    const unknown=await answerQuery(db,{...input,plan,q},never,hours);
    assert.equal(unknown.type,'unresolved',q);
    assert.match(unknown.notice,/Which day/);
    const known=await answerQuery(db,{...dated,q},never,hours);
    assert.deepEqual(known.request.where,{day:'today',part:'end'});
    assert.equal(known.type,'places',q);
  }
  const vague=await answerQuery(db,{...dated,q:"supermarket near tonight's campsite"},never,hours);
  assert.equal(vague.type,'unresolved');
  assert.equal(vague.request.type,'none');
  assert.deepEqual(vague.results,[]);
  const q='supermarket near first overnight stop';
  const night=await answerQuery(db,{...input,plan,q},never,hours);
  assert.deepEqual(night.request.where,{day:1,part:'end'});
  assert.equal((await answerQuery(db,{...input,q},never,hours)).type,'unresolved');
  for(const [q,range] of [['coffee last 1 km day 2',[5,6]],['coffee day two first 1km',[2,3]],['coffee km 2-4',[2,4]]]) {
    const answer=await answerQuery(db,{...input,plan,q},never,hours);
    assert.deepEqual(answer.range,range,q);
  }
});

test('before the first climb uses the start of the climb in the supplied profile',async()=>{
  const q='food before first climb';
  const plan={coordinates:[[7.82,47.99],[7.9,47.99]],km:[0,6],days:[],
    segments:[{kind:'descent',from:0,to:1},{kind:'climb',from:2,to:3},{kind:'climb',from:4,to:5}]};
  const found=await answerQuery(db,{...input,plan,q},never,hours);
  assert.deepEqual(found.range,[0,2]);
  validateRequest(found.request);
  for(const segments of [undefined,[],[{kind:'climb',from:0,to:3}]]) {
    const missing=await answerQuery(db,{...input,plan:{...plan,segments},q},never,hours);
    assert.equal(missing.type,'unresolved');
    assert.deepEqual(missing.results,[]);
  }
});

test('a half is measured from the selected day’s own start and end',async()=>{
  const plan={coordinates:[[7.82,47.99],[7.9,47.99]],km:[0,6],days:[{number:1,from:0,to:2},{number:2,from:2,to:6}]};
  for(const [q,range,area] of [
    ['coffee first half day one',[0,1],'First half of Day 1'],
    ['coffee in the first half of day 2',[2,4],'First half of Day 2'],
    ['coffee d2 second half',[4,6],'Second half of Day 2'],
  ]) {
    const answer=await answerQuery(db,{...input,q,plan},never,hours);
    assert.deepEqual(answer.range,range,answer.note || q);
    assert.equal(answer.area,area);
    assert.equal(answer.notice,'');
  }
  const parser={parse:()=>({request:{type:'places',what:['cafe'],where:{day:1},ignored:[]}})};
  const partial=await answerQuery(db,{...input,q:'coffee first half day onex',plan},parser,hours);
  assert.deepEqual(partial.range,[0,2]);
  assert.match(partial.notice,/half of the day/);
});

test('a radius follows the rider unless an explicit search area is selected',async t=>{
  const {db,conn}=database([
    ['n60','Rider cafe','cafe',8,47,'',0],
    ['n61','Map cafe','cafe',8.1,47,'',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const q='cafe within 200m', view=[8.09,46.99,8.11,47.01], here=[8,47];
  const request={type:'places',what:['cafe'],radius:{value:.2,unit:'km'}};
  const search=extra=>answerQuery(db,{q,view,here,...extra},never,hours);
  for(const extra of [{},{request},{request,pointing:{anchor:here}}])
    assert.deepEqual((await search(extra)).results.map(p=>p.source),['n60']);
  for(const extra of [{request:{...request,where:{scope:'view'}}},{request,pointing:{anchor:[8.1,47]}}])
    assert.deepEqual((await search(extra)).results.map(p=>p.source),['n61']);
  for(const extra of [{},{request}])
    assert.equal((await search({...extra,here:undefined})).code,'location');
});

test('a category and one endpoint word use the route without taking over names or sentences',async t=>{
  const {db,conn}=database([
    ['n51','First shop','supermarket',7.81,48,'',0],
    ['n52','Last shop','supermarket',7.949,48,'',0],
    ['n53','Bakery End','bakery',7.949,48,'',0],
    ['n54','Ziel','village',7.949,48,'Ziel',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const plan={coordinates:[[7.8,48],[7.95,48]],days:[]};
  for(const [kind,start,end] of [['supermarket','start','end'],['Supermarkt','Anfang','Ende'],
    ['supermarché','début','fin'],['supermercato','inizio','fine'],
    ['supermercato','l’inizio',"l'arrivo"]]) {
    for(const word of [start,end]) {
      const q=kind+' '+word;
      const answer=await answerQuery(db,{...input,q,plan},never,hours);
      assert.deepEqual(answer.request.where,word===start?{scope:'route',part:'start',section:true}:{scope:'route',part:'end'},q);
      assert.equal(answer.results[0].source,word===start?'n51':'n52',q);
      const missing=await answerQuery(db,{...input,q},never,hours);
      assert.deepEqual(missing.request,answer.request,q);
      assert.equal(missing.note,'Add a route first.',q);
      assert.deepEqual(missing.results,[]);
    }
  }
  assert.equal(interpret('Supermarket End',{routed:true,whole:true}).request.type,'place');
  assert.equal((await answerQuery(db,{...input,q:'Bakery End'},never,hours)).results[0].source,'n53');
  assert.deepEqual(localQuery(db,'Supermarkt Ziel').request.where,{near:[{name:'Ziel'}]});
  for(const q of ['supermarket West End','supermarket at the end','supermarket end open today'])
    assert.equal(interpret(q,{routed:true}).request.type,'place',q);
});

test('next is ahead on a route and nearby off it, even when the closest shop is behind',async t=>{
  const {db,conn}=database([
    ['n50','Behind','supermarket',7.849,48,'',0],
    ['n51','Ahead','supermarket',7.866,48,'',0],
    ['n52','Further','supermarket',7.93,48,'',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const runtime=searchRuntime({db,parser:never,hours});
  const plan={coordinates:[[7.8,48],[7.95,48]],days:[]};
  const query=(q,route,here=[7.85,48])=>runtime.query({...input,q,here,plan:route,limit:1});
  for(const q of ['the next supermarket','nächster Supermarkt','prochain supermarché','prossimo supermercato']) {
    const ahead=await query(q,plan);
    assert.equal(ahead.request.where.along.ref,'here');
    assert.equal(ahead.results[0].source,'n51');
    assert.equal((await query(q)).results[0].source,'n50');
    assert.deepEqual((await query(q,plan,[7.94,48])).results,[]);
    assert.deepEqual((await query(q,plan,[7.95,48])).results,[]);
  }
  for(const q of ['supermarket near me','Supermarkt in der Nähe','supermarché près de moi','supermercato vicino a me']) {
    const nearby=await query(q,plan);
    assert.deepEqual(nearby.request.where,{scope:'here'});
    assert.equal(nearby.results[0].source,'n50');
  }
});
