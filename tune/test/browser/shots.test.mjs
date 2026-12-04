// The picture commands with a shoot script that stands in for TrailView: it writes one PNG of one
// colour per view. So the tests hold what `shoot` and `regress` make of the renders, with no engine.

import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import { ROOT, spotsOf } from '../../catalog.mjs';
import { RENDER, frames, studio } from '../../pictures.mjs';
import { folder, png, service } from '../support.mjs';

const CLI = new URL('../../cli.mjs', import.meta.url).pathname;
const STUB = `
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
const { values } = parseArgs({ options: { views: { type: 'string' }, out: { type: 'string' }, width: { type: 'string' }, height: { type: 'string' } } });
if (values.width !== '${RENDER.width}' || values.height !== '${RENDER.height}') throw new Error('not the size of a shot');
for (const { name, view } of JSON.parse(readFileSync(values.views, 'utf8'))) {
    if (!view.startsWith('?lat=')) throw new Error('not a view');
    writeFileSync(values.out + '/' + name + '.png', readFileSync(process.env.STUB_RENDER));
}`;

/** A machine for the commands: a checkout with the stand-in shoot script, and a scratch folder. */
function machine(hub) {
    const main = folder(), scratch = folder(), script = join(main, 'builder/web/tests/browser/trailview');
    mkdirSync(script, { recursive: true });
    writeFileSync(join(script, 'shoot.mjs'), STUB);
    const render = colour => writeFileSync(join(main, 'render.png'), png(RENDER.width / 8, RENDER.height / 8, colour));
    const tune = async (...args) => {
        const env = { ...process.env, OBC_TUNE_HUB: hub?.origin, OBC_TUNE_TOKEN: 'agent', OBC_TUNE_MAIN: main, OBC_TUNE_SCRATCH: scratch, OBC_TUNE_SHOOT: '', STUB_RENDER: join(main, 'render.png') };
        delete env.OBC_TUNE_GROUND;
        try {
            return (await promisify(execFile)('node', [CLI, ...args], { env })).stdout;
        } catch (error) {
            return error.stdout + error.stderr;
        }
    };
    return { scratch, render, tune };
}

test('shoot pairs the render of a spot with its photograph, each cut to the same view', async () => {
    const { scratch, render, tune } = machine();
    const spot = spotsOf(ROOT, 'dinaric').find(s => s.id === 'dinaric-sedlo');
    // The photographs are on the machine already, so the test asks nobody for them.
    const spots = spotsOf(ROOT, 'dinaric'), next = spots.find(s => s.id !== spot.id && s.photo);
    mkdirSync(join(scratch, 'photographs'));
    for (const { photo } of [spot, next]) writeFileSync(join(scratch, 'photographs', `${createHash('sha256').update(photo.url).digest('hex').slice(0, 16)}.jpg`), png(300, 200, [120, 140, 90]));
    render([90, 120, 80]);
    const output = await tune('shoot', 'region/dinaric', '--spot', 'dinaric-sedlo');
    const out = join(scratch, 'region-dinaric/shoot');
    assert.match(output, new RegExp(`1 pictures of dinaric[\\s\\S]*${out}/dinaric-sedlo.webp`));

    const [image] = JSON.parse(readFileSync(join(out, 'images.json'), 'utf8'));
    assert.deepEqual({ ...image, view: undefined }, { file: 'dinaric-sedlo.webp', render: 'dinaric-sedlo.render.webp', name: spot.name, golden: 'dinaric/dinaric-sedlo', view: undefined,
        photo: { credit: spot.photo.credit, page: 'https://commons.wikimedia.org/wiki/File:Durmitor_Sedlo_Pass_-_1.jpg' } });
    assert.match(image.view, /^\?lat=43\.\d+&lon=19\.\d+&heading=[\d.]+&pitch=-?[\d.]+&eye=1\.6&date=2026-07-15&time=14:00&weather=sunny$/);

    const pictures = await studio();
    try {
        const pair = await pictures.size(readFileSync(join(out, image.file))), frame = frames(300 / 200, spot.photo.vfov);
        const widthOf = (aspect, crop) => Math.round(720 * aspect * (crop.w / crop.h));
        assert.deepEqual(pair, { width: widthOf(1.5, frame.photo) + 8 + widthOf(RENDER.width / RENDER.height, frame.render), height: 720 });
        assert.deepEqual(await pictures.size(readFileSync(join(out, image.render))), { width: RENDER.width / 8, height: RENDER.height / 8 }, 'the golden shot is the whole render');
    } finally {
        await pictures.close();
    }

    assert.match(await tune('shoot', 'region/dinaric', '--spot', next.id), new RegExp(`The round still lacks ${spots.length - 2} of ${spots.length} spots`));
    const kept = JSON.parse(readFileSync(join(out, 'images.json'), 'utf8')).map(i => i.golden);
    assert.deepEqual(kept, spots.filter(s => s.id === spot.id || s.id === next.id).map(s => `dinaric/${s.id}`), 'the shoot of another box keeps the pictures of the first, in the order of the spots');
});

test('a golden shot that moved becomes a task for the owner, and its approval the new shot', async () => {
    const hub = await service(), { render, tune } = machine(hub);
    try {
        const region = 'region/dinaric', shot = { file: 'sedlo.webp', render: 'sedlo.render.webp', name: 'Sedlo pass', golden: 'dinaric/sedlo', view: '?lat=43.1&lon=19' };
        await hub.owner('POST', `/api/units/${region}/start`, {});
        await hub.agent('POST', `/api/units/${region}/claim`, { by: 'claude' });
        for (const file of [shot.file, shot.render]) await hub.agent('PUT', `/api/units/${region}/rounds/1/${file}`, new Uint8Array(png(240, 150, [200, 30, 30])));
        await hub.agent('POST', `/api/units/${region}/rounds`, { by: 'claude', notes: 'First pass.', images: [shot] });
        await hub.owner('POST', `/api/units/${region}/rounds/1/feedback`, { verdict: 'approved' });
        await hub.agent('POST', `/api/units/${region}/claim`, { by: 'claude' });
        await hub.agent('POST', `/api/units/${region}/land`, { by: 'claude' });

        render([200, 30, 30]);
        assert.match(await tune('regress', '--submit'), /0\.00 %  dinaric\/sedlo\n0 of 1 golden shots moved\./);
        render([30, 30, 200]);
        const output = await tune('regress', '--submit');
        assert.match(output, /100\.00 %  dinaric\/sedlo  moved\n1 of 1 golden shots moved\./);
        const task = /#\/(task\/golden-shots-at-[0-9a-f]+)\/round\/1/.exec(output)[1];
        const { unit, rounds } = await hub.owner('GET', `/api/units/${task}`);
        assert.equal(unit.status, 'review');
        assert.deepEqual(rounds[0].images.map(i => [i.golden, i.view]), [['dinaric/sedlo', '?lat=43.1&lon=19']]);

        await hub.owner('POST', `/api/units/${task}/rounds/1/feedback`, { verdict: 'approved' });
        await hub.agent('POST', `/api/units/${task}/claim`, { by: 'claude' });
        await hub.agent('POST', `/api/units/${task}/land`, { by: 'claude' });
        assert.equal((await hub.agent('GET', '/api/golden'))['dinaric/sedlo'].key, `units/${task}/rounds/1/dinaric--sedlo.render.webp`);
        assert.match(await tune('regress'), /0 of 1 golden shots moved\./);
    } finally {
        await hub.close();
    }
});
