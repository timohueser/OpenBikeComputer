import {interpret} from './web/phrases.mjs';
import {POSTINGS,retrieval} from './web/retrieval.mjs';
import {around} from './web/engine.mjs';
import {compact,exact,prefixEnd} from './web/text.mjs';

const populated="'city','town','village','hamlet'";
const settlements=`FROM {c}.compact_names n JOIN {c}.place_records p ON p.id=n.place_id
  WHERE n.term=? AND p.kind IN (${populated},'district','suburb','locality')`;

export function localQuery(db,text,plan) {
  const known=(name,locality)=>db.rows({
    sql:locality ? 'SELECT 1 '+settlements : 'SELECT 1 FROM {c}.compact_names WHERE term=?',
    params:[compact(name)],limit:1,
  }).length>0;
  const key=compact(text);
  const first=db.rows({sql:'SELECT term FROM {c}.compact_names WHERE term>=? AND term<?',
    params:[key,prefixEnd(key)],order:['term'],limit:1})[0];
  const boundary=exact(text)+' ';
  const continues=()=>db.rows({sql:'SELECT 1 FROM {c}.names WHERE term>=? AND term<?',
    params:[boundary,prefixEnd(boundary)],limit:1}).length>0;
  return interpret(text,{known,continues,routed:plan?.coordinates?.length>1,
    whole:first?.term===key,prefix:!!first});
}

// Apply the kind constraint before the limit, even with many nearer namesakes.
export function localities(db,name,[x,y]) {
  const key=compact(name), cos=Math.cos(y*Math.PI/180)**2;
  const rows=db.rows({sql:'SELECT p.id '+settlements,params:[key],limit:POSTINGS+1});
  if(!rows.length)return [];
  const broad=rows.length>POSTINGS;
  const ids=broad ? retrieval(db,around([x,y],10))(name,null,POSTINGS).flat() : rows.map(p=>p.id);
  const places=db.places([{
    sql:`SELECT p.id,(p.lon-?)*(p.lon-?)*?+(p.lat-?)*(p.lat-?) AS _distance,
      p.kind IN (${populated}) AS _settled,p.source ${settlements}
      AND p.id IN (SELECT value FROM json_each(?))`,
    params:[x,x,cos,y,y,key,JSON.stringify(ids)],order:['-_settled','_distance','source'],limit:4,
  }]);
  if(!places.length)throw new Error(`Too many places called “${name}”. Try a more specific name.`);
  return places;
}
