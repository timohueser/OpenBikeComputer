import {isDeepStrictEqual} from 'node:util';
import {openingHours} from '../hours.mjs';
import {resolve, resolvePoint} from '../resolver.mjs';
import {searchRuntime} from '../runtime.mjs';
import {validateRequest} from '../validation.mjs';
import {search} from '../web/engine.mjs';

export const now = '2026-09-14T10:00:00Z';

function matches(p, target) {
  return p.source === target.source && p.kind === target.kind && p.precision === target.precision;
}

export function score(c, answer, candidates, parsed, anchor) {
  const {results=[], request, changes} = answer;
  const {ignored, ...meaning} = request;
  const interpretation = c.meaning.type === 'none'
    ? parsed?.type === 'none' && !!answer.notice
    : isDeepStrictEqual(meaning,c.meaning) || !!c.alternative && isDeepStrictEqual(meaning,c.alternative);
  const allowed = p => c.allow.some(t => matches(p,t));
  const inside = p => !c.along || p.position?.along >= c.along[0] && p.position.along <= c.along[1];
  const rank = results.findIndex(p => allowed(p) && inside(p)) + 1;
  const misleading = !!changes || !!results.length && rank !== 1 && !c.tolerate?.some(t => matches(results[0],t));
  const empty = !results.length && !changes;
  const candidate = c.allow.some(t => candidates.has(t.source));
  let stage = null;
  if (!interpretation) stage = 'interpretation';
  else if (changes || !c.allow.length && !empty) stage = 'unexpected answer';
  else if (c.anchor && anchor?.source !== c.anchor) stage = 'anchor';
  else if (c.allow.length && rank !== 1) {
    if (rank) stage = 'ranking';
    else if (results.some(allowed)) stage = 'occurrence';
    else if (c.allow.some(t => t.precision === 'house') && results[0]?.precision === 'street') stage = 'precision';
    else if (c.meaning.type === 'places') stage = 'scope or filtering';
    else stage = candidate ? 'scoring or filtering' : 'candidate';
  }
  return {interpretation, top1:c.allow.length ? rank === 1 : null, top5:c.allow.length ? rank > 0 && rank <= 5 : null,
    misleading, empty, stage, candidate, rank:rank || null};
}

function outcome({type, results=[], area, notice, note, changes}) {
  return {type, area, changes, notice:notice || undefined, note:note || undefined, count:results.length,
    first:results.slice(0,5).map(({source,kind,precision,name,lon,lat,position}) =>
      ({source,kind,precision,name,lon,lat,along:position?.along}))};
}

export async function measure(db, parser, c) {
  validateRequest(c.meaning);
  const hours = openingHours(db.metadata.time_zone);
  const input = {...c.input, now};
  const candidates = new Set();
  function observe(rows) {
    for (const p of rows) if (p.source) candidates.add(p.source);
    return rows;
  }
  const observed = {...db,
    places:queries => observe(db.places(queries)),
    rows:query => observe(db.rows(query)),
  };
  let parsed, invoked = false;
  const runtime = searchRuntime({db:observed, hours, parser:{async parse(q) {
    invoked = true;
    const result = await parser.parse(q);
    parsed = result.request;
    return result;
  }}});
  const answer = await runtime.query(input);
  let anchor, control;
  try {
    if (c.anchor) anchor = resolvePoint(db,c.meaning.where.near[0],input);
    control = resolve(db,c.meaning,{...input,openingState:hours.openingState,timeZone:hours.timeZone});
  } catch (error) {
    control = {type:'unresolved', note:error.message};
  }
  const metrics = score(c,answer,candidates,parsed,anchor);
  const literal = search(db,input);
  if (!invoked && !input.request && input.q.length <= 80 && !c.family.startsWith('settlement-') && parser.status)
    parsed = (await parser.parse(input.q)).request;
  return {metrics, invoked, parsed, resolvedAnchor:anchor, request:answer.request, submitted:outcome(answer),
    resolved:outcome(control), literal:outcome(literal)};
}

export function summarize(rows) {
  const groups = Map.groupBy(rows, r => r.family + (r.ambiguity ? ' (ambiguous)' : ''));
  return Object.fromEntries([...groups].map(([family, group]) => {
    const rates = {};
    for (const key of ['interpretation','top1','top5','misleading','empty']) {
      const values = group.map(row => row.metrics[key]).filter(value => value !== null);
      rates[key] = [values.filter(Boolean).length, values.length];
    }
    return [family,rates];
  }));
}
