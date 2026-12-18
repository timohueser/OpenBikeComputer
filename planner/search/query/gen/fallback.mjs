// Exclude category lookups the local grammar already handles. A mapped name
// depends on the loaded region, so keep name and edit examples for contrast.
import {createInterface} from 'node:readline';
import {interpret} from '../../web/phrases.mjs';

let long=0;
for await (const line of createInterface({input:process.stdin})) {
  const {intent,text}=JSON.parse(line);
  if(intent==='places') {
    if(interpret(text,{routed:true}).request.type!=='place')continue;
    // Keep some longer lookups without crowding out search-bar inputs.
    if(text.split(/\s+/).length>6 && long++%5)continue;
  }
  console.log(line);
}
