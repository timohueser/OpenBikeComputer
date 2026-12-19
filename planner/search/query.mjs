import { search } from './web/engine.mjs';
import { baseKind, resolve } from './resolver.mjs';
import { validateRequest, RequestError } from './validation.mjs';
import { localQuery } from './local-query.mjs';
import { missedDayHalf, planSearch } from './web/phrases.mjs';

const withContent = place => ({ ...place, content: place.content ? JSON.parse(place.content) : undefined });

export async function answerQuery(db, input, parser, hours) {
  const now = input.now === undefined ? Date.now() : Date.parse(input.now);
  if (input.source) {
    const results = db.rows({sql: 'SELECT p.* FROM {c}.places p WHERE p.source = ?', params: [input.source], limit: 1, bounds: input.view});
    return {type:'places', request:{type:'place',name:input.q}, results:results.map(place=>({
      ...withContent(place), precision:'place', distance:0, hoursStatus:hours.currentOpening(place,now),
    }))};
  }
  let canRetry = false;
  const local = !input.request && input.q.length <= 80 ? localQuery(db, input.q, input.plan) : null;
  let ordinary;
  let request = input.request || local?.request || {type:'place', name:input.q},
    notice = input.request || local ? '' : 'Sentences can have up to 80 characters. Showing ordinary place search.',
    elapsed = 0;
  if (local && request.type === 'place' && !request.near) {
    ordinary = search(db, { q: input.q, view: input.view, limit: input.limit });
    if (!ordinary.note && !ordinary.results.some(p => p.why.evidence || p.why.house)) {
      const planned = planSearch(input.q, input);
      if (planned?.notice)
        return { type: 'unresolved', request: {type:'none'}, results: [], parserMs: 0, notice: planned.notice };
      let parsed;
      try {
        parsed = planned ? { request: planned, elapsed: 0 } : await parser.parse(input.q);
        validateRequest(parsed.request);
        request = parsed.request;
        if (parsed.overflow) notice = 'The model could not read the entire sentence. Try a shorter one.';
        else if (request.type === 'places' && missedDayHalf(input.q, request.where))
          notice = 'Couldn’t narrow the search to the requested half of the day.';
        elapsed = parsed.elapsed;
      } catch (error) {
        // Model labels and the request contract can drift; that must not fail the search.
        const unsupported = error instanceof RequestError;
        if (unsupported) console.error('Unsupported query model request:', JSON.stringify(parsed.request));
        canRetry = !unsupported;
        notice = `${unsupported ? 'The query model returned an unsupported request.' : error.message} Showing ordinary place search.`;
      }
    }
  }
  // A cuisine shows as its own filter, which the rider can remove.
  if (request.type === 'places') {
    const cuisine = request.cuisine || request.what.find((k) => baseKind(k) !== k);
    if (cuisine)
      request = { ...request, what: [...new Set(request.what.map(baseKind))], cuisine };
  }
  if (request.type === 'none' || (request.ignored?.length && !['place', 'places', 'stretches'].includes(request.type))) {
    notice ||= request.type === 'none' ? 'The sentence was not understood.' : 'Part of the route change was not understood.';
    notice += ' Showing ordinary place search.';
    request = { type: 'place', name: input.q, ignored: request.ignored || [] };
  }
  let answer;
  try {
    if (request.type !== 'place' || request.name !== input.q || request.near) ordinary = null;
    answer = ordinary ? { type: 'places', ...ordinary } : resolve(db, request, input);
  } catch (error) {
    answer = { type: 'unresolved', results: [], note: error.message, code: error.code === 'location' ? 'location' : undefined };
  }
  if (answer.results) answer.results = answer.results.map(place => ({ ...withContent(place), hoursStatus: hours.currentOpening(place, now) }));
  if (local?.alternatives) answer.alternatives = local.alternatives;
  return { ...answer, request, notice, canRetry, parserMs: elapsed };
}
