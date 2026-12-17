import {execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {parseArgs} from 'node:util';
import {openRegion} from '../installation.mjs';
import {parserProcess} from '../parser.mjs';
import {fixture, settlements, snapshot, swissCases} from './relevance-cases.mjs';
import {measure, now, summarize} from './relevance.mjs';

const {values:{swiss,sweep}} = parseArgs({options:{swiss:{type:'boolean'},sweep:{type:'boolean'}}});
if (sweep && !swiss) throw new Error('Use --swiss for the regional sweep.');
const print = data => console.log(JSON.stringify(data));
const git = (...args) => execFileSync('git',args,{encoding:'utf8'}).trim();
const code = git('rev-parse','HEAD') + (git('status','--porcelain','.') ? '+dirty' : '');

async function regional() {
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

const {db,cases} = swiss ? await regional() : fixture();
const parser = swiss
  ? parserProcess(process.env.OBC_SEARCH_PYTHON || resolve(import.meta.dirname,'../.venv/bin/python'),
    resolve(process.env.OBC_SEARCH_DATA,'model'), message => console.error(message))
  : {parse() { throw new Error('Fixture parser unavailable'); }};
try {
  if (swiss) {
    for (let i=0; i<200 && !parser.status().ready; i++) await delay(50);
    if (!parser.status().ready) throw new Error(parser.status().message);
  }
  print({code, node:process.version, data:swiss ? snapshot : 'test/database.mjs + fixture',
    osm:db.metadata.osm_sha256, schema:db.metadata.schema, now, timeZone:db.metadata.time_zone,
    model:parser.status?.().model ?? 'Unavailable parser stand-in', sweep:!!sweep});
  if (sweep) {
    const {cases:views,...population} = settlements(db);
    print({population,views:views.length});
    cases.push(...views);
  }
  const rows = [];
  for (const c of cases) {
    const result = await measure(db,parser,c);
    if (swiss && !parser.status().ready) throw new Error(parser.status().message);
    print({...c,...result});
    rows.push({family:c.family,ambiguity:c.ambiguity,metrics:result.metrics});
  }
  print({summary:summarize(rows)});
} finally {
  parser.close?.();
  db.close();
}
