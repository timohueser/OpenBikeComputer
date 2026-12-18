import {norm,compact,germanAlternative,spelling,hasSpelling,searchNames,streetNorm} from './text.mjs';
import {readings,addresses} from './addresses.mjs';
import {retrieval,corrections} from './retrieval.mjs';
import {cuisineOf,interpret} from './phrases.mjs';
export {norm} from './text.mjs';

export const DEFAULT_VIEW = [7.77, 47.965, 7.96, 48.06];
const SETTLEMENTS = ['city','town','village','hamlet'];
const STATION_PARTS = ['stop','stop_position','platform'];

// Owner policy: geographic prominence may break close matches; business prominence is zero.
const PROMINENT = ['country','state','city','town','village','hamlet','summit','pass','volcano',
  'island','lake','waterfall','castle','ruins','monument','museum','attraction'];
const prominenceSQL = `CASE WHEN p.kind IN (${PROMINENT.map(k=>"'"+k+"'").join(',')})
  THEN MIN(1,MAX(0,COALESCE(p.importance,0)))*8 ELSE 0 END`;
// The view centre comes in five parameters, so one prepared statement serves every view.
const candidateScore = `${prominenceSQL}+12/(1+(sqrt((p.lon-?)*(p.lon-?)*?+(p.lat-?)*(p.lat-?))*111.2)/20)`;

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

// Keep kilometres on the original line, including when a cut is inside a simplified segment.
// The first closest pass wins ties. A gap search needs every separate pass in route order.
export function routePositions(route, ds, range) {
  const total = ds.at(-1), [from,to] = range ?? [0,total];
  const start = from > 0 ? Math.min(route.length-1,ds.findLastIndex(km=>km<=from)+1) : 1;
  const end = to < total ? Math.max(start,ds.findLastIndex(km=>km<to)+1) : route.length-1;
  const size = Math.ceil(Math.sqrt(end-start+1)), blocks = [];
  let maxLat = 0;
  for (let first = start; first <= end; first += size) {
    const last = Math.min(end, first+size-1), box = [Infinity, Infinity, -Infinity, -Infinity];
    for (let i = first-1; i <= last; i++) {
      const [x, y] = route[i];
      box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y); box[2] = Math.max(box[2], x); box[3] = Math.max(box[3], y);
      maxLat = Math.max(maxLat, Math.abs(y));
    }
    // The margin covers rounding of projected points.
    blocks.push({first, last, box: [box[0]-1e-9, box[1]-1e-9, box[2]+1e-9, box[3]+1e-9]});
  }
  return (point, radius) => {
    const cos = Math.cos(point[1] * Math.PI / 180), least = Math.cos(Math.max(maxLat, Math.abs(point[1])) * Math.PI / 180);
    // A lower bound of `distance` from the point to any point in a box.
    const bounds = blocks.map(({box}) => 6371 * Math.PI / 180 * Math.hypot(
      Math.max(0, box[0]-point[0], point[0]-box[2]) * least, Math.max(0, box[1]-point[1], point[1]-box[3])));
    let best = {distance: Infinity, along: 0, index: Infinity};
    // Match the Places map projection in the plane at the place latitude.
    const offset = radius === undefined ? p => distance(point,p) :
      p => 6371 * Math.PI / 180 * Math.hypot((point[0]-p[0])*cos, point[1]-p[1]);
    if (radius !== undefined) radius += 1e-9; // Include exact edges after coordinate subtraction.
    const encounters = [];
    let previous = -1;
    const fraction = (a,b) => {
      const vx = (b[0]-a[0])*cos, vy = b[1]-a[1];
      const wx = (point[0]-a[0])*cos, wy = point[1]-a[1];
      return Math.max(0, Math.min(1, (vx*wx+vy*wy)/(vx*vx+vy*vy || 1)));
    };
    const scan = ({first, last}) => {
      for (let i = first; i <= last; i++) {
        const a = route[i-1], b = route[i];
        let t = fraction(a,b);
        // A reference projects onto the clipped line. A stop beyond the cut must not
        // turn into an apparent stop at the cut just because it is within the radius.
        if (range && radius === undefined && ds[i]>ds[i-1])
          t = Math.max((from-ds[i-1])/(ds[i]-ds[i-1]),Math.min(t,(to-ds[i-1])/(ds[i]-ds[i-1])));
        const d = offset([a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1])]);
        const along = ds[i-1]+t*(ds[i]-ds[i-1]);
        if (radius !== undefined) {
          if (d > radius) continue;
          // Even adjacent segments are two visits if their shared vertex leaves the corridor.
          if (previous !== i-1 || offset(a) > radius) encounters.push({distance:d,along,total});
          else if (d < encounters.at(-1).distance) encounters[encounters.length-1] = {distance:d,along,total};
          previous = i;
        } else if (d < best.distance || (d === best.distance && i < best.index)) best = {distance:d,along,index:i};
      }
    };
    if (radius !== undefined) {
      blocks.forEach((block,k)=>{ if (bounds[k]<=radius) scan(block); });
      // A cut on a vertex must behave like a cut inside a segment. Check the
      // adjoining segment before accepting a projection clamped to that vertex.
      return encounters.filter(p=>p.along>=from && p.along<=to &&
        !(p.along===from && start>1 && ds[start-1]===from && fraction(route[start-2],route[start-1])<1) &&
        !(p.along===to && end<route.length-1 && ds[end]===to && fraction(route[end],route[end+1])>0));
    }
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
  const whole=ns.some(n=>compact(n)===key);
  const prefix=ns.some(n=>compact(n).startsWith(key));
  let evidence=whole?'whole':prefix?'prefix':null;
  let match=whole?100:prefix?88:
    ns.some(n=>tokens.every(t=>n.split(' ').some(x=>x.startsWith(t))))?74:58;
  function contextual() {
    if(!whole) { evidence='context'; match=98; }
  }
  const context=norm(p.city+' '+p.postcode).split(' ');
  if(ns.some(n=>n&&(` ${text} `).includes(` ${n} `)&&norm(text.replace(n,'')).split(' ').filter(Boolean)
    .every(t=>context.some(c=>c.startsWith(t))))) contextual();
  for(const n of ns) {
    const name=compact(n);
    const remainder=key.startsWith(name)?key.slice(name.length):key.endsWith(name)?key.slice(0,-name.length):null;
    if(remainder&&context.some(c=>compact(c).startsWith(remainder)))contextual();
  }
  if(['city','town','village'].includes(p.kind)&&ns.some(n=>n.startsWith(text+' ')))contextual();
  // A folded alternative counts as a word match when the typed spelling is itself mapped.
  if(match===100 && preferred && !hasSpelling(p,preferred))match=74;
  // A whole settlement name (including a translation) outweighs the full proximity
  // range. A nearby mountain or pass can still win an ambiguous destination.
  const destination=STATION_PARTS.includes(p.kind) || p.kind==='information' ? -12 :
    match===100 && SETTLEMENTS.includes(p.kind) ? 12 :
    match===100 && ['summit','pass'].includes(p.kind) ? 8 : 0;
  if (fuzzy) match-=8*fuzzy;
  const km=distance([p.lon,p.lat],focus);
  const proximity=12/(1+km/20), importance=PROMINENT.includes(p.kind)?Math.min(1,Math.max(0,p.importance))*8:0;
  return {...p, distance:km, score:match+proximity+importance+destination,
    why:{match,proximity,importance,destination,correction:fuzzy,evidence}, precision:p.kind==='street'?'street':'place'};
}

function named(db,q,view,suggest) {
  const candidates = retrieval(db,view);
  const numbers = readings(q);
  const [x,y]=centre(view), scale=Math.cos(y*Math.PI/180);
  let preferred;
  function lookup(text,correction) {
    // House matching needs the same street groups as submission before checking numbers.
    const limit=correction || suggest && !numbers.length ? 64 : 400;
    const groups=candidates(text,correction?.term,limit,numbers);
    const places=db.places(groups.map(ids=>({
      sql:`SELECT p.id,${candidateScore} AS _score,p.source FROM {c}.place_records p
        WHERE p.id IN (SELECT value FROM json_each(?))`,
      params:[x,x,scale*scale,y,y,JSON.stringify(ids)],order:['-_score','source'],limit,
    })),suggest);
    if(text===q && places.some(p=>hasSpelling(p,q)))preferred=q;
    return places.map(p=>score(p,text,[x,y],correction?.edits,preferred));
  }
  const results=lookup(q);
  if(/[aou]e/i.test(q)) {
    const alt=germanAlternative(norm(q));
    if(alt!==norm(q)) results.push(...lookup(alt));
  }
  if(numbers.length && !results.some(p=>p.why.match===100)) {
    const address=addresses(db,results,q,numbers,(s,h,number)=>{
      const km=distance([h.lon,h.lat],[x,y]), proximity=12/(1+km/20);
      return {...s,...h,name:`${s.name} ${number}`,kind:'address',precision:'house',distance:km,
        score:s.score-s.why.proximity+proximity+25,why:{...s.why,proximity,house:'Exact mapped house number'}};
    });
    if(address) return address;
  }
  if(!results.some(p=>p.why.match>=96 || suggest && p.why.evidence))
    for(const c of corrections(db,q,suggest?2:undefined)) results.push(...lookup(c.text,c));
  return {results:results.filter(p=>p.why.match>=66)};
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
  return interpret(q).request;
}

export function search(db,input,{suggest=false}={}) {
  const started=performance.now();
  const q=String(input.q||'').trim().slice(0,240), view=input.view||DEFAULT_VIEW;
  if(!q) return {results:[],area:'Map view',elapsed:0};
  const text=input.name||q, limit=Math.min(100,Math.max(1,input.limit||20));
  let {results,note=''}=named(db,text,view,suggest);
  if(input.withinKm!==undefined) results=results.filter(p=>distance([p.lon,p.lat],centre(view))<=input.withinKm);
  results=distinct(rank(results));
  // Keep the best whole name, but show a matching settlement before more namesakes.
  if(results[0]?.why.match===100 && results[1]?.why.match===100) {
    const i=results.findIndex(p=>SETTLEMENTS.includes(p.kind));
    if(i>1 && results[i].why.evidence==='prefix' && !results[i].why.correction) {
      const [place]=results.splice(i,1);
      results.splice(1,0,place);
    }
  }
  const total=results.length;
  return {results:results.slice(0,limit),hasMore:total>limit,matched:total,area:'All available data',note,
    elapsed:performance.now()-started};
}
