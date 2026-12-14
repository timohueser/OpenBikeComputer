#!/usr/bin/env node
// `obc tune`: the agent's side of the tune hub. Every command is a call of the tune service, so a
// fresh session continues any unit from `brief`.

import { mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { basename, extname, join } from 'node:path';
import { parseArgs } from 'node:util';
import { build } from './catalog.mjs';
import { Failure, WAITING, call, hub, post, scratch, unitOf, write } from './client.mjs';

const USAGE = `obc tune COMMAND

  units                               every started unit and its status
  next [--wait]                       the units that wait for an agent, oldest first
  brief UNIT [--take]                 claim a waiting unit; its state, the owner's notes and the next step
  shoot UNIT --bake DIR [--spot ID,…] [-- ARGS]  render the spots of a region, or the named ones beside the pictures of the others; ARGS go to shoot.mjs
  submit UNIT --notes FILE [--images DIR]   upload a round and ask for the review
  verdict UNIT approved|changes|owner [--notes FILE]   end the check of a country's round; owner hands it to the owner
  block UNIT --reason TEXT            stop: the unit needs a model, a source, an engine change or a decision
  scope [BASE]                        check that a region branch changes only the files of its region, and no branch moves a region id
  land UNIT                           close an approved unit
  open --title TEXT [--brief TEXT]    start a task of your own
  catalog                             build the catalog from the repository and upload it
  dispatch [--slots N] [--light N]    start a session for each unit that waits, until stopped: N regions and tasks, N countries

A unit is region/ID, country/ID or task/ID. The hub is OBC_TUNE_HUB, the token OBC_TUNE_TOKEN.`;

const WAIT_MS = 30_000;
const by = () => process.env.OBC_TUNE_BY ?? 'a session started by hand';

async function waiting() {
    const { units } = await call('GET', '/api/state');
    return Object.entries(units).filter(([, unit]) => unit.status in WAITING).sort((a, b) => a[1].updated.localeCompare(b[1].updated));
}

/** The pictures and the manifest of a folder: `images.json`, or each picture under its file name. */
function picturesOf(dir) {
    const files = readdirSync(dir);
    if (files.includes('images.json')) return JSON.parse(readFileSync(join(dir, 'images.json'), 'utf8'));
    return files.filter(f => /\.(webp|png|jpg)$/.test(f)).sort().map(file => ({ file, name: basename(file, extname(file)).replace(/[-_]/g, ' ') }));
}

const commands = {
    async units() {
        const { units } = await call('GET', '/api/state');
        for (const [key, unit] of Object.entries(units)) console.log(`${key.padEnd(34)} ${unit.status.padEnd(9)} round ${unit.round}  ${unit.status === 'working' ? unit.by : ''}`);
    },

    async next({ values }) {
        let list = await waiting();
        while (values.wait && !list.length) {
            await new Promise(resolve => setTimeout(resolve, WAIT_MS));
            list = await waiting();
        }
        for (const [key, unit] of list) console.log(`${key} ${WAITING[unit.status]}`);
    },

    async brief({ positionals: [text], values }) {
        const key = unitOf(text);
        let { unit, rounds } = await call('GET', `/api/units/${key}`).catch(error => {
            throw new Failure(`${error.message}. The owner starts a unit on the hub: ${hub()}/#/${key}`);
        });
        if (unit.status in WAITING) ({ unit } = await post(key, 'claim', { by: by() }));
        else if (unit.status !== 'working') throw new Failure(`nothing to do: ${key} is ${unit.status}`);
        else if (unit.by !== by()) {
            if (!values.take) throw new Failure(`${key} is with "${unit.by}" since ${unit.updated}. Continue with --take only if that session is gone.`);
            ({ unit } = await post(key, 'claim', { by: by(), take: true }));
        }

        const lines = [`# ${key}: ${unit.title ?? key}`, '', `Phase: ${unit.phase}. Hub: ${hub()}/#/${key}`];
        if (!key.startsWith('country/')) {
            const scenes = scratch(key, 'scenes');
            mkdirSync(scenes, { recursive: true });
            lines.push(`Scene directory for this unit: ${scenes}`);
        }
        if (unit.brief) lines.push('', 'The task:', unit.brief);
        const last = rounds.at(-1), feedback = last?.feedback, reviewer = feedback?.by ? 'The check' : 'The owner';
        if (unit.phase === 'check') {
            const path = write(scratch(key, `round-${last.n}`, 'notes.md'), last.notes);
            lines.push('', `Check round ${last.n}, written by ${last.by}: ${path}`, `Follow "Checking a country" in the tune skill, then run \`obc tune verdict ${key} approved|changes|owner\`.`);
        }
        if (unit.phase === 'tune') lines.push('', `Make round ${unit.round + 1}. Follow "${key.split('/')[0]}" in the tune skill.`);
        if (unit.phase === 'fix' && feedback) {
            lines.push('', `${reviewer} asked for changes on round ${last.n}. Make round ${last.n + 1}.`);
            if (feedback.note) lines.push('', 'For the whole round:', feedback.note);
            for (const picture of last.images) {
                const marks = feedback.images[picture.file];
                if (!marks) continue;
                lines.push('', `## ${picture.name}`);
                if (marks.marked) {
                    const path = write(scratch(key, `round-${last.n}`, basename(marks.marked)), await call('GET', `/img/units/${key}/rounds/${last.n}/${marks.marked}`));
                    lines.push(`Look at the marked picture: ${path}`);
                }
                marks.pins.forEach((pin, i) => lines.push(`${i + 1}. at ${Math.round(pin.x * 100)} % from the left, ${Math.round(pin.y * 100)} % from the top: ${pin.text || '(no text)'}`));
                if (marks.strokes.length) lines.push(`${marks.strokes.length} drawn line(s) mark an area.`);
            }
            lines.push('', 'Answer each note in the notes of the next round: done, or why not.');
        }
        if (unit.phase === 'land') lines.push('', `${reviewer} approved round ${unit.round}. Land it: follow "Landing" in the tune skill, then run \`obc tune land ${key}\`.`);
        if (unit.phase === 'land' && feedback?.note) lines.push('', `${reviewer} wrote with the approval:`, feedback.note);
        console.log(lines.join('\n'));
    },

    async submit({ positionals: [text], values }) {
        const key = unitOf(text);
        if (!values.notes) throw new Failure('--notes FILE: what changed and why, and the answer to each note of the owner');
        const { unit } = await call('GET', `/api/units/${key}`);
        const dir = values.images ?? scratch(key, 'shoot');
        const images = key.startsWith('country/') && !values.images ? [] : picturesOf(dir);
        for (const { file } of images) await call('PUT', `/api/units/${key}/rounds/${unit.round + 1}/${file}`, new Uint8Array(readFileSync(join(dir, file))));
        const answer = await post(key, 'rounds', { by: by(), notes: readFileSync(values.notes, 'utf8').trim(), images });
        console.log(`Round ${answer.unit.round} of ${key} waits for ${answer.unit.status === 'check' ? 'its check' : 'the owner'}: ${hub()}/#/${key}/round/${answer.unit.round}`);
    },

    async verdict({ positionals: [text, verdict], values }) {
        const key = unitOf(text), { unit } = await call('GET', `/api/units/${key}`);
        const note = values.notes ? readFileSync(values.notes, 'utf8').trim() : '';
        if (verdict !== 'approved' && !note) throw new Failure('--notes FILE: what the next round must change, or what the owner must decide');
        const answer = await post(key, `rounds/${unit.round}/feedback`, { by: by(), verdict, note, images: {} });
        console.log(`Round ${unit.round} of ${key}: ${answer.unit.status}.`);
    },

    async block({ positionals: [text], values }) {
        await post(unitOf(text), 'block', { by: by(), reason: values.reason });
        console.log(`${text} is blocked and waits for the owner.`);
    },

    async land({ positionals: [text] }) {
        await post(unitOf(text), 'land', { by: by() });
        console.log(`${text} is done.`);
    },

    async open({ values }) {
        if (!values.title) throw new Failure('--title TEXT');
        const key = `task/${values.title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60)}`;
        await post(key, 'open', { by: by(), title: values.title, brief: values.brief });
        console.log(key);
    },

    async catalog() {
        const catalog = build();
        await call('PUT', '/api/catalog', catalog);
        console.log(`The catalog holds ${catalog.regions.length} regions and ${catalog.countries.length} countries.`);
    },

    async scope({ positionals: [base] }) {
        const { check } = await import('./scope.mjs');
        const problems = check(base);
        if (problems.length) throw new Failure(`this branch changes files outside its region, or moves a region id:\n${problems.join('\n')}\nMove the files of another region to a task of their own, and append new region ids.`);
    },

    shoot: async args => (await import('./shoot.mjs')).shoot(args),
    dispatch: async args => (await import('./dispatch.mjs')).dispatch(args),
};

const [name, ...rest] = process.argv.slice(2);
if (!commands[name]) {
    console.log(USAGE);
    process.exit(name === undefined || name === 'help' || name === '--help' ? 0 : 2);
}
const split = rest.indexOf('--');
const args = parseArgs({
    args: split < 0 ? rest : rest.slice(0, split), allowPositionals: true,
    options: { wait: { type: 'boolean' }, take: { type: 'boolean' }, notes: { type: 'string' }, images: { type: 'string' }, reason: { type: 'string' },
        title: { type: 'string' }, brief: { type: 'string' }, spot: { type: 'string' }, bake: { type: 'string' }, slots: { type: 'string' }, light: { type: 'string' } },
});
try {
    await commands[name]({ ...args, extra: split < 0 ? [] : rest.slice(split + 1) });
} catch (error) {
    if (!(error instanceof Failure)) throw error;
    console.error(`obc tune ${name}: ${error.message}`);
    process.exit(1);
}
