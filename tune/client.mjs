// The tune service as the command sees it, and the places of the command's files.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { ROOT } from './catalog.mjs';

/** The statuses in which a unit waits for an agent, and what the session that claims it does. */
export const WAITING = { queued: 'tune', changes: 'fix', approved: 'land', check: 'check' };

/** What a command tells the person or the agent that ran it; no stack trace. */
export class Failure extends Error {}

export const hub = () => (process.env.OBC_TUNE_HUB ?? 'https://tune.openbikecomputer.com').replace(/\/$/, '');

/** The agent token of the hub: from the environment, else from the credentials file that `obc data` reads too. */
function token() {
    if (process.env.OBC_TUNE_TOKEN) return process.env.OBC_TUNE_TOKEN;
    try {
        const line = readFileSync(join(homedir(), '.config/openbikecomputer/credentials.env'), 'utf8').split('\n').find(l => l.startsWith('OBC_TUNE_TOKEN='));
        if (line) return line.slice('OBC_TUNE_TOKEN='.length).trim();
    } catch {
        // No credentials file on this machine.
    }
    throw new Failure('no OBC_TUNE_TOKEN: write the agent token of the hub as OBC_TUNE_TOKEN=VALUE in ~/.config/openbikecomputer/credentials.env');
}

/** One request of the service as the agent. The answer as JSON, or as bytes for an image. */
export async function call(method, path, body) {
    const authorization = `Basic ${btoa(`agent:${token()}`)}`;
    let response;
    try {
        response = await fetch(hub() + path, { method, headers: { authorization }, body: body === undefined || body instanceof Uint8Array ? body : JSON.stringify(body) });
    } catch (error) {
        throw new Failure(`the hub at ${hub()} did not answer: ${error.cause?.message ?? error.message}`);
    }
    if (path.startsWith('/img/') && response.ok) return new Uint8Array(await response.arrayBuffer());
    const answer = await response.json().catch(() => ({ error: `the hub answered ${response.status}` }));
    if (!response.ok) throw new Failure(answer.error ?? `the hub answered ${response.status}`);
    return answer;
}

export const post = (unit, action, body = {}) => call('POST', `/api/units/${unit}/${action}`, body);

/** The folder of a unit's files on this machine: its shots, and the pictures of the owner's review. */
export const scratch = (unit, ...parts) => join(process.env.OBC_TUNE_SCRATCH ?? join(ROOT, '.artifacts/tune'), unit.replace('/', '-'), ...parts);

export function write(path, bytes) {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, bytes);
    return path;
}

/** `KIND/ID`, as the hub shows it, or throws. */
export function unitOf(text) {
    if (!/^(region|country|task)\/[a-z0-9][a-z0-9.-]*$/.test(text ?? '')) throw new Failure(`a unit is region/ID, country/ID or task/ID, not "${text ?? ''}"`);
    return text;
}
