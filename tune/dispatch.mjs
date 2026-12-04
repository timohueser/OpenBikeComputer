// `obc tune dispatch`: a loop without a model. It claims each unit that waits for an agent and
// starts a headless session for it, one per free slot, each in a git worktree of its unit.
// A region or a task takes a slot with a data target of its own, where it bakes and renders. A
// country bakes nothing, so it takes a light slot: more of them run beside the bakes.

import { execFileSync, spawn } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, readSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT } from './catalog.mjs';
import { Failure, WAITING, call, post } from './client.mjs';
import { sessionOf } from './hub/src/units.mjs';

const TICK_MS = 60_000;
/** After a session ends early, no session starts for this long, and twice as long after each further early end: a subscription limit ends every session at once. */
const PAUSE_MS = 5 * 60_000, PAUSE_MAX_MS = 60 * 60_000;
/** The end of a session's log that goes to the issue of a unit that is blocked. */
const LOG_TAIL = 2000;
/** The session name of a dispatcher ends so: a dispatcher that starts finds the units that an earlier one left. */
const TAG = 'of the dispatcher';

export const promptOf = unit => `Work on tune unit ${unit} with the tune skill.`;

/**
 * The target and the served catalogue of each slot, from `OBC_TUNE_SLOTS`: `TARGET=CATALOG` per
 * slot, apart by spaces. A region unit bakes its boxes to its slot's target, so two slots never
 * replace each other's release. Not `OBC_TUNE_RELEASE`: `obc` sets that again from `obc.local`.
 */
export const placesOf = text => (text ?? '').split(/\s+/).filter(Boolean).map(pair => {
    const at = pair.indexOf('=');
    if (at < 1) throw new Error(`OBC_TUNE_SLOTS: \`${pair}\` is not TARGET=CATALOG`);
    return { OBC_TUNE_TARGET: pair.slice(0, at), OBC_TUNE_SLOT_RELEASE: pair.slice(at + 1) };
});

/**
 * The checkout of a unit: a worktree on its branch, made from `origin/develop` the first time and
 * brought up to it before each session, so that a fix on develop and the skill of today reach a
 * unit that started before them. Throws git's message when it cannot make the worktree.
 */
export function worktreeOf(unit) {
    const name = unit.replace('/', '-'), dir = join(process.env.OBC_TUNE_WORKTREES ?? join(ROOT, '..', 'obc-tune'), name);
    const git = (cwd, ...args) => execFileSync('git', args, { cwd, stdio: ['ignore', 'ignore', 'pipe'], timeout: 120_000 });
    const tried = (...args) => {
        try {
            git(...args);
            return true;
        } catch {
            return false;
        }
    };
    // A fetch fails when another fetch holds the ref or the network is down; the last fetched develop serves then.
    tried(ROOT, 'fetch', 'origin', 'develop');
    if (!existsSync(dir) && !tried(ROOT, 'worktree', 'add', dir, `tune/${name}`)) git(ROOT, 'worktree', 'add', dir, '-b', `tune/${name}`, 'origin/develop');
    // A session that ended in the middle of its own merge keeps it. A merge that does not apply is the session's to make.
    if (!tried(dir, 'rev-parse', '-q', '--verify', 'MERGE_HEAD') && !tried(dir, 'merge', '--no-edit', 'origin/develop')) tried(dir, 'merge', '--abort');
    return dir;
}

const logsDir = () => join(process.env.OBC_TUNE_SCRATCH ?? join(ROOT, '.artifacts/tune'), 'logs');

/** Starts the session of a unit. `ended` resolves when the process ends. */
function start(command, { unit, by, dir, env: place }) {
    const logs = logsDir();
    mkdirSync(logs, { recursive: true });
    const log = join(logs, `${unit.replace('/', '-')}-${new Date().toISOString().replace(/[:.]/g, '-')}.log`), out = openSync(log, 'a');
    // A session runs on the subscription login of its tool, never on API credits.
    const { ANTHROPIC_API_KEY, OPENAI_API_KEY, ...env } = process.env;
    const child = spawn(command[0], command.slice(1), { cwd: dir, stdio: ['ignore', out, out], env: { ...env, ...place, OBC_TUNE_BY: by, OBC_TUNE_MAIN: ROOT } });
    closeSync(out);
    return { log, ended: new Promise(resolve => child.on('close', resolve).on('error', resolve)) };
}

/** The process of a unit's session that still runs, found by its prompt; undefined without one. */
function processOf(unit) {
    try {
        return Number(execFileSync('pgrep', ['-o', '-f', promptOf(unit).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')], { encoding: 'utf8' })) || undefined;
    } catch (error) {
        // pgrep ends with 1 when nothing matches; any other failure must not start a second session.
        if (error.status === 1) return undefined;
        throw error;
    }
}

/** A session that an earlier dispatcher started: its newest log, and `ended`, which resolves when its process ends. */
function follow(pid, unit) {
    const logs = logsDir(), name = `${unit.replace('/', '-')}-`;
    // Only the time of `start` follows the name: `task-render-2027-cleanup-…` is not a log of task/render.
    const log = existsSync(logs) ? readdirSync(logs).filter(file => file.startsWith(name) && /^\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d-\d{3}Z\.log$/.test(file.slice(name.length))).sort().at(-1) : undefined;
    const ended = new Promise(resolve => {
        const timer = setInterval(() => {
            try {
                process.kill(pid, 0);
            } catch {
                clearInterval(timer);
                resolve();
            }
        }, 10_000);
    });
    return { log: log && join(logs, log), ended };
}

/** The weekly limits that the `usage` command of an agent prints, as `all models 3 %, Fable 1 %`; empty without one. */
function weekly(command) {
    if (!command) return '';
    try {
        const text = execFileSync(command[0], command.slice(1), { cwd: ROOT, encoding: 'utf8', timeout: 60_000, stdio: ['ignore', 'pipe', 'ignore'] });
        return [...text.matchAll(/week \(([^)]+)\): (\d+)% used/g)].map(([, name, share]) => `${name} ${share} %`).join(', ') || '?';
    } catch {
        return '?';
    }
}

/** How much of the end of a session's log is read for its last step. */
const STEP_BYTES = 64 * 1024;

/** The step of one event of a log: Claude's `stream-json` or Codex's `--json`, one event a line. */
const said = event => event.type === 'assistant'
    ? event.message?.content?.map(c => (c.type === 'tool_use' ? c.input?.description ?? c.input?.command ?? c.name : c.type === 'text' ? c.text : '')).filter(Boolean).at(-1)
    : event.type?.startsWith('item.') ? event.item?.command ?? (event.item?.type === 'agent_message' ? event.item.text : undefined) : undefined;

/** The last step that the end of a log shows, on one line; empty when it shows none. */
export function lastStep(text) {
    for (const line of text.trimEnd().split('\n').reverse()) {
        let event;
        try {
            event = JSON.parse(line);
        } catch {
            continue;
        }
        const step = typeof event === 'object' && event && said(event);
        if (typeof step === 'string' && step.trim()) return step.trim().split('\n')[0].slice(0, 160);
    }
    return '';
}

/** The time of the last write to a session's log, and its last step. */
function progress(log) {
    try {
        const { size, mtime } = statSync(log), file = openSync(log, 'r'), length = Math.min(size, STEP_BYTES), buffer = Buffer.alloc(length);
        readSync(file, buffer, 0, length, size - length);
        closeSync(file);
        return { last: mtime.toISOString(), step: lastStep(buffer.toString('utf8')) };
    } catch {
        return {};
    }
}

const tail = log => {
    try {
        return readFileSync(log, 'utf8').slice(-LOG_TAIL);
    } catch {
        return '';
    }
};

/**
 * A dispatcher over `agents`, the session command of each model label, and `places`, the settings
 * of each slot. `tick` does one round:
 * it ends what finished, reports, and fills the free slots. The clock and the two functions that
 * touch the machine can be replaced.
 */
export function dispatcher({ slots = 2, light = 3, places = [], agents, now = Date.now, worktree = worktreeOf, run = start, usage = weekly, alive = processOf, adopt = follow }) {
    if (places.length && places.length < slots) throw new Error(`OBC_TUNE_SLOTS names ${places.length} slot(s), not ${slots}`);
    const running = new Map();
    const isLight = unit => unit.startsWith('country/');
    /**
     * The lowest free slot for a unit; the light slots are numbered after the others. A session of
     * an earlier dispatcher keeps its number, so the sessions of a kind are counted too: one that
     * holds a number of the other kind must not make room for one more bake.
     */
    const slotFor = unit => {
        const [from, count] = isLight(unit) ? [slots, light] : [0, slots];
        if ([...running.keys()].filter(other => isLight(other) === isLight(unit)).length >= count) return undefined;
        return [...Array(count).keys()].map(n => from + n + 1).find(n => ![...running.values()].some(session => session.slot === n));
    };
    let pause = 0, until = 0, first = true;
    return {
        running,
        async tick() {
            let { units, mirror_error: mirrorError } = await call('GET', '/api/state');
            let requeued = false;
            const requeue = async (unit, log) => {
                await post(unit, 'requeue', { log });
                requeued = true;
            };
            // A session of an earlier dispatcher keeps its slot while its process runs; a unit whose session is gone waits again.
            if (first) for (const [unit, { status, by }] of Object.entries(units)) {
                if (status !== 'working' || !by.endsWith(TAG)) continue;
                const pid = alive(unit), [, agent, slot] = /(\S+) in slot (\d+) /.exec(by) ?? [];
                if (!pid) {
                    await requeue(unit, 'The dispatcher stopped while this session ran.');
                    continue;
                }
                const session = { slot: Number(slot), by, agent, started: now(), ...adopt(pid, unit) };
                session.ended.then(() => (session.done = true));
                running.set(unit, session);
            }
            first = false;
            let ended = 0, early = 0;
            for (const [unit, session] of running) {
                if (!session.done) continue;
                const { status, by } = units[unit];
                if (status === 'working' && by === session.by) {
                    await requeue(unit, tail(session.log));
                    early++;
                }
                // After the requeue: when it fails, the next tick ends this session again.
                running.delete(unit);
                // The weekly share moves with every session of the login, so one alone measures its own.
                if (session.weekly) console.log(`${unit}: ${session.agent}, ${Math.round((now() - session.started) / 60_000)} min, weekly ${session.weekly} → ${usage(agents[session.agent].usage)}, ${running.size} other session(s) running; the tokens are at the end of ${session.log}`);
                ended++;
            }
            // One rest for all the sessions that ended early together.
            if (early) {
                pause = Math.min(pause ? pause * 2 : PAUSE_MS, PAUSE_MAX_MS);
                until = now() + pause;
            } else if (ended) {
                pause = 0;
            }
            if (requeued) ({ units } = await call('GET', '/api/state'));
            if (mirrorError) await call('POST', '/api/mirror', {});
            if (now() >= until) {
                // Regions first: their bakes are the long work, and the owner reviews them. Then the work that has a round before a new start, then the oldest.
                const region = unit => (unit.startsWith('region/') ? 0 : 1), fresh = ({ status }) => (status === 'queued' ? 1 : 0);
                const waiting = Object.entries(units).filter(([unit, { status }]) => status in WAITING && !running.has(unit))
                    .sort((a, b) => region(a[0]) - region(b[0]) || fresh(a[1]) - fresh(b[1]) || a[1].updated.localeCompare(b[1].updated));
                for (const [unit, waits] of waiting) {
                    const slot = slotFor(unit);
                    if (!slot) continue;
                    // Claude checks the round of a country, whichever session wrote it.
                    const check = waits.status === 'check', label = check ? 'claude' : sessionOf(unit, waits), agent = agents[label] ? label : 'claude';
                    // The check has a name of its own: the hub refuses the session that wrote the round.
                    const by = `${check ? 'check by ' : ''}${agent} in slot ${slot} ${TAG}`;
                    try {
                        await post(unit, 'claim', { by, from: waits.status });
                    } catch (error) {
                        if (error instanceof Failure) continue;
                        throw error;
                    }
                    let dir;
                    try {
                        dir = worktree(unit);
                    } catch (error) {
                        await post(unit, 'block', { by, reason: `The dispatcher could not make the worktree of this unit:\n\n${String(error.message).slice(0, 3000)}` });
                        continue;
                    }
                    const session = { slot, by, agent, started: now(), weekly: usage(agents[agent].usage), ...run(agents[agent].run.map(part => part.replace('{prompt}', promptOf(unit)).replace('{unit}', unit)), { unit, by, dir, env: slot <= slots ? places[slot - 1] : undefined }) };
                    session.ended.then(() => (session.done = true));
                    running.set(unit, session);
                }
            }
            const sessions = {};
            for (const [unit, session] of running) {
                const { last, step } = progress(session.log);
                // A long tool result can push the last step out of the end that is read: keep the one before.
                if (step) session.step = step;
                sessions[unit] = { started: new Date(session.started).toISOString(), last: last ?? null, step: session.step ?? '' };
            }
            await call('POST', '/api/dispatcher', { slots: slots + light, busy: running.size, sessions });
        },
    };
}

export async function dispatch({ values }) {
    const { tick, running } = dispatcher({ slots: Number(values.slots ?? 2), light: Number(values.light ?? 3), places: placesOf(process.env.OBC_TUNE_SLOTS), agents: JSON.parse(readFileSync(new URL('./agents.json', import.meta.url), 'utf8')) });
    for (;;) {
        try {
            await tick();
            console.log(`${new Date().toISOString()}  ${running.size} session(s): ${[...running.keys()].join(', ') || 'none'}`);
        } catch (error) {
            if (!(error instanceof Failure)) throw error;
            console.error(`obc tune dispatch: ${error.message}`);
        }
        await new Promise(resolve => setTimeout(resolve, TICK_MS));
    }
}
