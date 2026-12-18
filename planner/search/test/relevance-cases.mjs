import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {openRegion} from '../installation.mjs';
import {join} from 'node:path';
import {readFileSync} from 'node:fs';
import {around, DEFAULT_VIEW, distance, norm} from '../web/engine.mjs';
import {lengths} from '../web/geography.mjs';
import {database} from './database.mjs';

const place = name => ({type:'place', name});
const restaurants = where => ({type:'places', what:['restaurant'], ...(where && {where})});
const target = (source, kind, precision='place') => ({source, kind, precision});
const named = (id, family, lang, q, view, ...allow) =>
  ({id, family, lang, input:{q, view}, meaning:place(q), allow});

export function fixture(extra = []) {
  const scripts = [
    ['no','Bodø'], ['pl','Łódź'], ['hi','नई दिल्ली'], ['ta','தமிழ்நாடு'],
  ];
  const street = 'Straße der Freundschaft zwischen Freiburg im Breisgau und seinen europäischen Partnerstädten';
  const {db, conn} = database([
    ...scripts.map(([,name], i) => [`n${100+i}`,name,'city',7.85,48,name,.5]),
    ['s104',street,'street',7.85,48,'Freiburg',.1],
    ['n105','München','restaurant',7.85,48,'Freiburg',0],
    ['n106','München','train_station',11.576,48.14,'München',0],
    ['n107','Station','hamlet',7.85,48,'Station',.1],
    ...extra,
  ]);
  conn.prepare("INSERT INTO addresses VALUES (?, '17',7.85,48,'w104')").run(
    conn.prepare("SELECT id FROM places WHERE source='s104'").get().id);
  conn.close();
  const view = DEFAULT_VIEW;
  return {db, cases:[
    named('alias','alias','en','Munich',view,target('r5','city')),
    named('namesake','exact','de','München',view,target('r5','city')),
    {id:'station-split',family:'station',lang:'en',input:{q:'München station',view:around([11.576,48.14],3)},
      meaning:{type:'places',what:['train_station'],where:{near:[{name:'München'}]}},
      alternative:place('München station'),allow:[target('n106','train_station')]},
    {...named('kandel','landmark','de','Kandel',view,target('n6','summit'),target('n11','pass'),
      target('r7','city')), ambiguity:'Mountain, pass or town'},
    {...named('krone','business','de','Hotel Krone',view,target('n8','hotel'),target('n9','hotel')),
      ambiguity:'Two hotels'},
    named('house','address','de','Kaiser Joseph Straße 12 Freiburg',view,target('w123','address','house')),
    named('long-house','address','de',street+' 17',view,target('w104','address','house')),
    ...scripts.map(([lang,q], i) => named('script-'+lang,'script',lang,q,view,target(`n${100+i}`,'city'))),
    named('absent','absent','en','Atlantis',view),
    {id:'selected', family:'category', lang:'en', input:{q:'restaurant',view,pointing:{anchor:[11.576,48.14]}},
      meaning:restaurants(), allow:[target('n21','restaurant')]},
  ]};
}

export const snapshot = {
  region:'central-switzerland',
  release:'fb3b44e197b98e17b1836693abce6081822cd8b9b52747385745278194ad443d',
  pois:'a4c9a7656c74a4762e16520c35d96260b3ea8aca4d28a12433b65255d1e071df',
  addresses:'92383a98c202b2e1c74533621a0519b6c5c2a3faf2d5860c983557d2fbbb3c24',
};

const meiringen = [8.187093,46.728552], engelberg = [8.4044,46.82235];
const near = around(engelberg, 3), far = around(meiringen, 3);
const village = target('n59644573','village');
const lucerne = target('n560719199','city');
const houses = ['n3112513913','w289885573'].map(s => target(s,'address','house'));

function returnWater() {
  const xml = readFileSync(new URL('../../../fixtures/sources/ride-assistant/replays/meiringen-out-and-back.gpx',import.meta.url),'utf8');
  const coordinates = [...xml.matchAll(/<trkpt lat="([^"]+)" lon="([^"]+)"/g)].map(m => [+m[2],+m[1]]);
  const total = lengths(coordinates).at(-1);
  if (!total) throw new Error('Empty Meiringen replay');
  const days = [{number:1,from:0,to:total/2},{number:2,from:total/2,to:total}];
  const request = {type:'places',what:['water'],where:{day:2},radius:{value:.25,unit:'km'}};
  const taps = ['n6781569986','n13972484144','n9520695765','n6781569985','n11117252931',
    'n5076881423','n9520695764','n5076709521','n7656648786','n8763939036'];
  return {id:'return-water',family:'day',lang:'en',meaning:request,
    input:{q:'water',view:far,plan:{coordinates,days},request},
    allow:[...taps.map(s => target(s,'drinking_water')),target('n8867754550','fountain')],
    along:[total/2,total]};
}

export async function regional() {
  const data = process.env.OBC_SEARCH_DATA;
  if (!data) throw new Error('Set OBC_SEARCH_DATA to the installed Swiss release search directory.');
  for (const component of ['pois','addresses']) {
    const file = join(data,component,snapshot.region+'.sqlite');
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(file)) hash.update(chunk);
    if (hash.digest('hex') !== snapshot[component]) throw new Error(`${file} differs from ${snapshot.release}`);
  }
  const {db} = openRegion(data,snapshot.region);
  return {db, cases:swissCases(db)};
}

export function swissCases(db) {
  const plan = {coordinates:[meiringen,engelberg],days:[]};
  // Enumerate the acceptable sources independently of the search indexes and the resolved anchor.
  const mapped = db.rows({sql:"SELECT source,lon,lat FROM {c}.place_records WHERE kind='restaurant'",order:['source']});
  const restaurant = (id, q, meaning, center, options={}) => ({
    id, family:'category', lang:'en', input:{q,view:far,...(meaning.where?.part && {plan})},
    meaning, center, allow:mapped.filter(p => distance([p.lon,p.lat],center) <= 3).map(p => target(p.source,'restaurant')),
    ...options,
  });
  const ends = [
    ['de','Restaurant am Anfang','Restaurant am Ende'],
    ['en','restaurants at the start','restaurants at the end'],
    ['fr','restaurants au début','restaurants à la fin'],
    ['it','ristoranti all’inizio','ristoranti alla fine'],
  ];
  return [
    named('engelberg-near','exact','de','Engelberg',near,village),
    named('engelberg-far','exact','de','Engelberg',far,village),
    named('engleberg','typo','de','Engleberg',far,village),
    named('alpnach','exact','de','Alpnach Dorf',far,target('n1499169491','village')),
    ...[['city',around([8.305812,47.052144],3)],['canton',around([8.171961,47.090821],3)]].map(([id,view]) =>
      ({...named('lucerne-'+id,'alias','en','Lucerne',view,lucerne),ambiguity:'City preferred, canton legitimate',
        tolerate:[target('n572184965','state')]})),
    {id:'station',family:'station',lang:'en',input:{q:'Meiringen station',view:far},
      meaning:{type:'places',what:['train_station'],where:{near:[{name:'Meiringen'}]}},
      alternative:place('Meiringen station'), allow:[target('n5007055738','train_station')]},
    restaurant('brunnen','restaurants in Brunnen',restaurants({near:[{name:'Brunnen'}]}),[8.605409,46.994044],
      {anchor:'n240035975'}),
    restaurant('category-typo','restaurrant',restaurants(),meiringen),
    named('house-no-code','address','de','Dorfstrasse 5, Engelberg',far,...houses),
    named('house-postcode','address','de','Dorfstrasse 5, 6390 Engelberg',far,...houses),
    named('house-first','address','de','5 Dorfstrasse 6390 Engelberg',far,...houses),
    named('postcode-last','address','de','Dorfstrasse 5 Engelberg 6390',far,...houses),
    named('postcode-village','address','de','6390 Engelberg',far,village),
    named('street-only','address','de','Dorfstrasse 5, 6391 Engelberg',far,target('s17a5e7de60a58860810e','street','street')),
    named('postcode-conflict','address','de','Dorfstrasse 5, 3860 Engelberg',far),
    ...ends.flatMap(([lang,start,end]) => [start,end].map((q,i) => {
      const part = i ? 'end' : 'start';
      const where = {scope:'route',part,...(!i && lang!=='en' && {section:true})};
      return restaurant(lang+'-'+part,q,restaurants(where),plan.coordinates[i],{lang,family:'endpoint'});
    })),
    returnWater(),
    named('outside','absent','en','Reykjavík',far),
    {id:'unsupported',family:'unsupported',lang:'en',input:{q:'Write me a poem',view:far},meaning:{type:'none'},allow:[]},
    restaurant('long-sentence','Please show me all the restaurants that are near the end of the route I have planned for this trip',
      restaurants({scope:'route',part:'end'}),engelberg,{family:'length'}),
    // 80 characters, 67 tokens with the pinned tokenizer. The location follows the cutoff.
    restaurant('overflow','restaurant '+'.'.repeat(62)+' at end',restaurants({scope:'route',part:'end'}),engelberg,
      {family:'length'}),
  ];
}

export function settlements(db) {
  const rows = db.rows({sql:`SELECT source,name,kind,lon,lat FROM {c}.place_records
    WHERE kind IN ('city','town','village','hamlet')`, order:['source']});
  const groups = Map.groupBy(rows, p => norm(p.name));
  const places = [];
  for (const [name, group] of groups) {
    if (name && group.length === 1) places.push(group[0]);
  }
  const cases = places.flatMap(({source,name,kind,lon,lat}) => {
    const point = [lon,lat];
    const distant = distance(point,meiringen) > distance(point,engelberg) ? far : near;
    return [['near',around(point,3)],['distant',distant]].map(([label,view]) =>
      named(source+'-'+label,'settlement-'+label,'und',name,view,target(source,kind)));
  });
  return {cases, distinct:places.length, excludedNames:groups.size-places.length, excludedPlaces:rows.length-places.length};
}
