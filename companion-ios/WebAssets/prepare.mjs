import { existsSync } from 'node:fs';
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises';
import ts from 'typescript';

// Use the web planner's palette, POI categories, style and search kinds in the native renderer.
const cache = new URL('node_modules/.cache/', import.meta.url);
await mkdir(cache, { recursive: true });
await cp(new URL('../../planner/search/place-kinds.json', import.meta.url), new URL('place-kinds.json', cache));
for (const name of ['poi-kinds', 'map-style']) {
  let text = await readFile(new URL(`../../builder/web/src/lib/planner/${name}.ts`, import.meta.url), 'utf8');
  text = text.replace('../../../../../planner/search/place-kinds.json', './place-kinds.json');
  text = text.replaceAll('"./poi-kinds"', '"./poi-kinds.mjs"');
  await writeFile(new URL(`${name}.mjs`, cache), ts.transpileModule(text, {
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
  }).outputText);
}
// `MapStyle` puts the addresses of the release in the place of these.
const config = { basemap: '__BASEMAP__', places: '__PLACES__.json', glyphs: '__GLYPHS__', sprites: '__SPRITES__', terrain_attribution: '__TERRAIN_ATTRIBUTION__',
  attribution: '__ATTRIBUTION__', landcover_attribution: '__LANDCOVER_ATTRIBUTION__' };
const { mapStyle, DEM_TILE, DEM_MAX_ZOOM } = await import(new URL('map-style.mjs', cache).href);
const { categoryIds, placeCategories, poiKinds } = await import(new URL('poi-kinds.mjs', cache).href);
const maps = new URL('../Packages/OBCKit/Sources/OBCUI/Resources/Map/', import.meta.url);
await mkdir(maps, { recursive: true });
await writeFile(new URL('poi-kinds.json', maps), JSON.stringify(poiKinds));
await cp(new URL('../../planner/search/query/contract.json', import.meta.url), new URL('contract.json', maps));
for (const theme of ['light', 'dark']) {
  const style = mapStyle(theme, config);
  // Native hillshade uses the same precise heights online and in downloaded maps.
  const dark = theme === 'dark';
  style.sources.terrain = { type: 'raster-dem', tileSize: DEM_TILE, encoding: 'mapbox', maxzoom: DEM_MAX_ZOOM };
  style.layers.splice(style.layers.findIndex(layer => layer.id === 'land-detail') + 1, 0, {
    id: 'relief', type: 'hillshade', source: 'terrain',
    paint: {
      'hillshade-illumination-direction': 315, 'hillshade-illumination-anchor': 'map',
      'hillshade-exaggeration': dark ? 0.31 : 0.2,
      'hillshade-shadow-color': dark ? '#0c120f' : '#657363',
      'hillshade-highlight-color': dark ? '#6c7d68' : '#fffdf5',
      'hillshade-accent-color': dark ? '#26392f' : '#99a58c',
    },
  });
  // The web planner draws its places as HTML marks; the native map draws them with this layer.
  const panel = theme === 'dark' ? '#201f17' : '#ffffff';
  const placeFilter = ['in', ['get','kind'], ['literal', Object.keys(poiKinds)]];
  const category = ['match', ['get','kind'], ...categoryIds.flatMap(id => [Object.keys(placeCategories[id].kinds), id]), ''];
  style.sources.places = { type: 'vector', url: config.places, attribution: config.attribution };
  style.layers.push({ id: 'planner-poi-icons', type: 'symbol', source: 'places', 'source-layer': 'pois', minzoom: 13, filter: placeFilter,
      layout: { 'icon-image': ['concat', 'poi-', category, `-${theme}`], 'icon-padding': 1,
        'text-field': ['step', ['zoom'], '', 14, ['coalesce', ['get','name:en'], ['get','name']]],
        'text-font': ['Noto Sans Regular'], 'text-size': 11, 'text-anchor': 'top', 'text-offset': [0, 0.9], 'text-optional': true },
      paint: { 'text-color': theme === 'dark' ? '#f2efe3' : '#1c1b14', 'text-halo-color': panel, 'text-halo-width': 1.2 } });
  // `MapStyle` adds the `networks` vector source of the release.
  const colors = theme === 'dark' ? ['#b0b8be','#a4cf67','#79b7f1','#c49de0'] : ['#626a70','#4f8b24','#2368b5','#7c519c'];
  const color = ['match', ['get', 'rank'], 1, colors[1], 2, colors[2], 3, colors[3], colors[0]];
  const before = style.layers.findIndex(layer => layer.type === 'symbol');
  style.layers.splice(before, 0, { id: 'planner-networks', type: 'line', source: 'networks',
    layout: { 'line-join': 'round' }, paint: { 'line-color': color, 'line-opacity': 0.8,
      'line-width': ['interpolate',['linear'],['zoom'],6,1.2,10,1.8,13,3.2,17,5] } },
    { id: 'planner-network-labels', type: 'symbol', source: 'networks', minzoom: 11,
      filter: ['!=', ['get','ref'], ''],
      layout: { 'symbol-placement': 'line', 'symbol-spacing': 350, 'text-field': ['get','ref'],
        'text-font': ['Noto Sans Medium'], 'text-size': 11, 'text-offset': [0,0.8] },
      paint: { 'text-color': color, 'text-halo-color': theme === 'dark' ? '#181d19' : '#ffffff', 'text-halo-width': 2 } });
  // A place is its icon alone. A place of the highlighted kind is a disc with the icon, and comes before the others.
  const lit = structuredClone(style.layers.find(layer => layer.id === 'planner-poi-icons'));
  Object.assign(lit, { id: 'planner-poi-highlight', filter: ['in', ['get','kind'], ['literal',[]]] });
  Object.assign(lit.layout, { 'icon-image': ['concat', 'lit-', category], 'text-offset': [0, 1.2] });
  // Below the zoom of the places, the app searches for those of the highlighted kind.
  style.sources['highlighted-places'] = { type: 'geojson', data: { type: 'FeatureCollection', features: [] } };
  const far = structuredClone(lit);
  Object.assign(far, { id: 'highlighted-place-icons', source: 'highlighted-places', minzoom: 0, maxzoom: 13 });
  delete far['source-layer']; delete far.filter; delete far.layout['text-field'];
  far.layout['icon-image'] = ['concat', 'lit-', ['get','category']];
  style.layers.push(lit, far);
  await writeFile(new URL(theme + '.json', maps), JSON.stringify(style));
}

// The look of the web in the app: the colours of theme.css, the icons, the colours of surfaces and grades, the pictures of the
// layers, and the two typefaces.
const look = new URL('../Packages/OBCKit/Sources/OBCUI/Resources/Look/', import.meta.url);
await mkdir(look, { recursive: true });
const assets = new URL('../../docs/assets/', import.meta.url), planner = new URL('../../builder/web/src/', import.meta.url);
const css = await readFile(new URL('theme.css', assets), 'utf8');
const colors = selector => Object.fromEntries([...css.slice(css.indexOf(selector)).split('}')[0]
  .matchAll(/--([\w-]+):\s*(#[0-9a-f]{3,6})\b/g)].map(([, name, hex]) => [name, hex.length === 4 ? hex.replace(/[0-9a-f]/g, '$&$&') : hex]));
const evaluate = async (name, text) => {
  await writeFile(new URL(name, cache), ts.transpileModule(text, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText);
  return import(new URL(name, cache).href);
};
const icon = await readFile(new URL('lib/ui/Icon.svelte', planner), 'utf8');
const { ICON_PATHS } = await evaluate('icon.mjs', icon.match(/<script[^>]*module>([\s\S]*?)<\/script>/)[1]);
const surface = await readFile(new URL('lib/planner/surface-data.ts', planner), 'utf8');
const { surfaceBarColors } = await evaluate('surface.mjs', surface.match(/export const surfaceBarColors.*/)[0]);
const grade = await readFile(new URL('lib/planner/grade-data.ts', planner), 'utf8');
const { dayColor } = await evaluate('days.mjs', await readFile(new URL('lib/planner/day-colors.ts', planner), 'utf8'));
const { gradeBands } = await evaluate('grade.mjs', grade.match(/const band = [\s\S]*?\n\];/)[0]);
await writeFile(new URL('look.json', look), JSON.stringify({
  light: colors(':root {'), dark: colors(':root[data-theme="dark"]'), icons: ICON_PATHS, surfaces: surfaceBarColors,
  grades: gradeBands.map(({ color, dark }) => [color, dark]), days: [1, 2, 3, 4].map(day => [dayColor(day), dayColor(day, 'dark')]),
  places: Object.fromEntries(categoryIds.map(id => [id, placeCategories[id].icon])),
}));
for (const face of ['next', 'mono']) {
  await cp(new URL(`fonts/atkinson-hyperlegible-${face}-latin.woff2`, assets), new URL(`${face}.woff2`, look));
}
for (const network of ['cycling', 'hiking', 'mtb']) for (const theme of ['light', 'dark'])
  await cp(new URL(`components/planner/tiles/${network}-${theme}.jpg`, planner), new URL(`${network}-${theme}.jpg`, look));

// The search and the Explore page of the web planner as one script for JavaScriptCore: each module as a CommonJS function.
const stubs = { 'settings.svelte': "exports.settings = { units: 'km' };", 'map-data': 'exports.config = {};', download: '' };
const modules = new Map();
async function bundle(url) {
  if (modules.has(url.href)) return modules.get(url.href).id;
  const module = { id: modules.size };
  modules.set(url.href, module);
  const text = await readFile(url, 'utf8');
  if (url.href.endsWith('.json')) module.code = `module.exports = ${text}`;
  else {
    module.code = ts.transpileModule(text, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true } })
      .outputText.replaceAll('import.meta.env.DEV', 'false');
    for (const [call, name] of module.code.matchAll(/require\("(.+?)"\)/g)) {
      const stub = Object.keys(stubs).find(stub => name.endsWith(`/${stub}`));
      const file = [name, `${name}.ts`].map(path => new URL(path, url)).find(path => existsSync(path));
      module.code = module.code.replaceAll(call, stub ? `stub("${stub}")` : `load(${await bundle(file)})`);
    }
  }
  return module.id;
}
const parts = [];
for (const name of ['search', 'explore']) parts.push(`${name}: () => load(${await bundle(new URL(`${name}.ts`, import.meta.url))})`);
const functions = list => list.map(([key, code]) => `${JSON.stringify(key)}: (module, exports) => {${code}\n}`).join(',\n');
// JavaScriptCore has no URLSearchParams. The text of a search needs only its `get`.
await writeFile(new URL('rules.js', maps), `globalThis.URLSearchParams ??= class {
  constructor(text) { this.pairs = new Map(text.split('&').map(pair => pair.split('='))); }
  get(key) { return this.pairs.get(key) ?? null; }
};
globalThis.WebRules = (() => {
const files = {${functions([...modules.values()].map(({ id, code }) => [id, code]))}}, stubs = {${functions(Object.entries(stubs))}}, done = {};
const run = (key, body) => { if (!done[key]) { done[key] = { exports: {} }; body(done[key], done[key].exports); } return done[key].exports; };
const load = id => run(id, files[id]), stub = name => run(name, stubs[name]);
return { ${parts.join(', ')} };
})();
`);
