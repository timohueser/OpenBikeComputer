import {existsSync,statSync} from 'node:fs';
import path from 'node:path';
import {openCells} from './cells.mjs';

/** The region's whole search databases, `pois/<region>.sqlite` and `addresses/<region>.sqlite`, as a
 * release and a local bake install them; or one `<region>.sqlite` of a build of both components. */
export function openRegion(data,region) {
  const split=['pois','addresses'].map(component=>`${component}/${region}.sqlite`);
  const found=split.filter(name=>existsSync(path.join(data,name)));
  if(found.length&&found.length<split.length)throw new Error(`Missing search component: ${split.find(name=>!found.includes(name))}`);
  let files=found.length?found:[`${region}.sqlite`].filter(name=>existsSync(path.join(data,name)));
  if(!files.length)return null;
  files=files.map(name=>path.join(data,name));
  return {db:openCells(files),bytes:files.reduce((n,file)=>n+statSync(file).size,0)};
}
