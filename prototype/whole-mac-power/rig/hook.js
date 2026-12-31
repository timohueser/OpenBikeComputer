// Compiles changed copies of shaders beside the originals; `use('name')` swaps them at setPipeline.
(() => {
if (window.__hooked) return; window.__hooked = 1;
const code = new WeakMap(), alts = new WeakMap(), D = GPUDevice.prototype, V = window.__VAR ?? {}; window.__misses = []; window.__made = {}; window.__codes = {};
const mod = D.createShaderModule; D.createShaderModule = function (d) { const m = mod.call(this, d); code.set(m, d); window.__codes[d.label] = d.code; return m; };
const cache = new Map();
const edited = (device, m, name) => { const d = code.get(m); if (!d || !V[name]) return; const key = name + '|' + d.label + '|' + d.code.length; if (cache.has(key)) return cache.get(key);
  let c = d.code; for (const [labels, from, to] of V[name]) { if (!labels.split(',').some(l => d.label?.startsWith(l))) continue; if (!c.includes(from)) { window.__misses.push([name, d.label, from.slice(0, 50)]); continue; } c = c.split(from).join(to); }
  const out = c === d.code ? undefined : mod.call(device, { label: d.label + '~' + name, code: c }); cache.set(key, out); return out; };
const wrap = kind => { const make = D[kind + 'Async'], sync = D[kind], stages = kind.includes('Render') ? ['vertex', 'fragment'] : ['compute'];
  const all = async (device, desc, p) => { const a = {};
      if (desc.fragment && /^plan .*_vertex/.test(desc.label ?? '')) {
        const d = desc.depthStencil, plain = desc.fragment.module, pre = edited(device, plain, "pout") ?? plain, lean = edited(device, plain, 'lean') ?? plain, nodrop = edited(device, plain, 'nodrop') ?? plain;
        try { a.pre = await make.call(device, { ...desc, fragment: { ...desc.fragment, module: pre, targets: desc.fragment.targets.map(t => ({ ...t, writeMask: 0 })) } });
          a.eq = await make.call(device, { ...desc, fragment: { ...desc.fragment, module: nodrop }, depthStencil: { ...d, depthWriteEnabled: false, depthCompare: 'equal' } }); } catch (e) { window.__misses.push(['pre', String(e.message).slice(0, 300)]); }
      } for (const name in V) { const n = { ...desc }; let hit = false; for (const s of stages) if (desc[s]) { const m = edited(device, desc[s].module, name); if (m) { n[s] = { ...desc[s], module: m }; hit = true; } }
      if (hit) { try { a[name] = await make.call(device, n); (window.__made[name] ??= []).push(desc.label ?? desc.fragment?.entryPoint); } catch (e) { window.__misses.push([name, String(e.message).slice(0, 300)]); } } } alts.set(p, a); };
  D[kind + 'Async'] = async function (desc) { const p = await make.call(this, desc); window.__pending = (window.__pending ?? Promise.resolve()).then(() => all(this, desc, p)); return p; };
  D[kind] = function (desc) { const p = sync.call(this, desc); window.__pending = (window.__pending ?? Promise.resolve()).then(() => all(this, desc, p)); return p; }; };
wrap('createRenderPipeline'); wrap('createComputePipeline');
for (const E of [GPURenderPassEncoder, GPUComputePassEncoder, GPURenderBundleEncoder]) { const set = E.prototype.setPipeline; E.prototype.setPipeline = function (p) { let q; for (const v of window.__v ?? []) q ??= alts.get(p)?.[v]; set.call(this, q ?? p); }; }
window.use = (...v) => { window.__v = v; trailView.temporal?.reset?.(); trailView.request(); return v; };
})();
