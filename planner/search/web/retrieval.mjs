import {compact, norm, streetNorm, spans, editBudget, editDistance} from './text.mjs';

// Probe one past the budget. An incomplete list is evidence of a common key,
// never a sample of places (rowids depend on the bake and on the partition).
const POSTINGS = 640;
const LOCAL = 1536;
const CITIES = ['country','state','city','town','village'];
const MAX_TERM = 80; // lexicon in index.py

// FTS5 expands an unindexed prefix before the first row. Schema 7 indexes
// three characters. Longer prefixes may expand only inside a small list.
function expression(db,text) {
  const tokens = text.split(' ').slice(0,16);
  const last = [...tokens.at(-1)];
  const prefix = last.length===3 || last.length>3 && db.rows({
    sql:'SELECT rowid AS id FROM {c}.terms WHERE terms MATCH ?',
    params:['"'+last.slice(0,3).join('')+'"*'],limit:POSTINGS+1,
  }).length<=POSTINGS;
  return (tokens.length===1 ? 'name : ' : '') +
    tokens.map(t=>'"'+t+'"').join(' AND ') + (prefix ? '*' : '');
}

// Seek a complete neighbourhood around the rider. The R-tree
// holds points. Its traversal order is neither nearest-first nor stable.
function nearby(db,view) {
  const x = (view[0]+view[2])/2, y = (view[1]+view[3])/2;
  let ids = [], low = 0, high, scale = 1;
  for (let i=0; i<16; i++) {
    const bounds = view.map((v,i) => (i%2 ? y : x)*(1-scale)+v*scale);
    const points = db.rows({sql:`SELECT id FROM {c}.spatial
      WHERE east>=? AND north>=? AND west<=? AND south<=?`,params:bounds,bounds,limit:LOCAL+1});
    if (points.length>LOCAL) high = scale;
    else {
      ids = points;
      if (ids.length || bounds[0]<=-180 && bounds[2]>=180 && bounds[1]<=-90 && bounds[3]>=90) break;
      low = scale;
    }
    scale = high ? (low+high)/2 : scale*4;
  }
  if (!ids.length) return [];
  return db.rows({sql:`SELECT p.id,p.name,p.aliases,p.kind FROM {c}.place_records p
    WHERE p.id IN (SELECT value FROM json_each(?))`,params:[JSON.stringify(ids.map(p=>p.id))]});
}

function geographic(db,view,kinds=CITIES) {
  const found = [];
  // The category index orders each kind by longitude, then latitude. Seek
  // on both sides so a dense business prefix cannot displace a city.
  for (const kind of kinds) for (const east of [true,false]) {
    const direction = east ? '' : '-';
    const rows = db.rows({sql:`SELECT p.id,p.name,p.aliases,p.kind,p.lon,p.lat
      FROM {c}.place_records p INDEXED BY category_lookup WHERE kind=? AND lon${east?'>=':'<'}?`,
      params:[kind,(view[0]+view[2])/2],order:[direction+'lon',direction+'lat'],limit:129});
    // At a shared coordinate the index breaks ties by rowid. Keep the whole
    // group if it fits so neither insertion order nor cell order picks a winner.
    if (rows.length===129) {
      const {lon,lat} = rows.pop();
      const start = rows.findIndex(p=>p.lon===lon && p.lat===lat);
      if (start>=0) {
        rows.length = start;
        const tied = db.rows({sql:`SELECT p.id,p.name,p.aliases,p.kind FROM {c}.place_records p
          WHERE kind=? AND lon=? AND lat=?`,params:[kind,lon,lat],limit:POSTINGS+1});
        if (tied.length<=POSTINGS) rows.push(...tied);
      }
    }
    found.push(...rows);
  }
  return found;
}

export function knownLocality(db,text,view) {
  const kinds = ['city','town','village','hamlet','district','suburb','locality'];
  const term = norm(text);
  const rows = db.rows({sql:'SELECT place_id FROM {c}.names WHERE term=?',params:[term],limit:POSTINGS+1});
  if (!rows.length) return false;
  if (rows.length>POSTINGS) return geographic(db,view,kinds).some(p=>
    [p.name,...(p.aliases||'').split(';')].some(name=>norm(name)===term));
  return db.rows({sql:`SELECT 1 FROM {c}.place_records WHERE id IN (SELECT value FROM json_each(?))
    AND kind IN (${kinds.map(()=>'?').join(',')})`,params:[JSON.stringify(rows.map(r=>r.place_id)),...kinds],limit:1}).length>0;
}

export function retrieval(db,view) {
  let fallback;
  return function candidates(q, correction, limit) {
    const normalized = norm(q);
    const key = correction || compact(q);
    if (!key) return [];
    const ids = new Set(), exact = new Set(), cities = new Set();
    const prefix = db.rows({sql:`SELECT n.term,n.place_id FROM {c}.compact_names n
      WHERE n.term>=? AND n.term<?`,params:[key,key+'\uffff'],limit:POSTINGS+1});
    let broad = prefix.length>POSTINGS;
    const names = broad ? db.rows({sql:'SELECT term,place_id FROM {c}.compact_names WHERE term=?',
      params:[key],limit:POSTINGS+1}) : prefix;
    if (names.length<=POSTINGS) for (const n of names) {
      ids.add(n.place_id);
      if (n.term===key) exact.add(n.place_id);
    }

    const keys = new Set();
    if (!correction) {
      const street = streetNorm(q);
      for (const {term} of [...spans(q),...spans(street)]) if (term!==key) keys.add(term);
      const share = Math.floor(POSTINGS/Math.max(1,keys.size));
      for (const term of keys) {
        const matches = db.rows({sql:'SELECT place_id FROM {c}.compact_names WHERE term=?',params:[term],limit:share+1});
        if (matches.length>share) broad = true;
        else for (const n of matches) ids.add(n.place_id);
      }
      // A common single token would expand the FTS dictionary again.
      if (!broad || normalized.includes(' ')) {
        let exp = expression(db,normalized);
        if (street!==normalized) exp = `(${exp}) OR (${expression(db,street)})`;
        const matches = db.rows({sql:'SELECT rowid AS id FROM {c}.terms WHERE terms MATCH ?',params:[exp],limit:POSTINGS+1});
        if (matches.length>POSTINGS) broad = true;
        else for (const n of matches) ids.add(n.id);
      }
      // FTS can only check whole words below its three-character prefix index.
      if ([...normalized.split(' ').at(-1)].length<3) broad = true;
    }
    if (broad) {
      fallback ??= [...nearby(db,view),...geographic(db,view)];
      const tokens = normalized.split(' ');
      for (const p of fallback) {
        for (const name of [p.name,...(p.aliases||'').split(';')]) {
          const text = p.kind==='street' ? streetNorm(name) : norm(name);
          const x = text.replaceAll(' ','');
          if (x===key) exact.add(p.id);
          if (x.startsWith(key) || keys.has(x) || !correction &&
            tokens.every(t => text.split(' ').some(word => word.startsWith(t)))) {
            ids.add(p.id);
            if (CITIES.includes(p.kind)) cities.add(p.id);
          }
        }
      }
    }
    // Keep an independent chance for an exact name or a distant city
    // when the proximity sort could fill every slot with local prefixes.
    if (ids.size<=limit) return ids.size ? [[...ids]] : [];
    for (const id of exact) { cities.delete(id); ids.delete(id); }
    for (const id of cities) ids.delete(id);
    return [[...exact],[...cities],[...ids]].filter(group=>group.length);
  };
}

export function corrections(db,q) {
  const parts = spans(q).filter(p=>editBudget(p.term) && p.term.length<=MAX_TERM+editBudget(p.term));
  if (!parts.length) return [];
  const key = compact(q);
  const grams = [...new Set(Array.from({length:key.length-2},(_,i)=>key.slice(i,i+3)))];
  // Every trigram of a common name can overflow. Test deletions and
  // transpositions by equality, independently of the size of their postings.
  const variants = new Set();
  for (let i=0; i<key.length && key.length<=MAX_TERM+1; i++) {
    variants.add(key.slice(0,i)+key.slice(i+1));
    if (i+1<key.length) variants.add(key.slice(0,i)+key[i+1]+key[i]+key.slice(i+2));
  }
  const terms = new Set(db.rows({sql:`SELECT value AS term FROM json_each(?) v
    WHERE EXISTS (SELECT 1 FROM {c}.compact_names n WHERE n.term=v.value)`,
    params:[JSON.stringify([...variants])]}).map(p=>p.term));
  for (const gram of grams.slice(0,16)) {
    const rows = db.rows({sql:`SELECT l.term FROM {c}.fuzzy JOIN {c}.lexicon l ON l.rowid=fuzzy.rowid
      WHERE fuzzy MATCH ?`,params:['"'+gram+'"'],limit:65});
    if (rows.length<=64) for (const {term} of rows) terms.add(term);
  }
  // Common grams carry little information. Neighbours in spelling order also
  // recover late edits when every gram occurs in a long posting list.
  for (const after of [true,false]) {
    const rows = db.rows({sql:`SELECT term,place_id FROM {c}.compact_names WHERE term${after?'>=':'<'}?`,
      params:[key],order:after?['term']:['-term'],limit:32});
    for (const {term} of rows) terms.add(term);
  }
  const ranked = [...terms].filter(term=>term.length>=5 && term.length<=MAX_TERM &&
    parts.some(p=>Math.abs(p.term.length-term.length)<=editBudget(p.term)))
    .map(term=>({term,hits:grams.filter(g=>term.includes(g)).length}))
    .sort((a,b)=>b.hits-a.hits || a.term.length-b.term.length || (a.term<b.term?-1:1));
  const corrections = [];
  for (const {term} of ranked.slice(0,256)) for (const part of parts) {
    const budget = editBudget(part.term);
    if (Math.abs(term.length-part.term.length)>budget) continue;
    const edits = editDistance(term,part.term);
    if (edits>0 && edits<=budget) corrections.push({term,text:part.replace(term),edits});
  }
  const seen = new Set();
  return corrections.sort((a,b)=>a.edits-b.edits).filter(c=>{
    if (seen.has(c.text)) return false;
    seen.add(c.text);
    return true;
  }).slice(0,8);
}
