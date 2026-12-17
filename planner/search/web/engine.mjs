import {norm,compact,spelling,hasSpelling,searchNames,streetNorm} from './text.mjs';
import {retrieval,corrections} from './retrieval.mjs';
import vocabulary from '../query/lexicon/kinds.json' with {type:'json'};
export {norm} from './text.mjs';

export const DEFAULT_VIEW = [7.77, 47.965, 7.96, 48.06];
const CUISINES = {
  pizza: ['pizza', 'pizzas', 'pizzen', 'pizzeria', 'pizzerias', 'pizzerien'],
  kebab: ['kebab', 'kebap', 'doner', 'doner kebab', 'doner kebap', 'doener'],
};
const STATION_PARTS = ['stop','stop_position','platform'];

// Owner policy: geographic prominence may break close matches; business prominence is zero.
const PROMINENT = ['country','state','city','town','village','hamlet','summit','pass','volcano',
  'island','lake','waterfall','castle','ruins','monument','museum','attraction'];
const prominenceSQL = `CASE WHEN p.kind IN (${PROMINENT.map(k=>"'"+k+"'").join(',')})
  THEN MIN(1,MAX(0,COALESCE(p.importance,0)))*8 ELSE 0 END`;
// The view centre comes in five parameters, so one prepared statement serves every view.
const candidateScore = `${prominenceSQL}+12/(1+(sqrt((p.lon-?)*(p.lon-?)*?+(p.lat-?)*(p.lat-?))*111.2)/20)`;
const categoryTerms=new Map();
for(const per of Object.values(vocabulary.terms)) for(const [kind,terms] of Object.entries(per))
  for(const term of terms) if(!categoryTerms.has(norm(term))) categoryTerms.set(norm(term),kind);

export function cuisineOf(text) {
  return Object.keys(CUISINES).find(k=>CUISINES[k].includes(norm(text)))||null;
}
export function kindOf(text) {
  return cuisineOf(text)||categoryTerms.get(norm(text))||null;
}

export function distance(a, b) {
  const rad = Math.PI / 180;
  const y = (a[1] - b[1]) * rad;
  const x = (a[0] - b[0]) * rad * Math.cos((a[1] + b[1]) / 2 * rad);
  return 6371 * Math.hypot(x, y);
}
export const centre = b => [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2];
export function around(point, km) {
  const dy = km / 111.2, dx = dy / Math.cos(point[1] * Math.PI / 180);
  return [point[0] - dx, point[1] - dy, point[0] + dx, point[1] + dy];
}

// `ds` holds the kilometre of each route point. A position equals a scan of every segment
// (the first nearest segment wins): a block is skipped only when its box is farther than the best.
export function routePositions(route, ds) {
  const size = Math.ceil(Math.sqrt(route.length)), starts = [], blocks = [];
  let along = 0, maxLat = 0;
  for (let i = 1; i < route.length; i++) { starts.push(along); along += ds[i]-ds[i-1]; }
  for (let first = 1; first < route.length; first += size) {
    const last = Math.min(route.length-1, first+size-1), box = [Infinity, Infinity, -Infinity, -Infinity];
    for (let i = first-1; i <= last; i++) {
      const [x, y] = route[i];
      box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y); box[2] = Math.max(box[2], x); box[3] = Math.max(box[3], y);
      maxLat = Math.max(maxLat, Math.abs(y));
    }
    // The margin covers rounding of projected points.
    blocks.push({first, last, box: [box[0]-1e-9, box[1]-1e-9, box[2]+1e-9, box[3]+1e-9]});
  }
  const total = along;
  return point => {
    const cos = Math.cos(point[1] * Math.PI / 180), least = Math.cos(Math.max(maxLat, Math.abs(point[1])) * Math.PI / 180);
    // A lower bound of `distance` from the point to any point in a box.
    const bounds = blocks.map(({box}) => 6371 * Math.PI / 180 * Math.hypot(
      Math.max(0, box[0]-point[0], point[0]-box[2]) * least, Math.max(0, box[1]-point[1], point[1]-box[3])));
    let best = {distance: Infinity, along: 0, index: Infinity};
    const scan = ({first, last}) => {
      for (let i = first; i <= last; i++) {
        const a = route[i-1], b = route[i];
        const vx = (b[0]-a[0])*cos, vy = b[1]-a[1];
        const wx = (point[0]-a[0])*cos, wy = point[1]-a[1];
        const t = Math.max(0, Math.min(1, (vx*wx+vy*wy)/(vx*vx+vy*vy || 1)));
        const d = distance(point,[a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1])]);
        if (d < best.distance || (d === best.distance && i < best.index)) best = {distance:d, along:starts[i-1]+t*(ds[i]-ds[i-1]), index:i};
      }
    };
    // The nearest box first gives a tight bound for the others.
    const nearest = bounds.indexOf(Math.min(...bounds));
    if (nearest >= 0) scan(blocks[nearest]);
    blocks.forEach((block, k) => { if (k !== nearest && bounds[k] <= best.distance) scan(block); });
    return {distance: best.distance, along: best.along, total};
  };
}

function score(p,q,focus,fuzzy=false,preferred) {
  const normalize=p.kind==='street'?streetNorm:norm;
  const ns=searchNames(p).filter(Boolean).map(normalize);
  const text=normalize(q),tokens=text.split(' '), key=compact(text);
  let match=ns.includes(text)?100:ns.some(n=>n.startsWith(text))?88:
    ns.some(n=>tokens.every(t=>n.split(' ').some(x=>x.startsWith(t))))?74:58;
  if(ns.some(n=>compact(n)===key))match=Math.max(match,100);
  if(ns.some(n=>compact(n).startsWith(key)))match=Math.max(match,88);
  const context=norm(p.city+' '+p.postcode).split(' ');
  if(ns.some(n=>n&&(` ${text} `).includes(` ${n} `)&&norm(text.replace(n,'')).split(' ').filter(Boolean)
    .every(t=>context.some(c=>c.startsWith(t))))) match=Math.max(match,98);
  for(const n of ns) {
    const name=compact(n);
    const remainder=key.startsWith(name)?key.slice(name.length):key.endsWith(name)?key.slice(0,-name.length):null;
    if(remainder&&context.some(c=>compact(c).startsWith(remainder)))match=Math.max(match,98);
  }
  if(['city','town','village'].includes(p.kind)&&ns.some(n=>n.startsWith(text+' ')))match=Math.max(match,98);
  // A folded alternative counts as a word match when the typed spelling is itself mapped.
  if(match===100 && preferred && !hasSpelling(p,preferred))match=74;
  // A whole settlement name (including a translation) outweighs the full proximity
  // range. A nearby mountain or pass can still win an ambiguous destination.
  const destination=STATION_PARTS.includes(p.kind) || p.kind==='information' ? -12 :
    match===100 && ['city','town','village','hamlet'].includes(p.kind) ? 12 :
    match===100 && ['summit','pass'].includes(p.kind) ? 8 : 0;
  if (fuzzy) match-=8*fuzzy;
  const km=distance([p.lon,p.lat],focus);
  const proximity=12/(1+km/20), importance=PROMINENT.includes(p.kind)?Math.min(1,Math.max(0,p.importance))*8:0;
  return {...p, distance:km, score:match+proximity+importance+destination,
    why:{match,proximity,importance,destination,correction:fuzzy}, precision:p.kind==='street'?'street':'place'};
}

function named(db,q,view) {
  const candidates = retrieval(db,view);
  const [x,y]=centre(view), scale=Math.cos(y*Math.PI/180);
  let preferred;
  function lookup(text,correction) {
    const limit=correction?64:400;
    const groups=candidates(text,correction?.term,limit);
    const places=db.places(groups.map(ids=>({
      sql:`SELECT p.id,${candidateScore} AS _score,p.source FROM {c}.place_records p
        WHERE p.id IN (SELECT value FROM json_each(?))`,
      params:[x,x,scale*scale,y,y,JSON.stringify(ids)],order:['-_score','source'],limit,
    })));
    if(text===q && places.some(p=>hasSpelling(p,q)))preferred=q;
    return places.map(p=>score(p,text,[x,y],correction?.edits,preferred));
  }
  const results=lookup(q);
  if(/[aou]e/i.test(q)) {
    const alt=norm(q).replace(/ae/g,'a').replace(/oe/g,'o').replace(/ue/g,'u');
    if(alt!==norm(q)) results.push(...lookup(alt));
  }
  if(!results.some(p=>p.why.match>=96))
    for(const c of corrections(db,q)) results.push(...lookup(c.text,c));
  return rank(results.filter(p=>p.why.match>=66));
}

function order(a,b) { return b.score-a.score || a.source.localeCompare(b.source); }

export function rank(results) { return [...results].sort(order); }

export function servesCuisine(p,cuisine) {
  if(String(p.cuisine||'').split(';').some(t=>cuisineOf(t)===cuisine))return true;
  // Business names recover useful matches where OSM has no cuisine tag.
  return (cuisine==='pizza'?/\bpizz(?:a|eri)/:/\b(?:doner|doener|kebab|kebap)/).test(norm(searchNames(p).join(' ')));
}

export function distinct(results) {
  const seen=new Set(), nearby=new Map(), landmarks=new Set();
  const stations=results.filter(p=>p.kind==='train_station' && p.city);
  const close=(a,b,km)=>distance([a.lon,a.lat],[b.lon,b.lat])<km;
  return results.filter(p=>{
    if(seen.has(p.source) || p.landmark_id && landmarks.has(p.landmark_id))return false;
    if(p.landmark_id)landmarks.add(p.landmark_id);
    seen.add(p.source);
    if(STATION_PARTS.includes(p.kind))
      return !stations.some(s=>s.city===p.city && s.region===p.region && s.country===p.country &&
        close(s,p,.25) && spelling(s.name,s.kind)===spelling(p.name,p.kind));
    if(p.kind!=='street' && p.kind!=='address')return true;
    // One street can have separate address groups across postcodes and municipal borders.
    const street=p.kind==='street';
    const key=street?spelling(p.name,p.kind):p.street_id+'|'+p.house, others=nearby.get(key)||[];
    if(others.some(o=>close(o,p,street?1:.02)))return false;
    others.push(p);nearby.set(key,others);return true;
  });
}

export function simpleRequest(q) {
  const nearby=norm(q).match(/^(.+?) (?:near me|around me|bei mir|in meiner nahe)$/);
  const kind=kindOf(nearby?.[1]||q);
  return kind?{type:'places',what:[kind],...(nearby?{where:{scope:'here'}}:{})}:
    {type:'place',name:q};
}

export function search(db,input) {
  const started=performance.now();
  const q=String(input.q||'').trim().slice(0,240), view=input.view||DEFAULT_VIEW;
  if(!q) return {results:[],area:'Map view',elapsed:0};
  const text=input.name||q, limit=Math.min(100,Math.max(1,input.limit||20));
  let results=[], note='';
  const number=[...text.matchAll(/\b\d{1,4}[a-z]?(?:[-/]\d+[a-z]?)?\b/gi)].at(-1);
  if(number) {
    const streetQuery=(text.slice(0,number.index)+' '+text.slice(number.index+number[0].length)).trim();
    const streets=named(db,streetQuery,view).filter(p=>p.kind==='street');
    const byId=new Map();
    for(const s of streets) if(!byId.has(s.id)) byId.set(s.id,s);
    const homes=byId.size?db.rows({sql:`SELECT * FROM {c}.addresses
      WHERE street_id IN (SELECT value FROM json_each(?)) AND house=?`,
      params:[JSON.stringify([...byId.keys()]),norm(number[0])]}):[];
    for(const h of homes) {
      const s=byId.get(h.street_id);
      const km=distance([h.lon,h.lat],centre(view)), proximity=12/(1+km/20);
      const ranked={...s,distance:km,score:s.score-s.why.proximity+proximity,why:{...s.why,proximity}};
      results.push({...ranked,...h,name:`${s.name} ${number[0]}`,kind:'address',
        precision:'house',score:ranked.score+25,why:{...ranked.why,house:'Exact mapped house number'}});
    }
    if(!results.length && streets.length) {
      results=streets.map(s=>({...s,precision:'street',why:{...s.why,house:'House number not found on this street'}}));
      note='House number not found on the streets checked. Showing street locations.';
    }
  }
  if(!results.length) results=named(db,text,view);
  if(input.withinKm!==undefined) results=results.filter(p=>distance([p.lon,p.lat],centre(view))<=input.withinKm);
  results=distinct(rank(results));
  const total=results.length;
  return {results:results.slice(0,limit),hasMore:total>limit,matched:total,area:'All available data',note,
    elapsed:performance.now()-started};
}
