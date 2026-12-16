import { cp, mkdir, rm, readFile, writeFile } from 'node:fs/promises';
import ts from 'typescript';

const source = new URL('node_modules/cesium/', import.meta.url);
const destination = new URL('../Packages/OBCKit/Sources/OBCUI/Resources/Replay/cesium/', import.meta.url);
await rm(destination, { recursive: true, force: true });
await mkdir(destination, { recursive: true });
await cp(new URL('Build/Cesium/', source), destination, { recursive: true });
for (const name of ['LICENSE.md', 'ThirdParty.json']) {
  await cp(new URL(name, source), new URL(name, destination));
}

// Use the web planner's palette, POI categories, style and search kinds in the native renderer.
const cache = new URL('node_modules/.cache/', import.meta.url);
await mkdir(cache, { recursive: true });
await cp(new URL('../../builder/web/src/lib/planner/poi-kinds.json', import.meta.url), new URL('poi-kinds.json', cache));
await cp(new URL('../../planner/search/place-kinds.json', import.meta.url), new URL('place-kinds.json', cache));
for (const name of ['poi-kinds', 'map-style']) {
  let text = await readFile(new URL(`../../builder/web/src/lib/planner/${name}.ts`, import.meta.url), 'utf8');
  text = text.replace('../../../../../planner/search/place-kinds.json', './place-kinds.json');
  text = text.replaceAll('"./poi-kinds"', '"./poi-kinds.mjs"');
  await writeFile(new URL(`${name}.mjs`, cache), ts.transpileModule(text, {
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
  }).outputText);
}
// OBCNativeMapView replaces these placeholders and sets the terrain bounds of the release.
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
  // The web planner draws its places as HTML marks; the native map draws them with these two layers.
  const panel = theme === 'dark' ? '#201f17' : '#ffffff';
  const placeFilter = ['in', ['get','kind'], ['literal', Object.keys(poiKinds)]];
  const category = ['match', ['get','kind'], ...categoryIds.flatMap(id => [Object.keys(placeCategories[id].kinds), id]), ''];
  style.sources.places = { type: 'vector', url: config.places, attribution: config.attribution };
  style.layers.push({ id: 'planner-pois', type: 'circle', source: 'places', 'source-layer': 'pois', minzoom: 12, maxzoom: 13, filter: placeFilter,
    paint: { 'circle-radius': 3.5, 'circle-color': panel, 'circle-stroke-color': theme === 'dark' ? '#aaa383' : '#676443', 'circle-stroke-width': 1.5 } },
    { id: 'planner-poi-icons', type: 'symbol', source: 'places', 'source-layer': 'pois', minzoom: 13, filter: placeFilter,
      layout: { 'icon-image': ['concat', 'poi-', category, `-${theme}`], 'icon-padding': 1,
        'text-field': ['step', ['zoom'], '', 14, ['coalesce', ['get','name:en'], ['get','name']]],
        'text-font': ['Noto Sans Regular'], 'text-size': 11, 'text-anchor': 'top', 'text-offset': [0, 0.9], 'text-optional': true },
      paint: { 'text-color': theme === 'dark' ? '#f2efe3' : '#1c1b14', 'text-halo-color': panel, 'text-halo-width': 1.2 } });
  // OBCNativeMapView adds the release's `networks` vector source.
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
  style.layers.push({ id: 'planner-poi-highlight', type: 'circle', source: 'places', 'source-layer': 'pois', minzoom: 13,
    filter: ['in', ['get','kind'], ['literal',[]]],
    paint: { 'circle-radius': 19, 'circle-color': 'transparent', 'circle-stroke-color': '#e1ac42', 'circle-stroke-width': 3 } });
  style.sources['highlighted-places'] = { type: 'geojson', data: { type: 'FeatureCollection', features: [] } };
  style.layers.push({ id: 'highlighted-place-ring', type: 'circle', source: 'highlighted-places', maxzoom: 13,
    paint: { 'circle-radius': 19, 'circle-color': 'transparent', 'circle-stroke-color': '#e1ac42', 'circle-stroke-width': 3 } });
  const icons = structuredClone(style.layers.find(layer => layer.id === 'planner-poi-icons'));
  Object.assign(icons, { id: 'highlighted-place-icons', source: 'highlighted-places', minzoom: 0, maxzoom: 13 });
  delete icons['source-layer']; delete icons.filter;
  icons.layout['icon-allow-overlap'] = true;
  icons.layout['icon-ignore-placement'] = true;
  icons.layout['icon-image'] = ['concat', 'poi-', ['get','category'], `-${theme}`];
  style.layers.push(icons);
  await writeFile(new URL(theme + '.json', maps), JSON.stringify(style));
}
