import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { environment } from '../src/local.mjs';
import { handle, mirror } from '../src/worker.mjs';

const ORIGIN = 'https://tune.test';
const service = () => environment(mkdtempSync(join(tmpdir(), 'tune-hub-')));
const PIXEL = Uint8Array.from(atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA=='), c => c.charCodeAt(0));

/** One request as `role`; the answer's status and JSON. */
async function call(env, role, method, path, body, headers = {}) {
    const request = new Request(ORIGIN + path, {
        method, headers: { ...(role ? { authorization: `Basic ${btoa(`x:${role}`)}` } : {}), ...headers },
        body: body === undefined ? undefined : body instanceof Uint8Array ? body : JSON.stringify(body),
    });
    const response = await handle(request, env);
    return { status: response.status, body: response.headers.get('content-type')?.includes('json') ? await response.json() : await response.arrayBuffer() };
}
const post = (env, role, path, body = {}) => call(env, role, 'POST', `/api/units/${path}`, body);

/** Uploads one image and submits it as the next round of a unit that `by` works on. */
async function submit(env, unit, n, by, image = {}) {
    assert.equal((await call(env, 'agent', 'PUT', `/api/units/${unit}/rounds/${n}/sedlo.webp`, PIXEL)).status, 200);
    return post(env, 'agent', `${unit}/rounds`, { by, notes: `Round ${n} notes`, images: [{ file: 'sedlo.webp', name: 'Sedlo pass', ...image }] });
}

test('a region goes from the start to the golden shot, and its issue follows', async () => {
    const env = service(), unit = 'region/dinaric';
    assert.equal((await post(env, 'owner', `${unit}/start`)).body.unit.status, 'queued');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 1' })).body.unit.phase, 'tune');
    assert.equal((await submit(env, unit, 1, 'claude 1', { golden: 'dinaric/sedlo', view: '?lat=43.1' })).body.unit.status, 'review');

    const marked = `data:image/webp;base64,${btoa(String.fromCharCode(...PIXEL))}`;
    const feedback = { verdict: 'changes', note: 'Too green overall.', images: { 'sedlo.webp': { pins: [{ x: 0.6, y: 0.4, text: 'Pale rock here' }], strokes: [[[1, 2], [3, 4]]], marked } } };
    assert.equal((await post(env, 'owner', `${unit}/rounds/1/feedback`, feedback)).body.unit.status, 'changes');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 2' })).body.unit.phase, 'fix');

    const view = (await call(env, 'agent', 'GET', `/api/units/${unit}`)).body;
    assert.deepEqual(view.rounds[0].feedback.images['sedlo.webp'].pins, [{ x: 0.6, y: 0.4, text: 'Pale rock here' }]);
    const image = await call(env, 'agent', 'GET', `/img/units/${unit}/rounds/1/${view.rounds[0].feedback.images['sedlo.webp'].marked}`);
    assert.deepEqual(new Uint8Array(image.body), PIXEL);

    await submit(env, unit, 2, 'claude 2', { golden: 'dinaric/sedlo', view: '?lat=43.1' });
    assert.equal((await post(env, 'agent', `${unit}/land`, { by: 'claude 2' })).status, 409, 'a round that the owner has not approved does not land');
    await post(env, 'owner', `${unit}/rounds/2/feedback`, { verdict: 'approved' });
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 3' })).body.unit.phase, 'land');
    assert.equal((await post(env, 'agent', `${unit}/land`, { by: 'claude 3' })).body.unit.status, 'done');

    const golden = (await call(env, 'agent', 'GET', '/api/golden')).body;
    assert.equal(golden['dinaric/sedlo'].key, `units/${unit}/rounds/2/sedlo.webp`);
    assert.equal(golden['dinaric/sedlo'].view, '?lat=43.1');

    const calls = env.github.calls;
    assert.equal(calls.filter(c => c.path === '/issues').length, 1, 'one issue for the unit');
    const comments = calls.filter(c => c.path === '/issues/1/comments').map(c => c.body.body);
    assert.equal(comments.length, 5, 'two rounds, two reviews, the landing');
    assert.match(comments[1], /changes requested[\s\S]*Too green overall\.[\s\S]*Sedlo pass[\s\S]*1 drawn line[\s\S]*1\. Pale rock here/);
    assert.deepEqual(calls.filter(c => c.method === 'PUT').at(-1).body.labels, ['tune', 'group:trailview', 'model:claude']);
    assert.equal(calls.at(-1).body.state, 'closed');
});

test('each role makes only its own moves', async () => {
    const env = service(), unit = 'region/alps';
    assert.equal((await call(env, undefined, 'GET', '/api/state')).status, 401);
    assert.equal((await call(env, 'wrong', 'GET', '/index.html')).status, 401, 'the static files need the password too');
    assert.equal((await post(env, 'agent', `${unit}/start`)).status, 403);
    assert.equal((await post(env, 'agent', 'region/balkan/open', { by: 'claude', title: 'Balkan' })).status, 403, 'an agent starts no region');
    await post(env, 'owner', `${unit}/start`);
    const before = (await call(env, 'owner', 'GET', '/api/state')).body.units[unit].updated;
    assert.equal((await post(env, 'agent', `${unit}/model`, { model: 'astra-high' })).status, 403, 'only the owner picks the session');
    await post(env, 'owner', `${unit}/model`, { model: 'astra-high' });
    const queued = (await call(env, 'owner', 'GET', '/api/state')).body.units[unit];
    assert.deepEqual([queued.model, queued.updated], ['astra-high', before], 'a waiting unit takes another session and keeps its place');
    assert.equal((await post(env, 'owner', `${unit}/claim`, { by: 'me' })).status, 403);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    await submit(env, unit, 1, 'claude');
    assert.equal((await post(env, 'agent', `${unit}/rounds/1/feedback`, { by: 'claude', verdict: 'approved' })).status, 409, 'an agent does not approve the round of a region');
    const foreign = await call(env, 'owner', 'POST', `/api/units/${unit}/rounds/1/feedback`, { verdict: 'approved' }, { origin: 'https://other.example' });
    assert.equal(foreign.status, 403, 'another site cannot use the password of the browser');
    assert.equal((await call(env, 'owner', 'GET', '/api/state')).body.units[unit].status, 'review');
    await post(env, 'owner', `${unit}/rounds/1/feedback`, { verdict: 'changes', note: 'Too green.' });
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    const own = await post(env, 'agent', `${unit}/rounds/1/feedback`, { by: 'claude', verdict: 'approved' });
    assert.deepEqual([own.status, own.body.error], [409, 'cannot give a verdict: this session does not check a round'], 'nor does the session that fixes it');
});

test('an agent cannot put markup into the hub page through the catalog', async () => {
    const env = service(), catalog = region => ({ regions: [region], countries: [{ id: 'ch', name: 'Switzerland', regions: ['alps'] }] });
    const alps = { id: 'alps', name: 'Alps', countries: ['ch'], km2: 190000, spots: [], outline: [[[7, 46], [8, 46], [8, 47]]], pack: { trees: [], ground: [], herds: [], styles: [] } };
    assert.equal((await call(env, 'agent', 'PUT', '/api/catalog', catalog(alps))).status, 200);
    for (const bad of [{ id: 'x" data-start="region/alps' }, { km2: '<img src=x onerror="approve()">' }, { countries: ['<img src=x>'] }, { outline: [[['1"', 2]]] }]) {
        assert.equal((await call(env, 'agent', 'PUT', '/api/catalog', catalog({ ...alps, ...bad }))).status, 400, JSON.stringify(bad));
    }
});

test('a round and a review take their own paths, and only the session that holds a unit moves it', async () => {
    const env = service(), unit = 'region/pannonian';
    await post(env, 'owner', `${unit}/start`);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    assert.equal((await post(env, 'agent', `${unit}/submit`, { by: 'claude' })).status, 404, 'no round without its images');
    assert.equal((await post(env, 'agent', `${unit}/block`, { by: 'a stale session', reason: 'Gone.' })).status, 409);
    assert.equal((await submit(env, unit, 1, 'a stale session')).status, 409);
    await submit(env, unit, 1, 'claude');
    assert.equal((await post(env, 'owner', `${unit}/feedback`, { verdict: 'approved' })).status, 404, 'no verdict without its round');
    assert.equal((await call(env, 'owner', 'GET', '/api/state')).body.units[unit].status, 'review');
});

test('Claude checks the round of a country: it lands, goes back with notes, or goes to the owner with a question', async () => {
    const env = service(), unit = 'country/es', notes = { by: 'astra', notes: 'SIGPAC, CC BY 4.0.', images: [] };
    const started = (await post(env, 'owner', `${unit}/start`)).body.unit;
    assert.equal(started.model, 'astra-high', 'Codex searches the sources of a country unless the owner names a session');
    await post(env, 'agent', `${unit}/claim`, { by: 'astra' });
    assert.equal((await post(env, 'agent', `${unit}/rounds`, notes)).body.unit.status, 'check');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'astra' })).status, 409, 'the session that wrote a round does not check it');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude', from: 'approved' })).status, 409, 'a claim names the status that its session was chosen for');

    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude', from: 'check' })).body.unit.phase, 'check');
    assert.equal((await post(env, 'agent', `${unit}/rounds`, { ...notes, by: 'claude' })).status, 409, 'a check ends with a verdict, not with a round');
    assert.equal((await post(env, 'agent', `${unit}/rounds/1/feedback`, { by: 'claude', verdict: 'changes', note: 'The licence page names no commercial use.' })).body.unit.status, 'changes');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'astra' })).body.unit.phase, 'fix');
    const view = (await call(env, 'agent', 'GET', `/api/units/${unit}`)).body;
    assert.deepEqual([view.rounds[0].feedback.by, view.rounds[0].feedback.note], ['claude', 'The licence page names no commercial use.'], 'the next session reads the notes of the check');

    await post(env, 'agent', `${unit}/rounds`, notes);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    const asked = (await post(env, 'agent', `${unit}/rounds/2/feedback`, { by: 'claude', verdict: 'owner', note: 'Two geology maps fit; which scale?' })).body.unit;
    assert.deepEqual([asked.status, asked.reason], ['review', 'Two geology maps fit; which scale?']);
    const decided = (await post(env, 'owner', `${unit}/rounds/2/feedback`, { verdict: 'approved', note: 'The 1:50 000 one.' })).body.unit;
    assert.deepEqual([decided.status, decided.reason], ['approved', undefined]);

    await post(env, 'agent', `${unit}/claim`, { by: 'astra' });
    await post(env, 'agent', `${unit}/land`, { by: 'astra' });
    const again = (await post(env, 'owner', `${unit}/start`, { model: 'claude', brief: 'Find a geology map that allows commercial use.' })).body.unit;
    assert.deepEqual([again.status, again.model, again.brief], ['queued', 'claude', 'Find a geology map that allows commercial use.'], 'a country starts again for a gap that a region found');
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    await post(env, 'agent', `${unit}/block`, { by: 'claude', reason: 'The server is down.' });
    assert.deepEqual([(await post(env, 'owner', `${unit}/start`)).body.unit.model, (await call(env, 'owner', 'GET', '/api/state')).body.units[unit].brief], ['claude', 'Find a geology map that allows commercial use.'], 'a plain start keeps the session and the brief');
});

test('of two sessions that claim one unit, one wins', async () => {
    const env = service(), unit = 'region/taiga';
    await post(env, 'owner', `${unit}/start`);
    const answers = await Promise.all([post(env, 'agent', `${unit}/claim`, { by: 'a' }), post(env, 'agent', `${unit}/claim`, { by: 'b' })]);
    assert.deepEqual(answers.map(a => a.status).sort(), [200, 409]);
});

test('a session that ends early goes back to the queue, and the third time blocks the unit', async () => {
    const env = service(), unit = 'region/celtic';
    await post(env, 'owner', `${unit}/start`);
    for (const expected of ['queued', 'queued', 'blocked']) {
        await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
        assert.equal((await post(env, 'agent', `${unit}/requeue`, { log: 'usage limit reached' })).body.unit.status, expected);
    }
    assert.match((await call(env, 'owner', 'GET', '/api/state')).body.units[unit].reason, /usage limit reached/);
    const again = (await post(env, 'owner', `${unit}/start`)).body.unit;
    assert.deepEqual([again.status, again.attempts], ['queued', 0]);
});

test('a round holds only images that were uploaded for it', async () => {
    const env = service(), unit = 'task/model-bosnian-pine';
    assert.equal((await call(env, 'agent', 'PUT', `/api/units/${unit}/rounds/1/sheet.webp`, PIXEL)).status, 409, 'no upload before the unit works');
    assert.equal((await post(env, 'agent', `${unit}/open`, { by: 'claude', title: 'Model: Bosnian pine' })).body.unit.status, 'working');
    assert.equal((await call(env, 'agent', 'PUT', `/api/units/${unit}/rounds/2/sheet.webp`, PIXEL)).status, 409, 'only the next round');
    assert.equal((await call(env, 'agent', 'PUT', `/api/units/${unit}/rounds/1/..%2Fstate.json`, PIXEL)).status, 400);
    const missing = await post(env, 'agent', `${unit}/rounds`, { by: 'claude', notes: '', images: [{ file: 'sheet.webp', name: 'Sheet' }] });
    assert.deepEqual([missing.status, missing.body.error], [400, 'image sheet.webp was not uploaded']);
});

test('work goes on while GitHub fails, and the issue catches up once', async () => {
    const env = service(), unit = 'country/si';
    env.github.fail = 'GitHub answered 401';
    await post(env, 'owner', `${unit}/start`);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    await post(env, 'agent', `${unit}/block`, { by: 'claude', reason: 'No open land cover map.' });
    assert.equal((await call(env, 'owner', 'GET', '/api/state')).body.mirror_error, 'GitHub answered 401');
    env.github.fail = undefined;
    // Two copies at once: one holds the lease, the other skips.
    await Promise.all([mirror(env, ORIGIN), mirror(env, ORIGIN)]);
    await call(env, 'owner', 'POST', '/api/mirror', {});
    const state = (await call(env, 'owner', 'GET', '/api/state')).body;
    assert.deepEqual([state.mirror_error, state.mirror_lease], [undefined, undefined]);
    assert.equal(state.units[unit].issue, 1);
    assert.deepEqual(env.github.calls.filter(c => c.path.endsWith('/comments')).map(c => c.body.body), ['**Blocked** by claude.\n\nNo open land cover map.']);
    assert.deepEqual(env.github.calls.filter(c => c.method === 'PUT').at(-1).body.labels, ['tune', 'group:trailview', 'tune:blocked', 'model:astra-high']);
});
