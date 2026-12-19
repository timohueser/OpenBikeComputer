import {readFileSync} from 'node:fs';
import {around, DEFAULT_VIEW, distance, routePositions} from '../web/engine.mjs';
import {lengths} from '../web/geography.mjs';
import {fixture, regional, snapshot} from './relevance-cases.mjs';
import {measure, now} from './relevance.mjs';
import kinds from '../place-kinds.json' with {type:'json'};
import contract from '../query/contract.json' with {type:'json'};

const swiss = process.argv.includes('--swiss');
const {db, cases} = swiss ? await regional() : fixture([
  ['n108','Val di Nèspola','village',7.95,48.04,'Val di Nèspola',.5],
  ['n109','Forno Viola','bakery',7.95,48.04,'Val di Nèspola',.1],
]);
const places = (kind,...sources) => sources.map(source => ({source,kind,precision:'place'}));
const targets = {
  ...Object.fromEntries(cases.map(c => [c.id,c.allow])),
  valley: places('bakery','n109'),
  nearby: places('bakery','n1'),
  bakeries: places('bakery','n1','n2'),
  start: places('restaurant','n16','n105'),
  end: places('restaurant','n21'),
};
const coordinates = [[7.85,47.99],[11.576,48.14]];
const total = lengths(coordinates).at(-1);
const plan = {coordinates, days:[{number:1,from:0,to:total/2},{number:2,from:total/2,to:total}]};
const context = {view:DEFAULT_VIEW, here:coordinates[0], plan, now};

// A fixed northbound line places a mapped destination inside the requested interval.
// Enumerate all acceptable sources independently of the parser and ranked results.
const records = new Map();
const widths = new Map(Object.values(kinds.categories).flatMap(c => Object.keys(c.kinds).map(k => [k,c.routeM/1000])));
function scenario({point,request:{type,where={},what,name,radius,point:target}}) {
  const [lon,lat] = point ?? [8.2,46.85];
  const offset = where.day ? 10*where.day-5 : where.along?.ref === 'end' ? 29 :
    where.along ? 6 : where.part === 'end' ? 29.8 : .2;
  const at = km => [lon,lat+(km-offset)*180/(Math.PI*6371)];
  const plan = {coordinates:[at(0),at(30)],km:[0,30],
    days:[1,2,3].map(number => ({number,from:10*(number-1),to:10*number}))};
  const here = at(where.along ? 5 : 0);
  const input = {plan,here,view:around([lon,lat],3),now};
  const stop = type === 'add_point' && target.kind;
  if (!stop && !['place','places'].includes(type)) return {input,allow:[]};
  const kind = stop || what?.[0];
  const key = name ?? kind;
  if (!records.has(key)) {
    const sql = 'SELECT source,kind,lon,lat FROM {c}.place_records WHERE '+
      (kind ? 'kind IN (SELECT value FROM json_each(?))' : 'name=?');
    const params = [kind ? JSON.stringify(contract.kinds[kind].data) : name];
    records.set(key,db.rows({sql,params,order:['source']}));
  }
  const end = where.part === 'end';
  const range = where.day ? [10*(where.day-1),10*where.day] :
    where.section ? end ? [24,30] : [0,6] :
    where.along ? where.along.ref === 'end' ? [30-where.along.to.value,30] : [5,5+where.along.to.value] : null;
  const project = routePositions(plan.coordinates,plan.km,range);
  const allow = records.get(key).filter(p => {
    const xy = [p.lon,p.lat];
    if (name) return distance(xy,point) < .001;
    if (range) return project(xy,widths.get(p.kind) ?? 1).some(pos =>
      !(where.day > 1 || where.along?.ref === 'here') || pos.along > range[0]);
    return distance(xy,end ? at(30) : here) <= (radius?.value ?? (where.part ? 1 : 5));
  }).map(({source,kind}) => ({source,kind,precision:'place'}));
  if (!allow.length) throw new Error('Empty reference set for '+(name || kind));
  return {input,allow};
}

try {
  console.log(JSON.stringify(swiss ? {snapshot,now} : {context, fixture:'relevance-cases + Val di Nèspola'}));
  for (const row of JSON.parse(readFileSync(0,'utf8'))) {
    const {id,family,text,request:meaning,target} = row;
    const regionalCase = swiss && scenario(row);
    const allow = swiss ? regionalCase.allow : target ? targets[target] : [];
    if (!allow) throw new Error('Unknown destination: '+target);
    const view = swiss ? regionalCase.input.view : cases.find(c => c.id === target)?.input.view ?? context.view;
    const input = {...(swiss ? regionalCase.input : context), view, q:text};
    // Replay the standalone result only if the submitted path actually asks for it.
    const parser = {parse(q) {
      if (q !== text || !row.parsed) throw new Error(row.parserError || 'No prediction for '+q);
      return {request:row.parsed,overflow:row.overflow,elapsed:0};
    }};
    try {
      const {metrics,invoked,request,submitted,resolved,literal} =
        await measure(db,parser,{id,family,input,meaning,allow});
      const top1 = meaning.type === 'add_point' ? null : metrics.top1;
      console.log(JSON.stringify({id,view,allow,...(swiss && {input}),invoked,request,submitted,resolved,literal,top1}));
    } catch (error) {
      console.log(JSON.stringify({id,crash:String(error)}));
    }
  }
} finally {
  db.close();
}
