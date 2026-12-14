// The picture commands with a shoot script that stands in for TrailView: it writes one PNG of one
// colour per view. So the tests hold what `shoot` makes of the renders, with no engine.

import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import { ROOT, spotsOf } from '../../catalog.mjs';
import { RENDER, frames, studio } from '../../pictures.mjs';
import { viewOf } from '../../shoot.mjs';
import { folder, png } from '../support.mjs';

const STUB = `
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
const { values } = parseArgs({ options: Object.fromEntries(['views', 'out', 'width', 'height', 'bake', 'rules'].map(key => [key, { type: 'string' }])) });
if (JSON.parse(readFileSync(values.rules)).look !== 'live') throw new Error('missing live rules');
if (values.width !== '${RENDER.width}' || values.height !== '${RENDER.height}') throw new Error('not the size of a shot');
for (const { name, view } of JSON.parse(readFileSync(values.views, 'utf8'))) {
    if (!view.startsWith('?lat=')) throw new Error('not a view');
    if (!values.bake.endsWith('/' + name)) throw new Error('wrong scene');
    writeFileSync(values.out + '/' + name + '.png', readFileSync(process.env.STUB_RENDER));
}`;

/** A machine for the commands: a checkout with the stand-in shoot script, and a scratch folder. */
function machine() {
    const main = folder(), scratch = folder(), script = join(main, 'builder/web/tests/browser/trailview');
    mkdirSync(script, { recursive: true });
    for (const path of ['tune', 'builder/web/tests/browser/node_modules', 'builder/web/tests/browser/trailview/scene.mjs']) {
        symlinkSync(join(ROOT, path), join(main, path));
    }
    writeFileSync(join(script, 'shoot.mjs'), STUB);
    writeFileSync(join(main, 'uv'), `#!/bin/sh\necho '{"format":3,"ids":[["a","*"]],"look":"live"}'\n`, { mode: 0o755 });
    const render = colour => writeFileSync(join(main, 'render.png'), png(RENDER.width / 8, RENDER.height / 8, colour));
    const tune = async (...args) => {
        const env = { ...process.env, PATH: main + ':' + process.env.PATH, OBC_TUNE_SCRATCH: scratch, OBC_TUNE_SHOOT: '', STUB_RENDER: join(main, 'render.png') };
        try {
            return (await promisify(execFile)('node', ['--preserve-symlinks', '--preserve-symlinks-main', join(main, 'tune/cli.mjs'), ...args], { env })).stdout;
        } catch (error) {
            return error.stdout + error.stderr;
        }
    };
    return { scratch, render, tune };
}

function scene({ id, lon, lat }, region = 'a') {
    const dir = join(folder(), id);
    mkdirSync(dir);
    const bounds = [lon - 0.1, lat - 0.1, lon + 0.1, lat + 0.1];
    const files = ['terrain.mbtiles', 'rules.json', ...['trailview-features', 'ground', 'q1', 'q2', 'q3', 'q4', 'snow'].map(name => name + '.pmtiles')].map(path => {
        const bytes = path === 'rules.json' ? JSON.stringify({ format: 3, ids: [[region, '*']], look: 'baked' }) : 'x';
        writeFileSync(join(dir, path), bytes);
        return { path, size: bytes.length };
    });
    writeFileSync(join(dir, 'scene.json'), JSON.stringify({ identity: id, bounds, files }));
    return dir;
}

test('shoot rejects incompatible rules, incomplete layers and spots outside the selected scene', async () => {
    const { tune } = machine();
    const [spot, other] = spotsOf(ROOT, 'dinaric'), dir = scene(spot);
    const shoot = (path, id) => tune('shoot', 'region/dinaric', '--bake', path, '--spot', id);
    assert.match(await tune('shoot', 'region/dinaric'), /choose a scene with --bake/);
    assert.match(await shoot(scene(spot, 'b'), spot.id), /Bake the box again/);
    assert.match(await shoot(dir, spot.id + ',unknown'), /unknown spot/);
    assert.match(await shoot(dir, other.id), /outside the scene/);
    writeFileSync(join(dir, 'snow.pmtiles'), '');
    assert.match(await shoot(dir, spot.id), /truncated snow.pmtiles/);
});

test('shoot pairs the render of a spot with its photograph, each cut to the same view', async () => {
    const { scratch, render, tune } = machine();
    const spot = spotsOf(ROOT, 'dinaric').find(s => s.id === 'dinaric-sedlo');
    // The photographs are on the machine already, so the test asks nobody for them.
    const spots = spotsOf(ROOT, 'dinaric'), next = spots.find(s => s.id !== spot.id && s.photo);
    mkdirSync(join(scratch, 'photographs'));
    for (const { photo } of [spot, next]) writeFileSync(join(scratch, 'photographs', `${createHash('sha256').update(photo.url).digest('hex').slice(0, 16)}.jpg`), png(300, 200, [120, 140, 90]));
    render([90, 120, 80]);
    const output = await tune('shoot', 'region/dinaric', '--bake', scene(spot), '--spot', spot.id);
    const out = join(scratch, 'region-dinaric/shoot');
    assert.match(output, new RegExp(`1 pictures of dinaric[\\s\\S]*${out}/dinaric-sedlo.webp`));

    const [image] = JSON.parse(readFileSync(join(out, 'images.json'), 'utf8'));
    assert.deepEqual({ ...image, view: undefined }, { file: 'dinaric-sedlo.webp', name: spot.name, golden: 'dinaric/dinaric-sedlo', view: undefined,
        photo: { credit: spot.photo.credit, page: 'https://commons.wikimedia.org/wiki/File:Durmitor_Sedlo_Pass_-_1.jpg' } });
    assert.equal(image.view, viewOf(spot));

    const pictures = await studio();
    try {
        const pair = await pictures.size(readFileSync(join(out, image.file))), frame = frames(300 / 200, spot.photo.vfov);
        const widthOf = (aspect, crop) => Math.round(720 * aspect * (crop.w / crop.h));
        assert.deepEqual(pair, { width: widthOf(1.5, frame.photo) + 8 + widthOf(RENDER.width / RENDER.height, frame.render), height: 720 });
    } finally {
        await pictures.close();
    }

    assert.match(await tune('shoot', 'region/dinaric', '--bake', scene(next), '--spot', next.id), new RegExp(`The round still lacks ${spots.length - 2} of ${spots.length} spots`));
    const kept = JSON.parse(readFileSync(join(out, 'images.json'), 'utf8')).map(i => i.golden);
    assert.deepEqual(kept, spots.filter(s => s.id === spot.id || s.id === next.id).map(s => `dinaric/${s.id}`), 'the shoot of another box keeps the pictures of the first, in the order of the spots');
});
