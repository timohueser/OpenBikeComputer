import {compact, exact, hasSpelling, norm, prefixEnd, searchNames, streetNorm, spans, editBudget, editDistance} from './text.mjs';
import {compare} from '../federation.mjs';

// Probe one past the budget. An incomplete list is evidence of a common key,
// never a sample of places (rowids depend on the bake and on the partition).
export const POSTINGS = 640;
const LOCAL = 1536;
const CITIES = ['country','state','city','town','village'];
const MAX_TERM = 80; // lexicon in index.py

// FTS5 expands an unindexed prefix before the first row. Schema 7 indexes
// three characters. Longer prefixes may expand only inside a small list.
function expression(db,text,expand=true) {
  const tokens = text.split(' ').slice(0,16);
  const last = [...tokens.at(-1)];
  // A common locality in the context column must not saturate a name-only probe.
  const scope = tokens.length===1 ? 'name : ' : '';
  const prefix = expand && (last.length===3 || last.length>3 && db.rows({
    sql:'SELECT rowid AS id FROM {c}.terms WHERE terms MATCH ?',
    params:[scope+'"'+last.slice(0,3).join('')+'"*'],limit:POSTINGS+1,
  }).length<=POSTINGS);
  const match = scope + tokens.map(t=>'"'+t+'"').join(' AND ') + (prefix ? '*' : '');
  return {match,prefix};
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
  return nameRows(db,ids.map(p=>p.id));
}

function nameRows(db,ids) {
  return db.rows({sql:`SELECT p.id,p.name,p.aliases,p.kind FROM {c}.place_records p
    WHERE p.id IN (SELECT value FROM json_each(?))`,params:[JSON.stringify(ids)]});
}

function geographic(db,view) {
  const found = [];
  // The category index orders each kind by longitude, then latitude. Seek
  // on both sides so a dense business prefix cannot displace a city.
  for (const kind of CITIES) for (const east of [true,false]) {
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

export function retrieval(db,view) {
  let fallback;
  return function candidates(q, correction, limit, readings = []) {
    const normalized = norm(q);
    const folded = correction || normalized.replaceAll(' ','');
    const key = correction || exact(q).replaceAll(' ','');
    if (!key) return [];
    const ids = new Set(), cities = new Set();
    let full = new Set();
    let broad = false;
    for (const term of new Set([key,folded])) {
      let names = db.rows({sql:`SELECT n.term,n.place_id FROM {c}.compact_names n
        WHERE n.term>=? AND n.term<?`,params:[term,prefixEnd(term)],limit:POSTINGS+1});
      if (names.length>POSTINGS) {
        broad = true;
        names = db.rows({sql:'SELECT term,place_id FROM {c}.compact_names WHERE term=?',
          params:[term],limit:POSTINGS+1});
      }
      if (names.length>POSTINGS && !correction && term===key) {
        names = db.rows({sql:'SELECT term,place_id FROM {c}.names WHERE term=?',
          params:[exact(q)],limit:POSTINGS+1});
      }
      if (names.length<=POSTINGS) for (const n of names) {
        ids.add(n.place_id);
        if (n.term.replaceAll(' ','')===term) full.add(n.place_id);
      }
    }

    const keys = new Set();
    const street = streetNorm(q), streetKey = street.replaceAll(' ','');
    if (!correction) {
      for (const {term} of [...spans(q),...spans(street)]) if (term!==folded) keys.add(term);
      const share = Math.floor(POSTINGS/Math.max(1,keys.size));
      for (const term of keys) {
        const matches = db.rows({sql:'SELECT place_id FROM {c}.compact_names WHERE term=?',params:[term],limit:share+1});
        if (matches.length>share) broad = true;
        else for (const n of matches) {
          ids.add(n.place_id);
          if (term===streetKey) full.add(n.place_id);
        }
      }
      // A common single token would expand the FTS dictionary again.
      if (!broad || normalized.includes(' ')) {
        try {
          const forms = [...new Set([normalized,street])].map(text=>expression(db,text));
          if (forms.some(form=>!form.prefix)) broad = true;
          // All house readings share the same posting budget. Only the literal gets prefix expansion.
          const alternatives = new Set(forms.map(form=>form.match));
          const phrases = readings.map(r=>r.text);
          // Keep the street and town available to detect a conflicting postcode.
          if (readings.length===2) {
            const context = norm(normalized.replace(/\b\d+\b/g,' '));
            if (context.includes(' ')) phrases.push(context);
          }
          for (const phrase of phrases) for (const key of [phrase,streetNorm(phrase)])
            if (key) alternatives.add(expression(db,key,false).match);
          const exp = [...alternatives].map(match=>`(${match})`).join(' OR ');
          const matches = db.rows({sql:'SELECT rowid AS id FROM {c}.terms WHERE terms MATCH ?',params:[exp],limit:POSTINGS+1});
          if (matches.length>POSTINGS) broad = true;
          else for (const n of matches) ids.add(n.id);
        } catch (error) {
          // A cached schema-7 cell can tokenize a vowel mark as a word break.
          if (!error.message.includes('phrase queries are not supported')) throw error;
          broad = true;
        }
      }
    }
    if (broad) {
      fallback ??= [...nearby(db,view),...geographic(db,view)];
      const tokens = normalized.split(' ');
      for (const p of fallback) {
        for (const name of searchNames(p)) {
          const text = p.kind==='street' ? streetNorm(name) : norm(name);
          const x = text.replaceAll(' ','');
          if (x===folded || !correction && p.kind==='street' && x===streetKey) {
            full.add(p.id);
            ids.add(p.id);
            break;
          }
          if (x.startsWith(folded) || keys.has(x) || !correction &&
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
    // Full keyboard matches can themselves fill the proximity shortlist.
    if (!correction && full.size>limit) {
      const literal = nameRows(db,[...full]).filter(p=>hasSpelling(p,q));
      if (literal.length) full = new Set(literal.map(p=>p.id));
    }
    for (const id of full) { cities.delete(id); ids.delete(id); }
    for (const id of cities) ids.delete(id);
    return [[...full],[...cities],[...ids]].filter(group=>group.length);
  };
}

export function corrections(db,q,limit=8) {
  const parts = spans(q).filter(p=>editBudget(p.length) && p.length<=MAX_TERM+editBudget(p.length));
  if (!parts.length) return [];
  const key = compact(q);
  const chars = [...key];
  const grams = [...new Set(chars.slice(2).map((_,i)=>chars.slice(i,i+3).join('')))];
  // Every trigram of a common name can overflow. Test deletions and
  // transpositions by equality, independently of the size of their postings.
  const variants = new Set();
  for (let i=0; i<chars.length && chars.length<=MAX_TERM+1; i++) {
    const start=chars.slice(0,i).join(''), end=chars.slice(i+1).join('');
    variants.add(start+end);
    if (i+1<chars.length) variants.add(start+chars[i+1]+chars[i]+chars.slice(i+2).join(''));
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
  const ranked = [...terms].map(term=>({term,length:[...term].length}))
    .filter(({length})=>length>=5 && length<=MAX_TERM &&
      parts.some(p=>Math.abs(p.length-length)<=editBudget(p.length)))
    .map(t=>({...t,hits:grams.filter(g=>t.term.includes(g)).length}))
    .sort((a,b)=>b.hits-a.hits || a.length-b.length || compare(a.term,b.term));
  const corrections = [];
  for (const {term,length} of ranked.slice(0,256)) for (const part of parts) {
    const budget = editBudget(part.length);
    if (Math.abs(length-part.length)>budget) continue;
    const edits = editDistance(term,part.term);
    if (edits>0 && edits<=budget) corrections.push({term,text:part.replace(term),edits});
  }
  const seen = new Set();
  return corrections.sort((a,b)=>a.edits-b.edits).filter(c=>{
    if (seen.has(c.text)) return false;
    seen.add(c.text);
    return true;
  }).slice(0,limit);
}
