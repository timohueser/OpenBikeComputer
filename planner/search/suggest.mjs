import {RequestError, validateInput} from './validation.mjs';
import {search} from './web/engine.mjs';

export function suggest(db,input) {
  const {suggest:q,view} = input;
  validateInput({q,view});
  if (Object.keys(input).length!==2 || view.some(v=>Number(v.toFixed(2))!==v))
    throw new RequestError('Expected only suggestion text and a coarse map view.');

  const text = q.normalize('NFC');
  const useful = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u.test(text)
    || (text.match(/[\p{L}\p{N}]/gu)?.length ?? 0)>=2;
  const results = useful ? search(db,{q,view,limit:6},{suggest:true}).results : [];
  return {
    results:results.map(({source,name,kind,precision,lon,lat,city,postcode,region,country,west,south,east,north})=>({
      source,name,kind,precision,lon,lat,city,postcode,region,country,
      // A house inherits the street's extent in the full place record.
      ...(precision!=='house' && {west,south,east,north}),
    })),
    attribution:db.metadata.attribution,
  };
}
