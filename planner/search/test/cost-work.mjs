import {execFileSync} from 'node:child_process';
import {mkdtempSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {pathToFileURL} from 'node:url';
import {federate} from '../federation.mjs';

// Keep the production UNION, per-file order/limit and hydration. Count distinct inputs to
// the sort key, including rows discarded by DISTINCT or LIMIT.
export function observe(files) {
  const conn = new DatabaseSync(':memory:');
  const names = files.map((file,i) => {
    conn.prepare(`ATTACH DATABASE ? AS c${i}`).run(pathToFileURL(file).href+'?mode=ro');
    return 'c'+i;
  });
  let work, statements;
  // SQLite can evaluate the key again when it copies a row into the sorter.
  const scored = names.map(()=>new Set());
  conn.function('tally', (file,id,value) => { scored[file].add(id); return value; });
  const db = federate({groups:() => [names], run(_,sql,params) {
    if (!work) return conn.prepare(sql).all(...params);
    const branch = sql.includes('.fuzzy ') ? 'trigram'
      : sql.includes('.terms ') ? 'globalFTS'
      : sql.includes(' AS _distance') ? 'category'
      : sql.includes(' AS _score') ? 'score'
      : sql.includes('.spatial') ? 'local'
      : sql.includes('category_lookup') ? 'geographic'
      : sql.includes('p.landmark_id') ? 'brief'
      : sql.includes('p.aliases') ? 'localNames'
      : sql.includes('.addresses') ? 'house'
      : sql.includes('p.*') ? 'hydrate'
      : sql.includes('AS term FROM json_each') ? 'variants'
      : sql.includes('.names ') || sql.includes('SELECT 1') ? 'probe'
      : sql.includes('n.term>=') ? 'compactPrefix'
      : sql.includes('WHERE term=') ? 'compactExact' : 'spelling';
    statements.push([branch,sql,params]);
    const entry = work[branch] ??= {queries:0, scored:0, rows:0, plans:[]};
    const plan = [...new Set(conn.prepare('EXPLAIN QUERY PLAN '+sql).all(...params)
      .map(row => row.detail).filter(detail => /SEARCH|B-TREE|VIRTUAL|SCAN [pln]$/.test(detail)))].join(' / ');
    if (!entry.plans.includes(plan)) entry.plans.push(plan);
    let file = 0;
    const counted = sql.replace(/(SELECT (?:DISTINCT )?(p\.id|l\.term),)(.*?) AS (_score|_distance|hits)/gs,
      (_,select,key,expr,alias) => `${select}tally(${file++},${key},${expr}) AS ${alias}`);
    if (!file && / AS (_score|_distance|hits)\b/.test(sql)) throw Error('Unrecognized score in '+branch);
    for (const set of scored) set.clear();
    const rows = conn.prepare(counted).all(...params);
    entry.queries++;
    for (const set of scored) entry.scored += set.size;
    entry.rows += rows.length;
    return rows;
  }});
  // Node does not expose sqlite3_stmt_status. Replay the original SQL separately,
  // including filters and probes that never produce a score or cross the bridge.
  function steps() {
    const counts = JSON.parse(execFileSync('python3',['-c',`
import json, sqlite3, sys
from pathlib import Path
files, statements = json.load(sys.stdin)
db = sqlite3.connect(':memory:', uri=True)
for i, path in enumerate(files):
    db.execute(f'ATTACH DATABASE ? AS c{i}', (Path(path).absolute().as_uri()+'?mode=ro',))
def tick():
    global steps
    steps += 100
counts = {}
for branch, sql, args in statements:
    steps = 0
    db.set_progress_handler(tick, 100)
    db.execute(sql, args).fetchall()
    counts[branch] = counts.get(branch, 0) + steps
print(json.dumps(counts))
`],{input:JSON.stringify([files,statements])}));
    for (const [branch,n] of Object.entries(counts)) work[branch].vmSteps = n;
    return Object.values(counts).reduce((a,b)=>a+b,0);
  }
  return {db, reset() { statements = []; return work = {}; }, steps, close:() => conn.close()};
}

export function fixture(size, local=6) {
  const dir = mkdtempSync(join(tmpdir(),'search-cost-'));
  const close = () => rmSync(dir,{recursive:true,force:true});
  try {
    execFileSync('python3',['-c',`
from pathlib import Path
import sys
from writer import Writer
w = Writer('cost', Path(sys.argv[1]), 'pois')
local = int(sys.argv[3])
for i in range(int(sys.argv[2]) + local):
    x, y = (8 + min(.001,.018/local)*i, 47) if i < local else (10 + i/100000, 49)
    name = f'Steinberg{i:04}'
    w.place(f'n{i+1}', name, name, 'hotel', x, y, '', '', 0, [x,y,x,y], '', '', 'de')
w.finish({'time_zone':'Europe/Berlin'})
`,dir,String(size),String(local)],{cwd:new URL('../',import.meta.url)});
    return {dir, files:[join(dir,'cost.sqlite')],close};
  } catch (error) { close(); throw error; }
}
