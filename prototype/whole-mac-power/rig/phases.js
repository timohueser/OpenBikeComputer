// The picture that the canvas shows in the last frame of a drawn picture, in an even move, beside the view at rest there.
const tv = trailView, W = 1512, cap = () => { const c = new OffscreenCanvas(tv.canvas.width, tv.canvas.height); c.getContext('2d').drawImage(tv.canvas, 0, 0); return c; };
const frame = () => new Promise(requestAnimationFrame), url = async c => { const b = await c.convertToBlob({ type: 'image/jpeg', quality: .95 }); return new Promise(r => { const f = new FileReader(); f.onload = () => r(f.result); f.readAsDataURL(b); }); };
const base = { ...tv.view, date: '2026-08-15', time: '15:00' }, out = {};
for (const [name, from, by] of [
  ['turn', { mode: 'fly', height: 1130, lat: 46.8168, lon: 8.3900, heading: 60, pitch: -14 }, { heading: 1.2 }],
  ['meadow', { mode: 'walk', height: 1.6, lat: 46.8165, lon: 8.3925, heading: 60, pitch: -4 }, { lat: 5e-7, lon: -4.5e-7 }],
  ['down', { mode: 'fly', height: 1080, lat: 46.8190, lon: 8.4000, heading: 90, pitch: -45 }, { lon: 7e-6 }],
]) {
  const at = i => { const v = { ...base, ...from }; for (const k in by) v[k] += by[k] * i; return v; };
  tv.view = at(0); await tv.waitForIdle(); await sleep(200);
  const show = tv.show.bind(tv), draw = tv.draw.bind(tv); let since = 0, got, i = 0, drew = 0, all = 0; tv.draw = (...a) => { drew++; since = 0; return draw(...a); };
  const render = tv.render.bind(tv);
  while (i < 60 || !got) { tv.view = at(++i); await frame(); all++; if (++since === 3 && i > 40 && !got) { got = cap(); out[name + 'At'] = i; } if (i > 90) break; }
  delete tv.draw; tv.view = at(out[name + 'At'] ?? i); await tv.waitForIdle(); await sleep(150); tv.request(); await frame(); await frame();
  out[name] = { moving: got && await url(got), drew, all }; await tv.waitForIdle(); window.__at = tv.view; out[name].rest = await url(cap());
}
return JSON.stringify(out);
