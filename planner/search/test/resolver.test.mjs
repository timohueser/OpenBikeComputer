import {test} from 'node:test';
import assert from 'node:assert/strict';
import {database} from './database.mjs';
import {resolve,findPlaces,resolvePoint} from '../resolver.mjs';
import {lengths,at,alongRange,hoursAt} from '../web/geography.mjs';
import {openingHours} from '../hours.mjs';
import {validateInput} from '../validation.mjs';
const {db,conn}=database();
conn.exec("UPDATE place_records SET opening_hours='Mo-Sa 08:00-18:00; Su 08:00-12:00' WHERE source='n1'");
const line=[[7.82,47.99],[7.85,47.99],[7.87,47.99],[7.9,47.99]],ds=lengths(line),total=ds.at(-1);
const context={q:'bakery',view:[7.8,47.9,7.95,48.05],plan:{coordinates:line,days:[{number:1,from:0,to:total/2},{number:2,from:total/2,to:total}],points:[]},limit:20};

test('explicit words win over pointing; day ends and middle use actual line distance',()=>{
  const out=findPlaces(db,{type:'places',what:['bakery'],where:{day:1,part:'end'},radius:{value:1,unit:'km'}},{...context,pointing:{anchor:[11.576,48.14]}});
  assert.ok(out.results.length);assert.ok(out.results.every(p=>p.city==='Freiburg'));
  assert.match(out.area,/Day 1 end/);
  const middle=findPlaces(db,{type:'places',what:['bakery'],where:{day:2,part:'middle'}},context);
  assert.match(middle.area,/Day 2 middle/);
});
test('before, after and mixed route intervals constrain the complete route position',()=>{
  const out=findPlaces(db,{type:'places',what:['bakery'],where:{after:{along:{ref:'km',at:{value:ds[1],unit:'km'}}},before:{along:{ref:'km',at:{value:ds[2],unit:'km'}}}}},context);
  assert.deepEqual(new Set(out.results.map(p=>p.source)),new Set(['n1','n2']));
  assert.throws(()=>findPlaces(db,{type:'places',what:['bakery'],where:{day:8}},context),/no Day 8/);
  assert.throws(()=>findPlaces(db,{type:'places',what:['bakery'],where:{scope:'here'}},context),/location/);
});
test('an empty viewport widens visibly, a selected point does not',()=>{
  const out=findPlaces(db,{type:'places',what:['bakery']},{...context,view:[7.79,47.98,7.80,47.99]});
  assert.ok(out.results.length);assert.match(out.note,/widened/);
  const explicit=findPlaces(db,{type:'places',what:['bakery'],where:{anchor:[0,0]}},context);
  assert.equal(explicit.results.length,0);assert.doesNotMatch(explicit.note,/widened/);
});
test('a route area with no match widens along the route to the nearest matches before and after it',()=>{
  const where={along:{ref:'km',from:{value:2.5,unit:'km'},to:{value:2.8,unit:'km'}}};
  const strict=findPlaces(db,{type:'places',what:['bakery'],where},context);
  assert.deepEqual(strict.results,[]);assert.doesNotMatch(strict.note,/widened/);
  const section=findPlaces(db,{type:'places',what:['bakery']},{...context,pointing:where});
  assert.deepEqual(section.results.map(p=>p.source),['n1','n2']);assert.match(section.note,/widened to km 0\.0–6\.0/);
  const end=findPlaces(db,{type:'places',what:['bakery'],radius:{value:1,unit:'km'}},{...context,pointing:{scope:'route',part:'end'}});
  assert.deepEqual(end.results.map(p=>p.source),['n2','n1']);assert.match(end.area,/^Route km 1\.0–6\.0$/);

  const after=findPlaces(db,{type:'places',what:['bakery'],where:{after:{along:{ref:'km',at:{value:4.5,unit:'km'}}}}},context);
  assert.equal(after.results.length,0);assert.doesNotMatch(after.note,/widened/);
});
test('opening filters exclude unknown tags and require a dated trip for day filters',()=>{
  const {openingState}=openingHours('Europe/Berlin'), opening={...context,openingState};
  const out=findPlaces(db,{type:'places',what:['bakery'],open:{weekday:'sun'}},opening);
  assert.deepEqual(out.results.map(p=>p.source),['n1']);assert.match(out.note,/unknown opening/);
  assert.throws(()=>findPlaces(db,{type:'places',what:['bakery'],open:{day:1}},opening),/start date/);
  assert.equal(openingState({opening_hours:'Mo-Su 08:00-18:00; PH off',lat:48,lon:8,region:'Baden-Württemberg',country:'de'},{weekday:'sun'},{}),'unknown');
  assert.equal(openingState({opening_hours:'24/7',lat:48,lon:8,country:'de'},{now:true},{now:'2026-09-28T06:00:00Z'}),'open');
});
test('route and plan mutations return reviewable commands without changing context',()=>{
  const before=JSON.stringify(context);
  const r=resolve(db,{type:'route',from:{plan:'start'},to:{name:'Kandel'}},context);
  assert.equal(r.type,'change');assert.equal(r.changes[0].points.length,2);
  assert.equal(resolve(db,{type:'reverse'},context).changes[0].op,'reverse');
  assert.equal(resolve(db,{type:'join',day:1},context).changes[0].day,1);
  assert.equal(JSON.stringify(context),before);
});
test('a simplified line keeps the kilometres of its full line',()=>{
  // Doubled kilometres stand in for a full line that is longer than its simplification.
  const plan={coordinates:[line[0],line.at(-1)],km:[0,2*total],days:[{number:1,from:0,to:2*total}],points:[]};
  const out=findPlaces(db,{type:'places',what:['bakery'],where:{scope:'route'}},{...context,plan});
  assert.ok(Math.abs(out.results.find(p=>p.source==='n1').position.along-2*ds[1])<1e-9);
  const middle=resolvePoint(db,{day:1,part:'middle'},{...context,plan});
  assert.equal(middle.along,total);assert.deepEqual(middle.coordinate,[(line[0][0]+line.at(-1)[0])/2,47.99]);
});
test('route gaps are computed from mapped positions and missing attribute data stays unknown',()=>{
  const out=resolve(db,{type:'stretches',what:'gap:bakery'},context);
  assert.ok(out.stretches.length>0);assert.match(out.note,/Missing map data/);
  assert.throws(()=>resolve(db,{type:'stretches',what:'unpaved'},context),/no verified/);
});
test('stretch questions read the route segments of the request, longest first',()=>{
  const unpaved=Array.from({length:25},(_,i)=>({kind:'unpaved',from:i*.2,to:i*.2+i/200}));
  const segments=[{kind:'climb',from:.5,to:1.5,ascent:80,gradient:8},{kind:'climb',from:2,to:2.2,ascent:10,gradient:5},...unpaved];
  const ctx={...context,plan:{...context.plan,segments}};
  validateInput(ctx);
  const out=resolve(db,{type:'stretches',what:'climb',min:{value:50,unit:'m'}},ctx);
  assert.deepEqual(out.stretches.map(s=>[s.from,s.to,s.label]),[[.5,1.5,'climb']]);
  assert.ok(out.stretches[0].coordinates.length>=2);
  const longest=resolve(db,{type:'stretches',what:'unpaved'},ctx).stretches;
  assert.equal(longest.length,20);assert.equal(longest[0].from,24*.2);
});
test('kinds expand through the query contract, and a cuisine kind keeps its filter',()=>{
  const {db}=database([['n31','Motel Rhein','motel',7.86,47.99,'Freiburg',.1]]);
  assert.ok(findPlaces(db,{type:'places',what:['sleep']},context).results.some(p=>p.source==='n31'));
  const pizza=resolve(db,{type:'add_point',point:{kind:'pizza'},where:{anchor:[7.855,47.99]}},context).changes[0].point;
  assert.equal(pizza.source,'n16');
});
test('time positions require a monotone time profile, and end offsets run backwards',()=>{
  assert.throws(()=>alongRange({ref:'start',at:{value:1,unit:'h'}},[0,total],context),/Riding-time/);
  const range=alongRange({ref:'end',to:{value:1,unit:'km'}},[0,total],context);
  assert.deepEqual(range,[total-1,total]);assert.deepEqual(at(line,0),line[0]);assert.deepEqual(at(line,total),line.at(-1));
});
test('malformed or unbounded API data is rejected before retrieval',()=>{
  validateInput(context);
  for(const extra of [{view:[0,0,1,Infinity]},{request:{type:'places',what:[]}},{plan:{...context.plan,coordinates:[[NaN,0]]}},{plan:{...context.plan,km:[0]}},{request:{type:'route',to:{kind:'unknown-kind'}}}])assert.throws(()=>validateInput({...context,...extra}));
});

test('every day ends resolve separately and riding-time splits use the supplied profile',()=>{
  const every=findPlaces(db,{type:'places',what:['bakery'],where:{day:'every',part:'end'}},context);
  assert.ok(every.results.length);assert.match(every.area,/every day end/);
  const timed={...context,plan:{...context.plan,hours:[0,1,3,4]}};
  const split=resolve(db,{type:'split',per_day:{value:2,unit:'h'}},timed).changes[0];
  assert.equal(split.count,2);assert.equal(split.boundaries.length,1);
  assert.ok(Math.abs(split.boundaries[0]-(ds[1]+ds[2])/2)<1e-9);
  assert.throws(()=>alongRange({ref:'end',at:{value:10,unit:'h'}},[0,total],timed),/beyond/);
});

test('a category point is the nearest mapped place within 25 km', () => {
  const add = where => resolve(db, {type:'add_point', point:{kind:'bakery'}, where}, context).changes[0].point;
  assert.equal(add({anchor:[7.858,47.99]}).source, 'n2');
  assert.equal(add({anchor:[7.852,47.99]}).source, 'n1');
  assert.throws(() => add({anchor:[9.5,47.99]}), /No mapped bakery within 25 km/);
});

test('a category stop stays inside the same route interval as a lookup', () => {
  const stop = where => resolve(db, {type:'add_point',kind:'stop',point:{kind:'bakery'},where},context);
  assert.throws(() => stop({along:{ref:'km',from:{value:2.5,unit:'km'},to:{value:2.8,unit:'km'}}}),
    /No mapped bakery in this part/);
  assert.equal(stop({day:1}).changes[0].point.source, 'n1');
  assert.throws(() => stop({day:2}), /No mapped bakery in this part/);
  assert.throws(() => stop({day:2,part:'end'}), /No mapped bakery in this part/);
  assert.throws(() => stop({near:[{plan:'end'}]}), /No mapped bakery in this part/);
});

test('repeated stops bound work before resolving duplicate destinations', () => {
  assert.throws(() => resolve(db, {type:'add_point', point:{name:'Kandel'}, every:{value:0.001,unit:'km'}}, context), /50 stop intervals/);
});

test('route pages cover the route while an endpoint request stays near its endpoint', () => {
  const records = Array.from({length:60}, (_,i) => [`poi-${i}`,`Restaurant ${i}`,'restaurant',7.8+(i<30?i/10000:(i-29)/30),48,'',0]);
  const {db} = database(records);
  const coordinates = [[7.8,48],[8.8,48]];
  const total = lengths(coordinates).at(-1);
  const ctx = {...context,plan:{coordinates,days:[],points:[]}};
  const route = findPlaces(db,{type:'places',what:['restaurant'],where:{scope:'route'}},ctx);
  assert.ok(route.results[0].position.along < total*.1);
  assert.ok(route.results.at(-1).position.along > total*.9);
  const end = findPlaces(db,{type:'places',what:['restaurant'],where:{scope:'route',part:'end'}},ctx);
  assert.ok(end.results.length);
  assert.ok(end.results.every(p=>p.distance <= 1 && p.position.along > total*.9));
});

test('an endpoint circle and a section measure different distances on the same day',t=>{
  const {db,conn}=database([
    ['n40','At the hotel','restaurant',.8,.007,'',0],
    ['n41','On the way','restaurant',.77,.001,'',0],
    ['n42','Earlier','restaurant',.72,0,'',0],
    ['n43','Too far','restaurant',.67,0,'',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const plan={coordinates:[[0,0],[.8,0]],km:[0,80],hours:[0,8],
    days:[{number:1,from:0,to:60},{number:2,from:60,to:80}]};
  const ctx={...context,plan,startDate:'2026-01-01',now:'2026-01-01T10:00:00Z',timeZone:'UTC'};
  const find=(where,radius)=>findPlaces(db,{type:'places',what:['restaurant'],where,radius},ctx);
  const sources=answer=>answer.results.map(p=>p.source);
  for(const where of [{scope:'route',part:'end'},{day:2,part:'end'},{near:[{plan:'end'}]},{near:[{day:2}]}]){
    const circle=find(where);
    assert.deepEqual(circle.endpoint,{coordinate:[.8,0],radius:1});
    assert.deepEqual(sources(circle),['n40']);
    assert.ok(Math.abs(circle.results[0].distance-.78)<.01);
    assert.deepEqual(sources(find(where,{value:.5,unit:'km'})),[]);
  }
  const end={part:'end',section:true};
  const day=find({...end,day:'tomorrow'});
  assert.deepEqual(day.range,[76,80]);
  assert.deepEqual(day.widths,[.5]);
  assert.deepEqual(sources(day),['n41']);
  const route=find({...end,scope:'route'});
  assert.deepEqual(route.range,[68,80]);
  assert.deepEqual(sources(route),['n42','n41']);
  assert.deepEqual(sources(find({...end,day:'every'})),['n41']);
  assert.deepEqual(find({day:2,part:'middle'}).range,[66,74]);
  assert.deepEqual(find({day:2,part:'start',section:true}).range,[60,64]);
  assert.deepEqual(find({...end,along:{ref:'start',to:{value:5,unit:'h'}}}).range,[40,50]);
  assert.deepEqual(find({...end,after:{day:1},before:{plan:'end'}}).range,[76,80]);
  const split=resolve(db,{type:'split',days:2,where:{day:2,part:'end'}},ctx);
  assert.deepEqual(split.changes[0].range,[76,80]);
  const stop=resolve(db,{type:'add_point',point:{kind:'restaurant'},where:{day:2,part:'middle'}},ctx);
  assert.equal(stop.changes[0].point.source,'n42');
  assert.throws(()=>validateInput({...ctx,pointing:{scope:'route',section:true}}));
  assert.throws(()=>validateInput({...ctx,pointing:{...end,scope:'route',section:'true'}}));
  assert.throws(()=>validateInput({...ctx,plan:{...plan,hiking:'false'}}));
});

test('route facts and gaps are clipped to the selected section of a day',()=>{
  const plan={coordinates:[[0,0],[.8,0]],km:[0,80],days:[{number:2,from:60,to:80}],
    segments:[{kind:'unpaved',from:58,to:80}]};
  for(const what of ['unpaved','gap:water']){
    const result=resolve(db,{type:'stretches',what,where:{day:2,part:'start'}},{...context,plan});
    assert.deepEqual(result.stretches.map(s=>[s.from,s.to]),[[60,64]]);
  }
});

test('an unresolved name does not imply the package lacks that place',()=>{
  assert.throws(()=>resolvePoint(db,{name:'Atlantis'},context),/Could not locate “Atlantis”/);
});

test('each riding day, night window and anchor uses its own pass on a simplified out-and-back',t=>{
  const {db,conn}=database([
    ['n70','Hotel View','hotel',.02,0,'Town',0],
    ['n71','Turn','hotel',.1,0,'Town',0],
    ['n72','Bridge','hotel',.08,0,'Town',0],
    ['n73','Camp','campsite',.02,0,'Town',0],
  ]);
  t.after(()=>{db.close();conn.close();});
  const plan={coordinates:[[0,0],[.1,0],[0,0]],km:[0,10,20],hours:[0,1,3],
    days:[{number:1,from:0,to:10},{number:2,from:10,to:20}]};
  const ctx={...context,plan,here:[.08,0]}, radius={value:.25,unit:'km'};
  const km=value=>({value,unit:'km'});
  const request={type:'places',what:['hotel'],radius};
  const stops=(where,limit=20)=>findPlaces(db,{...request,where},{...ctx,limit}).results
    .map(p=>[p.source,+p.position.along.toFixed(5),p.position.total]);
  const first=['n70',2,20], turn=['n71',10,20], last=['n70',18,20], bridge=['n72',12,20];
  assert.deepEqual(stops({day:1}),[first,['n72',8,20],turn]);
  assert.deepEqual(stops({day:2}),[bridge,last]);
  const stop=resolve(db,{type:'add_point',point:{kind:'hotel'},where:{day:2}},ctx).changes[0].point;
  assert.equal(stop.source,'n72');
  assert.equal(stop.along,12);
  for (const where of [{scope:'route',part:'end'}, {near:[{plan:'end'}]}]) {
    const circle = findPlaces(db,{...request,where,radius:km(3)},ctx);
    assert.equal(circle.results[0].position.along,18);
  }
  assert.deepEqual(stops({day:2},1),[bridge]);
  assert.deepEqual(stops({day:2,before:{name:'Bridge'}}),[bridge]);
  assert.deepEqual(stops({after:{along:{ref:'km',at:km(15)}}}),[last]);
  assert.deepEqual(stops({day:2,near:[{name:'Bridge'},{name:'Hotel View'}]}),[bridge,last]);
  assert.deepEqual(stops({day:2,along:{ref:'here',from:km(1)}}),[last]);
  assert.deepEqual(stops({day:2,along:{ref:'start',from:{value:1,unit:'h'}}}),[last]);
  assert.deepEqual(stops({along:{ref:'km',from:km(17),to:km(19)}}),[last]);
  assert.deepEqual(stops({along:{ref:'km',from:km(13),to:km(14)}}),[]);
  assert.equal(stops({scope:'route'}).length,3);
  const gap=resolve(db,{type:'stretches',what:'gap:campsite',radius},ctx);
  assert.deepEqual(gap.stretches.map(s=>[+s.from.toFixed(5),+s.to.toFixed(5)]).sort((a,b)=>a[0]-b[0]),[[0,2],[2,18],[18,20]]);
  assert.deepEqual([hoursAt(first[1],ctx),hoursAt(last[1],ctx)],[.2,2.6]);
});

test('an interval finds the same places on the part of the line around it as on the full line',t=>{
  const {db,conn}=database([.01,.03,.05,.07,.09].map((lon,i)=>['n9'+i,'Inn '+i,'hotel',lon,0,'Town',0]));
  t.after(()=>{db.close();conn.close();});
  // Out and back over one road: the part holds the way back, and the full line passes each inn twice.
  const coordinates=[[0,0],[.05,0],[.1,0],[.07,0],[.03,0],[0,0]], km=[0,5,10,13,17,20];
  const stops=(first,last,from,to)=>findPlaces(db,{type:'places',what:['hotel'],radius:{value:.25,unit:'km'},
    where:{scope:'route',along:{ref:'start',from:{value:from,unit:'km'},to:{value:to,unit:'km'}}}},
    {...context,plan:{coordinates:coordinates.slice(first,last),km:km.slice(first,last),days:[],points:[]}})
    .results.map(p=>[p.source,+p.position.along.toFixed(5)]);
  const back=stops(2,6,12,18);
  assert.deepEqual(back,[['n93',13],['n92',15],['n91',17]]);
  assert.deepEqual(back,stops(0,6,12,18));
  // The interval ends on points of the line, and the part has a point beyond each.
  assert.deepEqual(stops(2,6,13,17),stops(0,6,13,17));
});

test('a later, farther pass survives a partial overlap and a strict empty day stays empty',t=>{
  const {db,conn}=database([['n80','Spring','drinking_water',.05,0,'',0]]);
  t.after(()=>{db.close();conn.close();});
  const plan={coordinates:[[0,0],[.1,0],[.1,.001],[.02,.001],[.02,.1]],km:[0,10,11,19,30],
    days:[{number:1,from:0,to:11},{number:2,from:11,to:19},{number:3,from:19,to:30}]};
  const request={type:'places',what:['water'],radius:{value:.25,unit:'km'}};
  const result=day=>findPlaces(db,{...request,where:{day}},{...context,plan});
  assert.equal(result(1).results[0].position.along,5);
  assert.equal(result(2).results[0].position.along,16);
  assert.ok(result(2).results[0].position.distance>.1);
  assert.deepEqual(result(3).results,[]);
  assert.doesNotMatch(result(3).note,/widened/);
});

test('route widths follow each mapped kind through groups, mixed requests and overrides',t=>{
  const cases=[
    ['drinking_water',250],['restaurant',500],['hotel',1500],
    ['campsite',1500],['atm',1000],['pub',500],['bar',1000],
  ];
  const rows=cases.flatMap(([kind,m],i)=>[-1,0,1].map((delta,j)=>{
    const lat=47.5+i*.01, degree=6371*Math.PI/180*Math.cos(lat*Math.PI/180);
    return ['n'+(100+3*i+j),kind+j,kind,7+(m+delta)/1000/degree,lat,'',0];
  }));
  const {db,conn}=database(rows);
  t.after(()=>{db.close();conn.close();});
  const ctx={...context,view:[6.9,47.4,7.1,47.6],here:[7,47.5],plan:{
    coordinates:[[7,47],[7,48]],km:[0,100],days:[{number:1,from:0,to:50},{number:2,from:50,to:100}]}};
  const km=value=>({value,unit:'km'});
  const matches=(what,where={scope:'route'},radius)=>findPlaces(db,{type:'places',what,where,radius},ctx)
    .results.map(p=>p.source).sort();
  assert.deepEqual(matches(['water']),['n100','n101']);
  assert.deepEqual(matches(['food']),['n103','n104','n115','n116']);
  assert.deepEqual(matches(['sleep']),['n106','n107','n109','n110']);
  assert.deepEqual(matches(['campsite']),['n109','n110']);
  assert.deepEqual(matches(['atm']),['n112','n113']);
  assert.deepEqual(matches(['bar']),['n115','n116','n118','n119']);
  assert.deepEqual(matches(['water','hotel']),['n100','n101','n106','n107']);
  assert.deepEqual(matches(['drinking_water'],{day:1}),['n100','n101']);
  assert.deepEqual(matches(['water'],{day:2}),[]);
  assert.deepEqual(matches(['water'],{near:[{along:{ref:'km',at:km(47)}},{along:{ref:'km',at:km(52)}}]}),['n100','n101']);
  assert.deepEqual(matches(['water'],undefined,km(.249)),['n100']);
  assert.deepEqual(matches(['water'],undefined,km(0)),[]);
  assert.deepEqual(matches(['water'],undefined,km(.4)),['n100','n101','n102']);
  const hike={...ctx,plan:{...ctx.plan,hiking:true}};
  const hiking=(what,radius)=>findPlaces(db,{type:'places',what,where:{scope:'route'},radius},hike);
  const mapped=hiking(['water','restaurant','hotel']);
  assert.deepEqual(mapped.widths,[.1,.25,.75]);
  assert.deepEqual(mapped.results,[]);
  assert.deepEqual(hiking(['atm']).widths,[1]);
  assert.equal(hiking(['water'],km(.4)).results.length,3);
  assert.match(resolve(db,{type:'stretches',what:'gap:water'},hike).note,/100 m/);
  for(const where of [{scope:'view'},{scope:'here'},{day:1,part:'end'},{anchor:ctx.here}])
    assert.deepEqual(matches(['water'],where),['n100','n101','n102']);
  const gap=radius=>resolve(db,{type:'stretches',what:'gap:water',radius},ctx);
  assert.match(gap().note,/250 m.*Missing map data/);
  assert.deepEqual(gap(km(.2)).stretches.map(s=>[s.from,s.to]),[[0,100]]);
  assert.match(gap(km(.4)).note,/400 m/);
  assert.equal(gap(km(.4)).stretches.length,2);
  assert.match(resolve(db,{type:'stretches',what:'gap:bar'},ctx).note,/500 m or 1 km/);
  assert.throws(()=>resolve(db,{type:'stretches',what:'gap:water',where:{scope:'view'}},ctx),/Choose a route/);
});

test('a dense food corridor needs complete windows before a repeated gap can be measured',t=>{
  // One simplified 50 km segment each way. Two strips of 1,050 restaurants, 20 km apart.
  const rows=Array.from({length:2100},(_,i)=>['n'+(1000+i),'Dining '+i,'restaurant',
    (i<1050 ? .05 : .35)+(i%1050)/10490,.004,'',0]);
  const {db,conn}=database(rows);
  t.after(()=>{db.close();conn.close();});
  const ctx={...context,plan:{coordinates:[[0,0],[.5,0],[0,0]],km:[0,50,100],days:[]}};
  const request={type:'places',what:['food'],where:{scope:'route'}};
  assert.ok(findPlaces(db,request,ctx).truncated);
  const gap={type:'stretches',what:'gap:food'};
  assert.throws(()=>resolve(db,gap,ctx),/Narrow this section/);
  const km=value=>({value,unit:'km'});
  const visits=new Set();
  for(const [a,b,expected] of [[0,27,12],[14,36,20],[23,77,12],[64,86,20],[73,100,12]]) {
    const where={along:{ref:'km',from:km(a),to:km(b)}};
    const part=findPlaces(db,{...request,where},ctx,{all:true});
    assert.ok(!part.truncated);
    for(const p of part.all) for(const pass of p.visits) visits.add(pass.along);
    const longest=resolve(db,{...gap,where},ctx).stretches[0];
    assert.ok(Math.abs(longest.to-longest.from-expected)<1e-8);
  }
  assert.equal(visits.size,4200);
  const points=[0,...[...visits].sort((a,b)=>a-b),100];
  const gaps=points.slice(1).map((end,i)=>end-points[i]).filter(g=>g>1);
  assert.deepEqual(gaps.map(Math.round),[5,20,10,20,5]);
});
