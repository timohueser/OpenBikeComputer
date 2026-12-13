import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';
import { ROOT, build, species, spotsOf } from '../catalog.mjs';
import { checkCatalog } from '../hub/src/worker.mjs';
import { frames } from '../pictures.mjs';
import { viewOf } from '../shoot.mjs';

test('the catalog holds each region of the ruleset with its countries, spots, pack and outline', () => {
    const { regions, countries } = build();
    assert.doesNotThrow(() => checkCatalog({ regions, countries }), 'the hub takes the catalog');
    const ecoregions = JSON.parse(readFileSync(`${ROOT}/data/trailview/ecoregions.json`, 'utf8')).regions;
    assert.deepEqual(regions.map(r => r.id).sort(), ecoregions.map(e => e.short).sort(), 'each ecoregion of Europe has a country in scope');
    for (const region of regions) {
        assert.ok(region.outline.length && region.pack.trees.length && region.about, region.id);
        assert.ok(region.subregions.every(sub => sub.id.startsWith(`${region.id}.`) && sub.name), region.id);
        assert.ok(region.spots.every(spot => !spot.photo || spot.photo.page.startsWith('https://commons.wikimedia.org/wiki/File:')), region.id);
        for (const id of region.countries) assert.ok(countries.find(c => c.id === id).regions.includes(region.id), `${region.id} and ${id} name each other`);
    }
    // The grid of points finds the countries: the Dinaric range, from Slovenia to Albania.
    assert.deepEqual(regions.find(r => r.id === 'dinaric').countries, ['al', 'ba', 'hr', 'it', 'me', 'rs', 'si', 'xk']);
    assert.ok(!countries.some(c => c.id === 'ru'), 'a country outside the Europe region has no unit');
});

test('a species with a Latin name that draws the model of another species uses a stand-in', () => {
    const table = { 'scots-pine': {}, 'bosnian-pine': { model: 'scots-pine', latin: 'Pinus heldreichii' }, cattle: { model: 'simmental-cattle' } };
    assert.deepEqual(species(table), [{ name: 'Scots pine' }, { name: 'Bosnian pine', latin: 'Pinus heldreichii', shown_as: 'Scots pine' }, { name: 'Cattle' }]);
});

test('each spot has an id of its own and a view that never follows the calendar', () => {
    const seen = new Set();
    for (const file of readdirSync(`${ROOT}/tune/spots`)) {
        for (const spot of spotsOf(ROOT, file.slice(0, -5))) {
            assert.ok(!seen.has(spot.id), `${spot.id} is in two files`);
            seen.add(spot.id);
            assert.match(viewOf(spot), /^\?lat=-?[\d.]+&lon=-?[\d.]+&heading=-?[\d.]+&pitch=-?[\d.]+&(eye|alt)=[\d.]+&date=\d{4}-\d\d-\d\d&time=\d\d:\d\d&weather=(sunny|cloudy|rainy)$/, spot.id);
        }
    }
    assert.equal(viewOf({ lat: 1, lon: 2, heading: 3, pitch: 4, alt: 900, date: '2026-10-01', time: '09:30', weather: 'cloudy' }), '?lat=1&lon=2&heading=3&pitch=4&alt=900&date=2026-10-01&time=09:30&weather=cloudy');
});

test('a photograph and a render are cut to the narrower field of view of the two', () => {
    const near = (a, b) => Math.abs(a - b) < 1e-9;
    // A telephoto photograph, 3:2 at 30°: all of it shows, in the middle of the 60° render.
    const tele = frames(1.5, 30);
    assert.deepEqual(tele.photo, { w: 1, h: 1 });
    assert.ok(near(tele.render.h, Math.tan(Math.PI / 12) / Math.tan(Math.PI / 6)) && near(tele.render.w, tele.render.h * (1.5 / 1.6)));
    // A wide photograph, 3:2 at 90°: the render shows whole, in the middle of the photograph.
    const wide = frames(1.5, 90);
    assert.deepEqual(wide.render, { w: 1, h: 1 });
    assert.ok(near(wide.photo.h, Math.tan(Math.PI / 6)) && near(wide.photo.w, (1.6 * Math.tan(Math.PI / 6)) / 1.5));
});

test('a region branch may change the files of its region and no other', async () => {
    const { outside } = await import('../scope.mjs');
    const own = ['data/trailview/regions/alps.json', 'data/trailview/regions/alps.insubric.json', 'data/trailview/packs/alps.json', 'tune/spots/alps.json',
        'data/regions/trailview/alps/cogne.toml', 'data/regions/trailview/all.toml', 'data/trailview/ids.json'];
    const other = ['data/trailview/regions/alpsx.json', 'data/trailview/regions/world.json', 'data/trailview/packs/base.json', 'data/trailview/materials.json',
        'builder/web/src/lib/trailview/light/shade.wgsl', 'tune/spots/celtic.json', 'data/regions/trailview/celtic/spelga.toml'];
    assert.deepEqual(outside('tune/region-alps', [...own, ...other]), other);
    assert.deepEqual(outside('tune/task-model-bosnian-pine', other), [], 'only a region branch is held to its files');
});

test('a branch appends region ids and moves none', async () => {
    const { moved } = await import('../scope.mjs');
    const ids = [['alps', '*'], ['alps', 'ch'], ['world', '*']];
    assert.deepEqual(moved(ids, [...ids, ['alps.cogne', '*']]), []);
    assert.deepEqual(moved(ids, [ids[0], ['alps.cogne', '*'], ids[2]]), ['1 ["alps","ch"]'], 'an id is not reused');
    assert.deepEqual(moved(ids, [ids[0], ids[2]]), ['1 ["alps","ch"]', '2 ["world","*"]'], 'a removed id moves the ids after it');
});
