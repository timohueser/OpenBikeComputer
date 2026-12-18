import {readFileSync} from 'node:fs';
import {DEFAULT_VIEW} from '../web/engine.mjs';
import {lengths} from '../web/geography.mjs';
import {fixture} from './relevance-cases.mjs';
import {measure, now} from './relevance.mjs';

const {db, cases} = fixture([
  ['n108','Val di Nèspola','village',7.95,48.04,'Val di Nèspola',.5],
  ['n109','Forno Viola','bakery',7.95,48.04,'Val di Nèspola',.1],
]);
const places = (kind,...sources) => sources.map(source => ({source,kind,precision:'place'}));
const targets = {
  ...Object.fromEntries(cases.map(c => [c.id,c.allow])),
  valley: places('bakery','n109'),
  nearby: places('bakery','n1'),
  bakeries: places('bakery','n1','n2'),
  start: places('restaurant','n16','n105'),
  end: places('restaurant','n21'),
};
const coordinates = [[7.85,47.99],[11.576,48.14]];
const total = lengths(coordinates).at(-1);
const plan = {coordinates, days:[{number:1,from:0,to:total/2},{number:2,from:total/2,to:total}]};
const context = {view:DEFAULT_VIEW, here:coordinates[0], plan, now};

try {
  console.log(JSON.stringify({context, fixture:'relevance-cases + Val di Nèspola'}));
  for (const row of JSON.parse(readFileSync(0,'utf8'))) {
    const {id,family,text,request:meaning,target} = row;
    const allow = target ? targets[target] : [];
    if (!allow) throw new Error('Unknown destination: '+target);
    const view = cases.find(c => c.id === target)?.input.view ?? context.view;
    const input = {...context, view, q:text};
    // Replay the standalone result only if the submitted path actually asks for it.
    const parser = {parse(q) {
      if (q !== text || !row.parsed) throw new Error(row.parserError || 'No prediction for '+q);
      return {request:row.parsed,overflow:row.overflow,elapsed:0};
    }};
    try {
      const {metrics,invoked,request,submitted,resolved,literal} =
        await measure(db,parser,{id,family,input,meaning,allow});
      console.log(JSON.stringify({id,view,allow,invoked,request,submitted,resolved,literal,top1:metrics.top1}));
    } catch (error) {
      console.log(JSON.stringify({id,crash:String(error)}));
    }
  }
} finally {
  db.close();
}
