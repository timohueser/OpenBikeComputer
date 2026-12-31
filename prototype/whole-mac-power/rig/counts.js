const tv=trailView, d=tv.draw.bind(tv), r=tv.render.bind(tv); let drew=0, all=0; tv.draw=(...a)=>{drew++;return d(...a)}; const out={};
tv.render=t=>{all++; return r(t)};
const run=async(n,f)=>{fly(f,40); await sleep(1500); drew=all=0; await sleep(2500); out[n]=[drew,all];};
for (const f of ['fly','walk','road','meadow']) await run(f,f);
const raf=window.requestAnimationFrame; window.requestAnimationFrame=cb=>raf(()=>raf(cb)); await sleep(1500); await run('capped 30','fly'); window.requestAnimationFrame=raf;
stop(); await trailView.waitForIdle(); drew=0; await sleep(1000); out.rest=drew; delete tv.draw; delete tv.render; return JSON.stringify(out)
