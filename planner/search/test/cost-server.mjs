import {subscribe} from 'node:diagnostics_channel';

// One message per completed query. Only the serial replay pairs these with client times.
subscribe('http.server.request.start',({request,response}) => {
  if (!request.url.endsWith('/query')) return;
  const start = performance.now();
  response.once('finish',()=>process.send(performance.now()-start));
});
await import('../server.mjs');
