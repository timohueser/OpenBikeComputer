import {subscribe} from 'node:diagnostics_channel';
import {setTimeout as wait} from 'node:timers/promises';

// Preload only in a local follower. Delay after receipt so cancellation leaves real work.
let active=0;
subscribe('http.server.request.start',({request,response})=>{
  const id=Number(request.headers['x-replay-id']);
  if(!id || !request.url.endsWith('/query'))return;
  const elapsed=()=>Date.now()-Number(request.headers['x-replay-sent']);
  console.error('admitted',id,elapsed(),++active);
  if(request.headers['x-replay-slow']==='1') {
    const body=request[Symbol.asyncIterator]();
    request[Symbol.asyncIterator]=async function*(){
      yield* body;
      await wait(450);
    };
  }
  response.once('finish',()=>console.error('done',id,elapsed(),--active));
});
