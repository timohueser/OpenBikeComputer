import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { promisify } from 'node:util';
import { dispatcher, lastStep } from '../dispatch.mjs';
import { PIXEL, folder, service } from './support.mjs';

const CLI = new URL('../cli.mjs', import.meta.url).pathname;

/** `obc tune ARGS` as a session named `by`; the output, or the message of a refusal. */
async function tune(hub, by, ...args) {
    const env = { ...process.env, OBC_TUNE_HUB: hub.origin, OBC_TUNE_TOKEN: 'agent', OBC_TUNE_BY: by, OBC_TUNE_SCRATCH: hub.scratch };
    try {
        return (await promisify(execFile)('node', [CLI, ...args], { env })).stdout;
    } catch (error) {
        return error.stderr;
    }
}

test('a session takes a unit from the brief to the review, and a fresh one reads the owner\'s notes', async () => {
    const hub = { ...(await service()), scratch: folder() };
    try {
        const unit = 'task/model-bosnian-pine', images = folder(), notes = join(images, 'notes.md');
        assert.match(await tune(hub, 'one', 'brief', unit), /has not started\. The owner starts a unit on the hub/);
        await hub.owner('POST', `/api/units/${unit}/start`, { title: 'Model: Bosnian pine', brief: 'Build the model and show its sheet.' });
        assert.equal(await tune(hub, 'one', 'next'), `${unit} tune\n`);
        const brief = await tune(hub, 'one', 'brief', unit);
        assert.match(brief, /Phase: tune[\s\S]*Build the model and show its sheet\.[\s\S]*Make round 1/);
        assert.match(await tune(hub, 'two', 'brief', unit), /is with "one"[\s\S]*--take/);

        writeFileSync(join(images, 'sheet.webp'), PIXEL);
        writeFileSync(notes, 'The sheet, three tiers.\n');
        assert.match(await tune(hub, 'one', 'submit', unit, '--notes', notes, '--images', images), /Round 1 of task\/model-bosnian-pine waits for the owner/);

        const marked = `data:image/webp;base64,${Buffer.from(PIXEL).toString('base64')}`;
        await hub.owner('POST', `/api/units/${unit}/rounds/1/feedback`, { verdict: 'changes', note: 'Too dark.', images: { 'sheet.webp': { pins: [{ x: 0.25, y: 0.5, text: 'Crown too round' }], strokes: [], marked } } });
        const fix = await tune(hub, 'three', 'brief', unit);
        assert.match(fix, /Phase: fix[\s\S]*Too dark\.[\s\S]*## sheet[\s\S]*1\. at 25 % from the left, 50 % from the top: Crown too round/);
        const path = /Look at the marked picture: (.+)/.exec(fix)[1];
        assert.deepEqual(new Uint8Array(readFileSync(path)), PIXEL);
        assert.match(await tune(hub, 'three', 'land', unit), /cannot land: the owner has not approved the last round/);

        assert.match(await tune(hub, 'three', 'submit', unit, '--notes', notes, '--images', images), /Round 2 of task\/model-bosnian-pine waits for the owner/);
        await hub.owner('POST', `/api/units/${unit}/rounds/2/feedback`, { verdict: 'approved', note: 'Land it with the second row.', images: {} });
        assert.match(await tune(hub, 'three', 'brief', unit), /Phase: land[\s\S]*approved round 2[\s\S]*The owner wrote with the approval:\nLand it with the second row\./);
    } finally {
        await hub.close();
    }
});

test('a session checks the round of a country and sends it on to land', async () => {
    const hub = { ...(await service()), scratch: folder() };
    try {
        const unit = 'country/ch', notes = join(folder(), 'notes.md');
        writeFileSync(notes, 'swissTLM3D: open, no conditions.\n');
        await hub.owner('POST', `/api/units/${unit}/start`, {});
        await tune(hub, 'astra', 'brief', unit);
        assert.match(await tune(hub, 'astra', 'submit', unit, '--notes', notes), /Round 1 of country\/ch waits for its check/);
        const brief = await tune(hub, 'claude', 'brief', unit);
        assert.match(brief, /Phase: check[\s\S]*Check round 1, written by astra: .+notes\.md[\s\S]*obc tune verdict country\/ch/);
        assert.equal(readFileSync(/written by astra: (.+)/.exec(brief)[1], 'utf8'), 'swissTLM3D: open, no conditions.');
        assert.match(await tune(hub, 'claude', 'verdict', unit, 'changes'), /--notes FILE/);
        assert.match(await tune(hub, 'claude', 'verdict', unit, 'approved'), /Round 1 of country\/ch: approved/);
        assert.match(await tune(hub, 'astra', 'brief', unit), /Phase: land[\s\S]*The check approved round 1/);
    } finally {
        await hub.close();
    }
});

test('the dispatcher fills its slots, and rests after a session that ends without a result', async () => {
    const hub = await service();
    process.env.OBC_TUNE_HUB = hub.origin;
    process.env.OBC_TUNE_TOKEN = 'agent';
    try {
        await hub.owner('POST', '/api/units/region/alps/start', {});
        await hub.owner('POST', '/api/units/region/taiga/start', { model: 'astra-high' });
        // A session that blocks its unit did its work; one that only ends did not.
        const works = ['node', '-e', `fetch('${hub.origin}/api/units/{unit}/block', { method: 'POST', headers: { authorization: 'Basic ${btoa('x:agent')}' }, body: JSON.stringify({ by: process.env.OBC_TUNE_BY, reason: '{prompt}' }) })`];
        let clock = 0;
        const dirs = [];
        const { tick, running } = dispatcher({ slots: 2, agents: { claude: { run: ['node', '-e', '0'] }, 'astra-high': { run: works } }, now: () => clock, worktree: unit => (dirs.push(unit), folder()) });
        /** One round of the dispatcher at `minutes`, then the end of each session that it started. */
        const round = async minutes => {
            clock = minutes * 60_000;
            await tick();
            const started = [...running.keys()];
            await Promise.all([...running.values()].map(session => session.ended));
            await new Promise(resolve => setTimeout(resolve, 0));
            return started;
        };
        const units = async () => (await hub.owner('GET', '/api/state')).units;

        assert.deepEqual(await round(0), ['region/alps', 'region/taiga'], 'the oldest units first, one per slot');
        assert.deepEqual(dirs, ['region/alps', 'region/taiga']);
        const reported = (await hub.owner('GET', '/api/state')).dispatcher;
        assert.equal(reported.busy, 2);
        assert.deepEqual(Object.keys(reported.sessions).sort(), ['region/alps', 'region/taiga'], 'the hub shows each running session');

        assert.deepEqual(await round(1), [], 'a session ended early: no session starts for five minutes');
        const taiga = (await units())['region/taiga'];
        assert.deepEqual([taiga.status, taiga.reason], ['blocked', 'Work on tune unit region/taiga with the tune skill. Use the scene directory from the brief for any bakes.'], 'the Codex row ran, with the prompt of the unit');
        assert.match(taiga.by, /^astra-high in slot 2 of the dispatcher$/);
        assert.equal((await units())['region/alps'].status, 'queued');

        assert.deepEqual(await round(4), []);
        assert.deepEqual(await round(7), ['region/alps']);
        assert.deepEqual(await round(8), [], 'the second early end: ten minutes');
        assert.deepEqual(await round(17), []);
        assert.deepEqual(await round(19), ['region/alps']);
        assert.deepEqual(await round(20), []);
        const alps = (await units())['region/alps'];
        assert.equal(alps.status, 'blocked', 'three early ends block a unit');
        assert.match(alps.reason, /ended 3 times without a result/);
    } finally {
        await hub.close();
    }
});

test('the dispatcher starts a waiting region before an older unit of another kind', async () => {
    const hub = await service();
    process.env.OBC_TUNE_HUB = hub.origin;
    process.env.OBC_TUNE_TOKEN = 'agent';
    try {
        await hub.owner('POST', '/api/units/task/older/start', { title: 'Older', brief: 'Waits first.' });
        await hub.owner('POST', '/api/units/region/alps/start', {});
        const { tick, running } = dispatcher({ slots: 1, agents: { claude: { run: ['node', '-e', '0'] } }, worktree: () => folder() });
        await tick();
        assert.deepEqual([...running.keys()], ['region/alps']);
    } finally {
        await hub.close();
    }
});

test('countries run in the light slots beside the regions, and Claude checks the round that Codex wrote', async () => {
    const hub = { ...(await service()), scratch: folder() };
    process.env.OBC_TUNE_HUB = hub.origin;
    process.env.OBC_TUNE_TOKEN = 'agent';
    try {
        for (const unit of ['region/alps', 'region/taiga', 'country/ch', 'country/at', 'country/it']) await hub.owner('POST', `/api/units/${unit}/start`, {});
        const never = { run: () => ({ log: '', ended: new Promise(() => {}) }) };
        const first = dispatcher({ slots: 1, light: 2, agents: { claude: { run: [] }, 'astra-high': { run: [] } }, worktree: () => folder(), ...never });
        await first.tick();
        assert.deepEqual([...first.running].map(([unit, session]) => [unit, session.agent, session.slot]),
            [['region/alps', 'claude', 1], ['country/ch', 'astra-high', 2], ['country/at', 'astra-high', 3]], 'one region in its slot, and two countries beside it');
        assert.equal((await hub.owner('GET', '/api/state')).units['region/taiga'].status, 'queued', 'a light slot takes no region');
        const brief = (sessions, unit) => tune(hub, sessions.running.get(unit).by, 'brief', unit);
        assert.doesNotMatch(await brief(first, 'country/ch'), /Scene directory/);
        assert.ok((await brief(first, 'region/alps')).includes(join(hub.scratch, 'region-alps/scenes')));

        const by = first.running.get('country/ch').by;
        await hub.agent('POST', '/api/units/country/ch/rounds', { by, notes: 'swissTLM3D, open.', images: [] });
        const second = dispatcher({ slots: 0, light: 1, agents: { claude: { run: [] }, 'astra-high': { run: [] } }, worktree: () => folder(), alive: () => undefined, ...never });
        await second.tick();
        assert.deepEqual([...second.running].map(([unit, session]) => [unit, session.by]), [['country/ch', 'check by claude in slot 1 of the dispatcher']]);

        // A dispatcher that starts with other slot counts keeps each session's number, and still counts each kind.
        const third = dispatcher({ slots: 2, light: 1, agents: { claude: { run: [] }, 'astra-high': { run: [] } }, worktree: () => folder(), alive: () => 4242, adopt: () => ({ log: '', ended: new Promise(() => {}) }), ...never });
        await third.tick();
        assert.deepEqual([...third.running].map(([unit, session]) => [unit, session.agent, session.slot]).sort(),
            [['country/ch', 'claude', 1], ['region/taiga', 'claude', 2]], 'the check keeps number 1 and fills the one light slot; a region takes the number that is free, and no second one shares a number');
        assert.equal((await hub.owner('GET', '/api/state')).units['country/ch'].phase, 'check');
        assert.ok((await brief(third, 'region/taiga')).includes(join(hub.scratch, 'region-taiga/scenes')));
    } finally {
        await hub.close();
    }
});

test('a dispatcher that starts keeps the sessions of an earlier one that still run, and requeues the units whose session is gone', async () => {
    const hub = await service();
    process.env.OBC_TUNE_HUB = hub.origin;
    process.env.OBC_TUNE_TOKEN = 'agent';
    try {
        for (const [unit, by] of [['region/alps', 'claude in slot 2 of the dispatcher'], ['region/taiga', 'claude in slot 1 of the dispatcher']]) {
            await hub.owner('POST', `/api/units/${unit}/start`, {});
            await hub.agent('POST', `/api/units/${unit}/claim`, { by });
        }
        let end;
        const { tick, running } = dispatcher({ slots: 2, agents: { claude: { run: ['node', '-e', '0'] } }, worktree: () => folder(),
            alive: unit => (unit === 'region/alps' ? 4242 : undefined), adopt: () => ({ log: '', ended: new Promise(resolve => (end = resolve)) }) });
        await tick();
        const units = (await hub.owner('GET', '/api/state')).units;
        assert.equal(units['region/alps'].status, 'working', 'the running session keeps its unit');
        assert.equal(running.get('region/alps').slot, 2, 'and its slot');
        assert.equal(running.get('region/taiga')?.by, 'claude in slot 1 of the dispatcher', 'the unit without a session waits, and the free slot takes it again');
        end();
        await new Promise(resolve => setTimeout(resolve, 0));
        assert.equal(running.get('region/alps').done, true);
    } finally {
        await hub.close();
    }
});

test('the last step of a session is the newest step that its log shows, from Claude or from Codex', () => {
    const claude = [
        { type: 'assistant', message: { content: [{ type: 'text', text: 'Baking the box.' }, { type: 'tool_use', name: 'Bash', input: { command: 'obc data update local', description: 'Bake the Pinhão box' } }] } },
        { type: 'user', message: { content: [{ type: 'tool_result', content: 'done\nmore' }] } },
    ];
    assert.equal(lastStep(`{"cut off": \n${claude.map(e => JSON.stringify(e)).join('\n')}\n`), 'Bake the Pinhão box');
    assert.equal(lastStep(JSON.stringify({ type: 'item.started', item: { type: 'command_execution', command: 'bash -lc "obc ready"' } })), 'bash -lc "obc ready"');
    assert.equal(lastStep('not json\n'), '');
});
