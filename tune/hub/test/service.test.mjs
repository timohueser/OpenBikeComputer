import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { environment } from '../src/local.mjs';
import { handle } from '../src/worker.mjs';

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

/** Uploads one image and submits it as the next round of a working unit. */
async function submit(env, unit, n, image = {}) {
    assert.equal((await call(env, 'agent', 'PUT', `/api/units/${unit}/rounds/${n}/sedlo.webp`, PIXEL)).status, 200);
    return post(env, 'agent', `${unit}/rounds`, { notes: `Round ${n} notes`, images: [{ file: 'sedlo.webp', name: 'Sedlo pass', ...image }] });
}

test('a region goes from the start to the golden shot, and its issue follows', async () => {
    const env = service(), unit = 'region/dinaric';
    assert.equal((await post(env, 'owner', `${unit}/start`)).body.unit.status, 'queued');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 1' })).body.unit.phase, 'tune');
    assert.equal((await submit(env, unit, 1, { golden: 'dinaric/sedlo', view: '?lat=43.1' })).body.unit.status, 'review');

    const marked = `data:image/webp;base64,${btoa(String.fromCharCode(...PIXEL))}`;
    const feedback = { verdict: 'changes', note: 'Too green overall.', images: { 'sedlo.webp': { pins: [{ x: 0.6, y: 0.4, text: 'Pale rock here' }], strokes: [[[1, 2], [3, 4]]], marked } } };
    assert.equal((await post(env, 'owner', `${unit}/rounds/1/feedback`, feedback)).body.unit.status, 'changes');
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 2' })).body.unit.phase, 'fix');

    const view = (await call(env, 'agent', 'GET', `/api/units/${unit}`)).body;
    assert.deepEqual(view.rounds[0].feedback.images['sedlo.webp'].pins, [{ x: 0.6, y: 0.4, text: 'Pale rock here' }]);
    const image = await call(env, 'agent', 'GET', `/img/units/${unit}/rounds/1/${view.rounds[0].feedback.images['sedlo.webp'].marked}`);
    assert.deepEqual(new Uint8Array(image.body), PIXEL);

    await submit(env, unit, 2, { golden: 'dinaric/sedlo', view: '?lat=43.1' });
    assert.equal((await post(env, 'agent', `${unit}/land`)).status, 409, 'a round that the owner has not approved does not land');
    await post(env, 'owner', `${unit}/rounds/2/feedback`, { verdict: 'approved' });
    assert.equal((await post(env, 'agent', `${unit}/claim`, { by: 'claude 3' })).body.unit.phase, 'land');
    assert.equal((await post(env, 'agent', `${unit}/land`)).body.unit.status, 'done');

    const golden = (await call(env, 'agent', 'GET', '/api/golden')).body;
    assert.equal(golden['dinaric/sedlo'].key, `units/${unit}/rounds/2/sedlo.webp`);
    assert.equal(golden['dinaric/sedlo'].view, '?lat=43.1');

    const calls = env.github.calls;
    assert.equal(calls.filter(c => c.path === '/issues').length, 1, 'one issue for the unit');
    const comments = calls.filter(c => c.path === '/issues/1/comments').map(c => c.body.body);
    assert.equal(comments.length, 5, 'two rounds, two reviews, the landing');
    assert.match(comments[1], /changes requested[\s\S]*Too green overall\.[\s\S]*Sedlo pass[\s\S]*1 drawn line[\s\S]*1\. Pale rock here/);
    assert.deepEqual(calls.filter(c => c.method === 'PUT').at(-1).body.labels, ['tune', 'group:trailview']);
    assert.equal(calls.at(-1).body.state, 'closed');
});

test('each role makes only its own moves', async () => {
    const env = service(), unit = 'region/alps';
    assert.equal((await call(env, undefined, 'GET', '/api/state')).status, 401);
    assert.equal((await call(env, 'wrong', 'GET', '/index.html')).status, 401, 'the static files need the password too');
    assert.equal((await post(env, 'agent', `${unit}/start`)).status, 403);
    await post(env, 'owner', `${unit}/start`);
    assert.equal((await post(env, 'owner', `${unit}/claim`, { by: 'me' })).status, 403);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    await submit(env, unit, 1);
    assert.equal((await post(env, 'agent', `${unit}/rounds/1/feedback`, { verdict: 'approved' })).status, 403, 'an agent does not approve its own round');
    const foreign = await call(env, 'owner', 'POST', `/api/units/${unit}/rounds/1/feedback`, { verdict: 'approved' }, { origin: 'https://other.example' });
    assert.equal(foreign.status, 403, 'another site cannot use the password of the browser');
    assert.equal((await call(env, 'owner', 'GET', '/api/state')).body.units[unit].status, 'review');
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
    const missing = await post(env, 'agent', `${unit}/rounds`, { notes: '', images: [{ file: 'sheet.webp', name: 'Sheet' }] });
    assert.deepEqual([missing.status, missing.body.error], [400, 'image sheet.webp was not uploaded']);
});

test('work goes on while GitHub fails, and the issue catches up once', async () => {
    const env = service(), unit = 'country/si';
    env.github.fail = 'GitHub answered 401';
    await post(env, 'owner', `${unit}/start`);
    await post(env, 'agent', `${unit}/claim`, { by: 'claude' });
    await post(env, 'agent', `${unit}/block`, { reason: 'No open land cover map.' });
    assert.equal((await call(env, 'owner', 'GET', '/api/state')).body.mirror_error, 'GitHub answered 401');
    env.github.fail = undefined;
    await call(env, 'owner', 'POST', '/api/mirror', {});
    await call(env, 'owner', 'POST', '/api/mirror', {});
    const state = (await call(env, 'owner', 'GET', '/api/state')).body;
    assert.equal(state.mirror_error, undefined);
    assert.equal(state.units[unit].issue, 1);
    assert.deepEqual(env.github.calls.filter(c => c.path.endsWith('/comments')).map(c => c.body.body), ['**Blocked** by claude.\n\nNo open land cover map.']);
    assert.deepEqual(env.github.calls.filter(c => c.method === 'PUT').at(-1).body.labels, ['tune', 'group:trailview', 'tune:blocked']);
});
