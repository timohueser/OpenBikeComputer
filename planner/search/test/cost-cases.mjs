import places from '../place-kinds.json' with {type:'json'};
import {around, distance, norm} from '../web/engine.mjs';
import {lengths} from '../web/geography.mjs';
import {swissCases} from './relevance-cases.mjs';
import {now, score} from './relevance.mjs';

export const explicit = q => ({q,limit:6,request:{type:'place',name:q}});
const restaurant = {type:'places',what:['restaurant']};
const route = {scope:'route'};
const open = {now:true};

// An already simplified serpentine line ending downtown. Move one shaping point on edit.
function trip([x,y],edit) {
  const coordinates = Array.from({length:701},(_,i) => {
    const t = (700-i)/50;
    return [+(x-.48*(1-Math.abs(t%2-1))).toFixed(5),
      +(y-.032*t+.002*Math.sin(i)+(edit && i===351 ? .01 : 0)).toFixed(5)];
  });
  const km = lengths(coordinates).map(v => +v.toFixed(3)), day = km.at(-1)/14;
  const days = Array.from({length:14},(_,i) => ({number:i+1,from:i*day,to:(i+1)*day}));
  const points = [0,351,700].map(i => ({id:String(i),label:'',coordinate:coordinates[i],kind:'via'}));
  return {coordinates,km,days,points};
}

export function workload(db,germany) {
  const city = germany ? [8.68,49.41] : [8.305812,47.052144];
  const dense = around(city,3);
  const plan = trip(city,false);
  const view = around(germany ? [7.85,48] : [8.187093,46.728552],3);
  const cases = [];
  function add(id,input,check,family='ordinary') {
    cases.push({id,input:{now,view,limit:6,...input},check,family});
  }
  if (germany) for (const [id,q,match] of [
    ['rare','Deutsches Museum München',p=>p?.name==='Deutsches Museum' && p.kind==='museum'],
    ['typo','Freibug',p=>p?.name==='Freiburg im Breisgau'],
    ['address','Habsburgerstr. 10, 79104 Freiburg',p=>p?.precision==='house' &&
      p.city==='Freiburg im Breisgau' && distance([p.lon,p.lat],[7.85434,48.01003])<.02 && / 10$/.test(p.name)],
    ['ambiguous','Kandel',p=>p?.kind==='summit'],
  ]) {
    for (const mode of ['explicit','free']) add(id+'-'+mode,mode==='explicit'?explicit(q):{q},r=>match(r[0]));
  }
  if (!germany) {
    add('rare',explicit('Fürenalp'),r=>r[0]?.source==='n3761623791');
    for (const c of swissCases(db)) {
      if (!['engelberg-far','alpnach','engleberg','house-postcode','lucerne-canton','return-water','en-end'].includes(c.id)) continue;
      const check = (_,answer) => {
        const {interpretation,rank} = score(c,answer,new Set());
        return {interpretation,rank};
      };
      add(c.id,c.input,check,c.id==='en-end'?'smart':'ordinary');
      if (c.meaning.type==='place') add(c.id+'-explicit',{...c.input,...explicit(c.input.q)},check);
    }
  }
  for (const q of ['St','Eng','Frei'])
    add(q,explicit(q),r=>r.some(p=>norm(p.name).startsWith(norm(q))));
  add('Dorfstrasse',explicit('Dorfstrasse'),r=>r.some(p=>norm(p.name)==='dorfstrasse' && p.kind==='street'));
  add('Frei-free',{q:'Frei'},r=>r.some(p=>norm(p.name).startsWith('frei')));
  add('empty-free',{q:'xqzvw'},r=>!r.length);
  const miss = germany ? 'Steinbergmattenhof' : 'Steinbergmatte';
  add('miss',explicit(miss),r=>!r.length);
  add('miss-free',{q:miss},r=>!r.length);
  const restaurants = r => r.length>0 && r.every(p=>p.kind==='restaurant');
  add('dense',{q:'restaurant',view:dense,limit:20},restaurants);
  add('open',{q:'restaurant',view:dense,limit:20,request:{...restaurant,open}},
    r=>restaurants(r) && r.every(p=>p.opening==='open'));
  const corridor = ({from,to}) => r=>restaurants(r) && r.every(({position:p})=>
    p?.distance<=places.categories.food.routeM/1000 && p.along>=from && p.along<=to);
  add('section',{q:'restaurant',plan,request:{...restaurant,where:{day:7}}},corridor(plan.days[6]));
  add('long',{q:'restaurant',plan,request:{...restaurant,where:route}},corridor({from:0,to:plan.km.at(-1)}));
  add('sentence',{q:'restaurants at the end',plan},(r,a)=>restaurants(r) && a.request.where?.part==='end' &&
    r.every(p=>distance([p.lon,p.lat],city)<=3),'smart');

  const context = {view,plan,q:'restaurant',limit:20,now};
  const typing = ['St',miss.slice(0,-2),miss].map(q => ({q,view,limit:6,plan:{coordinates:[],km:[],days:[],points:[]},now}));
  const enter = [context,{...context,request:{...restaurant,where:route}},
    {...context,request:{...restaurant,where:route,open}}];
  function nights(plan) {
    const km = v => ({value:Math.round(v*10)/10,unit:'km'});
    return plan.days.slice(0,-1).map(({from,to}) => {
      const along = {ref:'start',from:km(to-(to-from)/2),to:km(to+(to-from)/2)};
      return {q:'',now,view,plan,limit:80,request:{type:'places',what:['sleep'],where:{...route,along}}};
    });
  }
  return {cases, sessions:{typing,enter,nights:nights(plan),edited:nights(trip(city,true))}};
}

// Use a ground truth independent of text retrieval. Namesakes remain eligible.
export function villages(db) {
  return db.rows({sql:`SELECT name,source,lon,lat FROM {c}.place_records WHERE kind='village'`,
    order:['lon','lat','source'],limit:200}).map(p=>({
    id:'village', family:'ordinary', input:{...explicit(p.name),now,view:around([p.lon,p.lat],3)},
    check:r=>r[0]?.source===p.source,
  }));
}
