import {norm, searchNames, streetNorm, germanAlternative} from './text.mjs';
import {POSTINGS} from './retrieval.mjs';

// A number in the street name, a house and a postcode. Longer sequences stay literal.
export function readings(text) {
  const numbers = [...text.matchAll(/(?<![\p{L}\p{M}\p{N}])\d+[a-z]?(?:[-/]\d+[a-z]?)?(?![\p{L}\p{M}\p{N}])/giu)];
  if (numbers.length > 3) return [];
  return numbers.map(({0: number, index}) => ({
    number, text: norm(text.slice(0,index)+' '+text.slice(index+number.length)),
  }));
}

function withoutCode(text, code) {
  return code ? (' '+text+' ').replace(' '+norm(code)+' ', ' ').trim() : text;
}

// A city can be abbreviated (Freiburg im Breisgau). A postcode must agree in full.
function matches(street, text) {
  const query = streetNorm(text).replaceAll(' ','');
  const city = streetNorm(street.city).replaceAll(' ','');
  const names = searchNames(street).map(n=>streetNorm(n).replaceAll(' ',''));
  return [query,germanAlternative(query)].some(key=>names.some(name=>{
    if (key === name) return true;
    const rest = key.startsWith(name) ? key.slice(name.length) :
      key.endsWith(name) ? key.slice(0,-name.length) : null;
    return rest !== null && city.startsWith(rest);
  }));
}

export function addresses(db, places, text, readings, houseResult) {
  const query = norm(text);
  const localities = places.filter(p => {
    if (!['city','town','village','hamlet'].includes(p.kind)) return false;
    const town = withoutCode(query,p.postcode);
    return town !== query && searchNames(p).some(n=>norm(n)===town);
  });
  if (localities.length) return {results:localities};

  const streets = new Map(), pairs = [];
  let conflict = false;
  for (const p of places) {
    if (p.kind !== 'street' || streets.has(p.id)) continue;
    for (const {text,number} of readings) {
      const rest = withoutCode(text,p.postcode);
      if (matches(p,rest)) {
        const match = 98; // same street and context evidence as a named lookup
        streets.set(p.id,{...p,score:p.score-p.why.match+match,why:{...p.why,match}});
        pairs.push([p.id,norm(number),number]);
      } else if (/\d/.test(rest) && matches(p,rest.replace(/\b\d+\b/g,' '))) {
        conflict = true;
      }
    }
  }
  if (!pairs.length) return conflict ? {results:[],note:'No street matches that postcode and locality.'} : null;

  const overflow = {results:[],note:'Too many houses. Add a postcode or locality.'};
  if (pairs.length > POSTINGS) return overflow;
  // CROSS JOIN keeps the bounded list outside the (street_id, house) index seek.
  const homes = db.rows({sql:`SELECT a.*,json_extract(v.value,'$[2]') AS number
    FROM json_each(?) v CROSS JOIN {c}.addresses a
    WHERE a.street_id=json_extract(v.value,'$[0]') AND a.house=json_extract(v.value,'$[1]')`,
    params:[JSON.stringify(pairs)],limit:POSTINGS+1});
  if (homes.length > POSTINGS) return overflow;
  if (homes.length) return {results:homes.map(({number,...h})=>houseResult(streets.get(h.street_id),h,number))};
  return {
    results:[...streets.values()].map(s=>({...s,why:{...s.why,house:'House number not found on this street'}})),
    note:'House number not found on the streets checked. Showing street locations.',
  };
}
