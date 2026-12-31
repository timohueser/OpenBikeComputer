import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

test('native styles shade the downloaded DEM without web relief sources', async () => {
  for (const theme of ['light', 'dark']) {
    const url = new URL(`../../Packages/OBCKit/Sources/OBCUI/Resources/Map/${theme}.json`, import.meta.url);
    const { sources, layers } = JSON.parse(await readFile(url, 'utf8'));
    assert.equal(sources.terrain.type, 'raster-dem');
    assert.equal(sources.terrain.encoding, 'mapbox');
    assert.equal(sources.shade, undefined);
    assert.equal(sources.contours, undefined);
    const index = id => layers.findIndex(layer => layer.id === id);
    const relief = index('relief');
    assert.ok(index('land-detail') >= 0 && index('land-detail') < relief && relief < index('water'));
    assert.equal(layers[relief].type, 'hillshade');
    assert.equal(layers[relief].source, 'terrain');
  }
});
