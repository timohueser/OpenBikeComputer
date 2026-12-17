import { knownLocality } from './web/retrieval.mjs';
import { DEFAULT_VIEW, kindOf, norm } from './web/engine.mjs';

// Only split a literal category or mapped name from a mapped locality. Sentences go to the model.
export function localQuery(db, text, view=DEFAULT_VIEW) {
  if (db.rows({sql: 'SELECT 1 FROM {c}.names WHERE term>=? AND term<?',
    params: [norm(text), norm(text) + '\uffff'], limit: 1}).length) return null;
  const words = text.trim().split(/\s+/);
  for (let i = 1; i < words.length; i++) {
    const name = words.slice(0, i).join(' ');
    const place = words.slice(i).join(' ').replace(/^(?:in|near|bei|dans|à|a|en|vicino a)\s+/i, '');
    const kind = kindOf(name);
    if (!kind && !db.rows({sql:'SELECT 1 FROM {c}.names WHERE term=?',params:[norm(name)],limit:1}).length) continue;
    if (!knownLocality(db, place, view)) continue;
    return kind
      ? { type: 'places', what: [kind], where: { near: [{ name: place }] } }
      : { type: 'place', name, near: { name: place } };
  }
  return null;
}
