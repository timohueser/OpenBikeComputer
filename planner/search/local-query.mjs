import { kindOf } from './web/engine.mjs';
import { compact, prefixEnd } from './web/text.mjs';

// Only split a literal category or mapped name from a mapped locality. Sentences go to the model.
export function localQuery(db, text) {
  const key = compact(text);
  if (db.rows({sql: 'SELECT 1 FROM {c}.compact_names WHERE term>=? AND term<?',
    params: [key, prefixEnd(key)], limit: 1}).length) return null;
  const words = text.trim().split(/\s+/);
  for (let i = 1; i < words.length; i++) {
    const name = words.slice(0, i).join(' ');
    const place = words.slice(i).join(' ').replace(/^(?:in|near|bei|dans|à|a|en|vicino a)\s+/i, '');
    const kind = kindOf(name);
    if (!kind && !db.rows({sql:'SELECT 1 FROM {c}.compact_names WHERE term=?',params:[compact(name)],limit:1}).length) continue;
    // A geographic sample cannot establish whether a named locality exists.
    if (!db.rows({sql:`SELECT 1 FROM {c}.compact_names n JOIN {c}.place_records p ON p.id=n.place_id
      WHERE n.term=? AND p.kind IN ('city','town','village','hamlet','district','suburb','locality')`,
      params:[compact(place)],limit:1}).length) continue;
    return kind
      ? { type: 'places', what: [kind], where: { near: [{ name: place }] } }
      : { type: 'place', name, near: { name: place } };
  }
  return null;
}
