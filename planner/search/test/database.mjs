import {DatabaseSync} from 'node:sqlite';
import {mkdtempSync,readFileSync,rmSync} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {norm} from '../web/engine.mjs';
import {streetNorm,exact} from '../web/text.mjs';
import {openCells} from '../cells.mjs';

const root=mkdtempSync(path.join(os.tmpdir(),'planner-search-'));
process.on('exit',()=>rmSync(root,{recursive:true,force:true}));
let files=0;
// One search cell file; `conn` writes it and `db` reads it through the cell federation.
export function database(extra = [], include = () => true) {
const file=path.join(root,`${files++}.sqlite`);
const conn=new DatabaseSync(file);
conn.exec('PRAGMA synchronous=OFF; BEGIN');
conn.exec(readFileSync(new URL('../schema.sql',import.meta.url),'utf8'));
conn.exec(`CREATE TABLE names(term TEXT,place_id INTEGER,PRIMARY KEY(term,place_id)) WITHOUT ROWID;
  CREATE TABLE compact_names(term TEXT,place_id INTEGER,PRIMARY KEY(term,place_id)) WITHOUT ROWID;
  CREATE TABLE lexicon(term TEXT);
  CREATE VIRTUAL TABLE terms USING fts5(name,context,content='',detail=column,
    tokenize='unicode61 remove_diacritics 2 categories ''L* N* M*''',prefix='3');
  CREATE VIRTUAL TABLE fuzzy USING fts5(term,content='lexicon',detail=none,tokenize='trigram');`);
const records=[
  ['n1','Bäckerei Müller','bakery',7.85,47.99,'Freiburg',.1],
  ['n2','Brotzeit','bakery',7.86,47.99,'Freiburg',.1],
  ['n3','Bakery Design Studio','office',7.8501,47.99,'Freiburg',.9],
  ['n4','Bäckerei München','bakery',11.576,48.14,'München',.1],
  ['r5','München','city',11.576,48.137,'München',.8,'Munich'],
  ['n6','Kandel','summit',8.012,48.062,'Waldkirch',.5],
  ['r7','Kandel','city',8.195,49.08,'Kandel',.5],
  ['n8','Hotel Krone','hotel',7.86,47.99,'Freiburg',.2],
  ['n9','Hotel Krone','hotel',11.57,48.13,'München',.95],
  ['s10','Kaiser-Joseph-Straße','street',7.85,47.99,'Freiburg',.05],
  ['n11','Kandel','pass',8.016,48.065,'Simonswald',.5],
  ['s12','Kandel','street',8.016,48.065,'Simonswald',.05],
  ['s13','Kandel','street',8.015,48.066,'Waldkirch',.05],
  ['s14','Habsburgerstraße','street',7.854,48.01,'Freiburg',.05],
  ['s15','Habsburgerstr.','street',11.57,48.13,'München',.05],
  ['n16','La Luna','restaurant',7.85,47.99,'Freiburg',.1,'','italian;pizza'],
  ['n17','Express Döner','fast_food',7.86,47.99,'Freiburg',.1],
  ['n18','Asia Wok','fast_food',7.855,47.99,'Freiburg',.1,'','asian'],
  ['n19','Orient Grill','fast_food',7.86,47.98,'Freiburg',.1,'','kebab;pizza'],
  ['n20','Pizza Werbeagentur','office',7.85,47.99,'Freiburg',.1],
  ['n21','Pizzeria Roma','restaurant',11.576,48.14,'München',.1],
  ['n22','MediaMarkt','electronics',7.85,47.99,'Freiburg',.1],
  ['n23','Media Markt','electronics',11.57,48.13,'München',.95],
  ['n24','SilberFuchs','shop',7.86,47.99,'Freiburg',.1],
  ['n25','Silberfuchsmuseum','museum',7.86,47.99,'Freiburg',.1],
  ['s26','Rathausplatz','street',7.85,47.99,'Freiburg',.05],
  ...extra,
];
records.forEach(([source,name,kind,lon,lat,city,importance,aliases='',cuisine='',postcode='',country='de'],i)=>{
  if (!include(source)) return;
  const bounds=kind==='city'?[lon-.1,lat-.1,lon+.1,lat+.1]:[lon,lat,lon,lat];
  conn.prepare('INSERT INTO place_contexts VALUES (?,?,?,?,?,?)').run(i+1,city,postcode,'',city+' '+postcode,country);
  conn.prepare('INSERT INTO place_records VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)').run(i+1,source,name,aliases?name+';'+aliases:null,kind,lon,lat,i+1,importance,...bounds,cuisine,'','','','',null);
  const mapped=new Set([name,...aliases.split(';')].map(exact).filter(Boolean));
  const forms=new Set(mapped);
  for(const key of mapped) {
    conn.prepare('INSERT INTO names VALUES (?,?)').run(key,i+1);
    forms.add(norm(key));
    forms.add(norm(key.replaceAll('ä','ae').replaceAll('ö','oe').replaceAll('ü','ue')));
  }
  if(kind==='street')for(const term of [...forms])forms.add(streetNorm(term));
  conn.prepare('INSERT INTO terms(rowid,name,context) VALUES (?,?,?)').run(i+1,[...forms].join(' '),norm(city+' '+postcode));
  for(const t of forms) {
    conn.prepare('INSERT OR IGNORE INTO compact_names VALUES (?,?)').run(t.replaceAll(' ',''),i+1);
  }
});
conn.exec("INSERT INTO lexicon SELECT DISTINCT term FROM compact_names WHERE length(term) BETWEEN 5 AND 80; INSERT INTO fuzzy(fuzzy) VALUES('rebuild')");
conn.exec("INSERT INTO addresses VALUES (10,'12',7.851,47.991,'w123')");
conn.exec("INSERT INTO addresses VALUES (14,'10',7.854,48.01,'w14'),(14,'10',7.854,48.03,'w141'),(15,'10',11.57,48.13,'w15')");
conn.exec(readFileSync(new URL('../indexes.sql',import.meta.url),'utf8'));
const metadata=conn.prepare('INSERT INTO metadata VALUES (?,?)');
for(const [key,value] of Object.entries({schema:7,time_zone:'Europe/Berlin',attribution:['OSM contributors']}))
  metadata.run(key,JSON.stringify(value));
conn.exec('COMMIT');

return {db:openCells([file]),conn,records,file};
}
