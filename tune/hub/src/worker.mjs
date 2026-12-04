// The tune service: the only code that reads and writes the tune bucket and the GitHub issues of
// the units. The hub page and `obc tune` are its clients.
//
// Bucket: `state.json` (the units), `catalog.json`, `golden.json`, and under
// `units/KIND/ID/rounds/N/`: the images, `round-ATTEMPT.json`, `feedback-ATTEMPT.json` and
// `marked-ATTEMPT/`. A request writes its files under a name of its own before its state write,
// and `files` of the unit names, per round, those of the request that won: a request that loses
// changes nothing that a reader sees.
// An image of a round is one picture; the tool that makes the round composes a pair into it.
// `render` names a second file, the render alone, which becomes the golden shot `golden`.

import { Refused, step, unitKey } from './units.mjs';

const JSON_TYPE = { 'content-type': 'application/json', 'cache-control': 'no-store' };
const FILE = /^[a-z0-9][a-z0-9._-]{0,99}\.(webp|png|jpg)$/;
const TYPES = { webp: 'image/webp', png: 'image/png', jpg: 'image/jpeg' };
const STATE = 'state.json';
/** The largest image of a round, and of a marked picture of a review. */
const MAX_IMAGE = 8 << 20;
/** How long a copy to GitHub holds its lease: longer than the 30 s that a Worker runs after its answer, so two copies never overlap. */
const LEASE_MS = 60_000;
/** The moves of `POST /api/units/KIND/ID/MOVE`. A round and a review have paths of their own, with their checks. */
const MOVES = ['start', 'model', 'open', 'claim', 'requeue', 'block', 'land'];

const json = (value, status = 200) => new Response(JSON.stringify(value), { status, headers: JSON_TYPE });

/** `owner`, `agent` or undefined. The password of Basic auth chooses; the user name is free. */
async function roleOf(request, env) {
    const [scheme, encoded] = (request.headers.get('authorization') ?? '').split(' ');
    if (scheme !== 'Basic' || !encoded) return undefined;
    let password;
    try {
        const pair = atob(encoded);
        password = pair.slice(pair.indexOf(':') + 1);
    } catch {
        return undefined;
    }
    // Digests of equal length compare in the same time for every password.
    const digest = async value => new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value)));
    const given = await digest(password);
    const same = async secret => {
        if (!secret) return false;
        const wanted = await digest(secret);
        let difference = 0;
        for (let i = 0; i < wanted.length; i++) difference |= wanted[i] ^ given[i];
        return difference === 0;
    };
    if (await same(env.OWNER_PASSWORD)) return 'owner';
    if (await same(env.AGENT_TOKEN)) return 'agent';
    return undefined;
}

const readJson = async (env, key) => (await env.BUCKET.get(key))?.json();
const readState = async env => (await readJson(env, STATE)) ?? { units: {} };

/**
 * Runs `change` on the JSON at `key` and stores the result, or runs it again on the newer value
 * when another request stored first. So of two requests that claim one unit, the second sees
 * `working`. The first write needs the key to be free, so of two first writes one loses too.
 */
async function transact(env, change, key = STATE, empty = { units: {} }) {
    for (let attempt = 0; attempt < 5; attempt++) {
        const object = await env.BUCKET.get(key);
        const value = object ? await object.json() : structuredClone(empty);
        const result = await change(value);
        if (await env.BUCKET.put(key, JSON.stringify(value), { onlyIf: object ? { etagMatches: object.etag } : { etagDoesNotMatch: '*' } })) return result;
    }
    throw new Refused(503, `${key} changed while this request ran; try again`);
}

/** A name that no other request gives its files. */
const unique = () => crypto.randomUUID().slice(0, 8);

/** Queues a comment for the issue of `unit`. Its id removes it once it is sent. */
const comment = (unit, body) => void (unit.outbox = [...(unit.outbox ?? []), { id: crypto.randomUUID(), body }]);

async function githubCall(env, method, path, body) {
    const response = await fetch(`https://api.github.com/repos/${env.REPO}${path}`, {
        method,
        headers: { authorization: `Bearer ${env.GITHUB_TOKEN}`, accept: 'application/vnd.github+json', 'user-agent': 'obc-tune-hub', 'x-github-api-version': '2022-11-28' },
        body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`GitHub answered ${response.status} to ${method} ${path}: ${(await response.text()).slice(0, 200)}`);
    return response.json();
}

/**
 * Copies each changed unit to its issue: the issue itself, its comments, its status label, open or
 * closed. A failure stays in `mirror_error` and the next request tries again; no request waits for
 * GitHub to be right. One copy runs at a time: it holds a lease in the state, and another copy
 * skips while the lease is fresh.
 */
export async function mirror(env, origin) {
    const call = env.github ?? (env.GITHUB_TOKEN && ((...args) => githubCall(env, ...args)));
    if (!call) return;
    const leased = state => Date.parse(state.mirror_lease?.until) > Date.now();
    const seen = await readState(env);
    if (leased(seen) || !Object.values(seen.units).some(behind)) return;
    const lease = unique();
    const held = await transact(env, state => {
        if (leased(state)) return false;
        state.mirror_lease = { id: lease, until: new Date(Date.now() + LEASE_MS).toISOString() };
        return true;
    });
    if (!held) return;
    try {
        for (const [key, unit] of Object.entries((await readState(env)).units)) {
            if (!behind(unit)) continue;
            let issue = unit.issue, error;
            const sent = [];
            try {
                const labels = ['tune', 'group:trailview', ...(unit.status === 'done' ? [] : [`tune:${unit.status}`]), ...(unit.model ? [`model:${unit.model}`] : [])];
                if (!issue) {
                    const body = `The tune unit \`${key}\`. Its rounds and its review are on the hub: ${origin}/#/${key}\n\nThe hub writes the labels and the comments of this issue.`;
                    issue = (await call('POST', '/issues', { title: `Tune: ${unit.title ?? key}`, body, labels })).number;
                    // Stored before anything else can fail, so no later copy makes the issue again.
                    await transact(env, state => void (state.units[key].issue = issue));
                }
                for (const { id, body } of unit.outbox ?? []) {
                    await call('POST', `/issues/${issue}/comments`, { body });
                    sent.push(id);
                }
                await call('PUT', `/issues/${issue}/labels`, { labels });
                await call('PATCH', `/issues/${issue}`, { state: unit.status === 'done' ? 'closed' : 'open' });
            } catch (caught) {
                error = String(caught.message ?? caught);
            }
            await transact(env, state => {
                const stored = state.units[key];
                stored.outbox = (stored.outbox ?? []).filter(entry => !sent.includes(entry.id));
                if (error) state.mirror_error = error;
                else {
                    stored.mirrored = unit.status;
                    delete state.mirror_error;
                }
            });
            if (error) return;
        }
    } finally {
        await transact(env, state => {
            if (state.mirror_lease?.id === lease) delete state.mirror_lease;
        });
    }
}

const roundPrefix = (key, n) => `units/${key}/rounds/${n}/`;

/** Whether an issue is behind its unit. */
const behind = unit => (unit.outbox?.length ?? 0) > 0 || unit.mirrored !== unit.status;

/** Round `n` of a unit with its feedback, from the files that the state names. */
async function roundOf(env, key, unit, n) {
    const files = unit.files?.[n - 1] ?? {};
    const [round, feedback] = await Promise.all([files.round, files.feedback].map(name => name && readJson(env, roundPrefix(key, n) + name)));
    return round && { ...round, feedback };
}

/** A unit with its rounds and the feedback of each. */
async function unitView(env, key, unit) {
    const rounds = [];
    for (let n = 1; n <= unit.round; n++) {
        const round = await roundOf(env, key, unit, n);
        if (round) rounds.push(round);
    }
    return { key, unit, rounds };
}

/** Refuses a catalog whose ids or numbers the hub page could not show as such. */
export function checkCatalog(catalog) {
    const id = value => typeof value === 'string' && /^[a-z0-9-]+$/.test(value);
    const ids = list => Array.isArray(list) && list.every(id);
    const numbers = list => Array.isArray(list) && list.flat(2).every(Number.isFinite);
    const fine = Array.isArray(catalog?.regions) && Array.isArray(catalog.countries)
        && catalog.regions.every(r => id(r?.id) && ids(r.countries) && Number.isFinite(r.km2) && numbers(r.outline) && Array.isArray(r.spots)
            && ['trees', 'ground', 'herds', 'styles'].every(list => Array.isArray(r.pack?.[list])))
        && catalog.countries.every(c => id(c?.id) && ids(c.regions));
    if (!fine) throw new Refused(400, 'not a catalog: an id is lower-case letters, digits and dashes, and a number is a number');
}

function checkImages(images) {
    if (!Array.isArray(images) || images.length > 400) throw new Refused(400, 'a round has at most 400 images');
    for (const image of images) {
        if (!FILE.test(image.file ?? '') || (image.render !== undefined && !FILE.test(image.render))) throw new Refused(400, `not an image file name: ${image.file}`);
        if (typeof image.name !== 'string' || !image.name.trim()) throw new Refused(400, `image ${image.file} has no name`);
    }
}

/** The comment of a feedback: the reviewer's words, in the order of the images. */
function feedbackComment(n, verdict, note, images, round, origin, key, by) {
    const lines = [`**Review of round ${n}: ${{ approved: 'approved', changes: 'changes requested', owner: 'the owner decides' }[verdict]}** (${by ?? 'the owner, on the hub'})`];
    if (note) lines.push('', note);
    for (const image of round.images) {
        const marks = images[image.file];
        if (!marks) continue;
        const lineCount = marks.strokes?.length ?? 0;
        lines.push('', `*${image.name}*${lineCount ? ` (${lineCount} drawn ${lineCount === 1 ? 'line' : 'lines'})` : ''}`);
        marks.pins?.forEach((pin, i) => lines.push(`${i + 1}. ${pin.text || '(no text)'}`));
    }
    lines.push('', `${origin}/#/${key}/round/${n}`);
    return lines.join('\n');
}

async function api(request, env, role, url, origin) {
    const parts = url.pathname.split('/').slice(2);
    const method = request.method;
    const body = async () => {
        try {
            return await request.json();
        } catch {
            throw new Refused(400, 'the body is not JSON');
        }
    };
    if (parts[0] === 'state' && method === 'GET') return json(await readState(env));
    if (parts[0] === 'mirror' && method === 'POST') return json({ ok: true });
    if (parts[0] === 'dispatcher' && method === 'POST') {
        if (role !== 'agent') throw new Refused(403, 'only the agent may report the dispatcher');
        const { slots, busy, sessions = {} } = await body();
        const time = value => (typeof value === 'string' && !Number.isNaN(Date.parse(value)) ? new Date(value).toISOString() : null);
        // What each running session did last, as the dispatcher reads it from the session's log.
        const reported = Object.entries(sessions && typeof sessions === 'object' ? sessions : {}).slice(0, 16)
            .map(([unit, s]) => [unit, { started: time(s?.started), last: time(s?.last), step: String(s?.step ?? '').slice(0, 200) }]);
        await transact(env, state => void (state.dispatcher = { at: new Date().toISOString(), slots: Number(slots), busy: Number(busy),
            sessions: Object.fromEntries(reported.filter(([unit]) => Object.hasOwn(state.units, unit))) }));
        return json({ ok: true });
    }
    if ((parts[0] === 'catalog' || parts[0] === 'golden') && parts.length === 1) {
        const key = `${parts[0]}.json`;
        if (method === 'GET') {
            const object = await env.BUCKET.get(key);
            return object ? new Response(object.body, { headers: JSON_TYPE }) : json(parts[0] === 'golden' ? {} : { regions: [], countries: [] });
        }
        if (method === 'PUT' && parts[0] === 'catalog') {
            if (role !== 'agent') throw new Refused(403, 'only the agent may write the catalog');
            const catalog = await body();
            checkCatalog(catalog);
            await env.BUCKET.put(key, JSON.stringify(catalog));
            return json({ ok: true });
        }
    }
    if (parts[0] !== 'units' || parts.length < 3) throw new Refused(404, 'no such path');
    const key = unitKey(parts[1], parts[2]);
    const [, , , section, n, file] = parts;
    if (n !== undefined && !/^[1-9]\d{0,5}$/.test(n)) throw new Refused(404, `no round ${n}`);
    const now = new Date().toISOString();

    if (section === undefined && method === 'GET') {
        const unit = (await readState(env)).units[key];
        if (!unit) throw new Refused(404, `${key} has not started`);
        return json(await unitView(env, key, unit));
    }

    if (section === 'rounds' && n !== undefined && file !== undefined && method === 'PUT') {
        if (role !== 'agent') throw new Refused(403, 'only the agent may upload');
        const unit = (await readState(env)).units[key];
        if (unit?.status !== 'working' || Number(n) !== unit.round + 1) throw new Refused(409, `${key} takes images of round ${(unit?.round ?? 0) + 1} only while it is working`);
        if (!FILE.test(file)) throw new Refused(400, `not an image file name: ${file}`);
        const bytes = await request.arrayBuffer();
        if (bytes.byteLength > MAX_IMAGE) throw new Refused(413, `${file} is larger than ${MAX_IMAGE >> 20} MB`);
        await env.BUCKET.put(roundPrefix(key, n) + file, bytes, { httpMetadata: { contentType: TYPES[file.split('.').pop()] } });
        return json({ ok: true });
    }

    if (section === 'rounds' && n === undefined && method === 'POST') {
        const input = await body();
        checkImages(input.images);
        const file = `round-${unique()}.json`;
        const unit = await transact(env, async state => {
            const moved = step(key, state.units[key], 'submit', role, input, now);
            const round = { n: moved.unit.round, at: now, by: moved.unit.by, notes: String(input.notes ?? ''), commit: input.commit, images: input.images };
            for (const image of round.images) {
                for (const name of [image.file, image.render]) {
                    if (name && !(await env.BUCKET.get(roundPrefix(key, round.n) + name))) throw new Refused(400, `image ${name} was not uploaded`);
                }
            }
            await env.BUCKET.put(roundPrefix(key, round.n) + file, JSON.stringify(round));
            moved.unit.files = [...(moved.unit.files ?? []), { round: file }];
            comment(moved.unit, `**Round ${round.n}** by ${round.by}\n\n${round.notes}\n\n${origin}/#/${key}/round/${round.n}`);
            return (state.units[key] = moved.unit);
        });
        return json({ key, unit });
    }

    if (section === 'rounds' && file === 'feedback' && method === 'POST') {
        // The owner reviews a round; the session that checks the round of a country gives its verdict here too.
        const action = role === 'owner' ? 'feedback' : 'verdict';
        const input = await body();
        const stored = (await readState(env)).units[key];
        const round = stored && (await roundOf(env, key, stored, Number(n)));
        if (!round) throw new Refused(404, `${key} has no round ${n}`);
        // Before any file: a caller that may not make this move writes nothing.
        step(key, stored, action, role, input, now);
        const id = unique(), images = {};
        for (const [name, marks] of Object.entries((action === 'feedback' && input.images) || {})) {
            if (!round.images.some(image => image.file === name)) throw new Refused(400, `round ${n} has no image ${name}`);
            const pins = (marks.pins ?? []).map(pin => ({ x: Number(pin.x), y: Number(pin.y), text: String(pin.text ?? '').slice(0, 2000) }));
            const strokes = (marks.strokes ?? []).map(stroke => stroke.map(point => [Number(point[0]), Number(point[1])]));
            if (!pins.length && !strokes.length) continue;
            images[name] = { pins, strokes };
            const data = /^data:(image\/(?:webp|png|jpeg));base64,([A-Za-z0-9+/=]+)$/.exec(marks.marked ?? '');
            if (data) {
                if (data[2].length > (MAX_IMAGE / 3) * 4) throw new Refused(413, `the marked picture of ${name} is larger than ${MAX_IMAGE >> 20} MB`);
                const marked = `marked-${id}/${name.replace(/\.[a-z]+$/, '')}.${{ 'image/webp': 'webp', 'image/png': 'png', 'image/jpeg': 'jpg' }[data[1]]}`;
                await env.BUCKET.put(roundPrefix(key, n) + marked, Uint8Array.from(atob(data[2]), c => c.charCodeAt(0)), { httpMetadata: { contentType: data[1] } });
                images[name].marked = marked;
            }
        }
        const note = String(input.note ?? '').trim().slice(0, 20000);
        const file = `feedback-${id}.json`;
        const by = action === 'verdict' ? String(input.by ?? '').slice(0, 80) : undefined;
        await env.BUCKET.put(roundPrefix(key, n) + file, JSON.stringify({ at: now, verdict: input.verdict, note, images, by }));
        const unit = await transact(env, state => {
            const current = state.units[key];
            if (Number(n) !== current.round) throw new Refused(409, `round ${n} is not the last round of ${key}`);
            const moved = step(key, current, action, role, input, now);
            // A round that goes on to the owner has no review yet.
            if (input.verdict !== 'owner') moved.unit.files = moved.unit.files.with(n - 1, { ...moved.unit.files[n - 1], feedback: file });
            comment(moved.unit, feedbackComment(n, input.verdict, note, images, round, origin, key, by));
            return (state.units[key] = moved.unit);
        });
        return json({ key, unit });
    }

    if (MOVES.includes(section) && n === undefined && method === 'POST') {
        const input = await body();
        const unit = await transact(env, state => {
            const moved = step(key, state.units[key], section, role, input, now);
            if (moved.comment) comment(moved.unit, moved.comment);
            return (state.units[key] = moved.unit);
        });
        // After the state write: a land that lost changes no golden shot.
        if (section === 'land') await landGolden(env, key, unit, now);
        return json({ key, unit });
    }
    throw new Refused(404, 'no such path');
}

/** Each image of the last round that names a golden shot becomes that shot. */
async function landGolden(env, key, unit, now) {
    const round = await roundOf(env, key, unit, unit.round);
    const shots = (round?.images ?? []).filter(image => image.golden);
    if (!shots.length) return;
    await transact(env, golden => {
        for (const image of shots) golden[image.golden] = { key: roundPrefix(key, unit.round) + (image.render ?? image.file), view: image.view, clip: image.clip, at: now };
    }, 'golden.json', {});
}

export async function handle(request, env, context) {
    const url = new URL(request.url);
    try {
        const role = await roleOf(request, env);
        if (!role) return new Response('The tune hub needs its password.', { status: 401, headers: { 'www-authenticate': 'Basic realm="TrailView tune", charset="UTF-8"' } });
        // A browser sends the password of this origin with a request that another site started.
        const origin = request.headers.get('origin');
        if (request.method !== 'GET' && request.method !== 'HEAD' && origin && origin !== url.origin) throw new Refused(403, 'a request from another site');
        if (url.pathname.startsWith('/img/')) {
            let key;
            try {
                key = decodeURIComponent(url.pathname.slice(5));
            } catch {
                throw new Refused(400, 'not an image address');
            }
            const object = /^units\/[a-z0-9./_-]+$/.test(key) && !key.includes('..') ? await env.BUCKET.get(key) : null;
            if (!object) throw new Refused(404, 'no such image');
            return new Response(object.body, { headers: { 'content-type': object.httpMetadata?.contentType ?? 'application/octet-stream', 'cache-control': 'private, max-age=31536000, immutable' } });
        }
        if (url.pathname.startsWith('/api/')) {
            const response = await api(request, env, role, url, url.origin);
            if (request.method !== 'GET') {
                const copy = mirror(env, url.origin);
                if (context?.waitUntil) context.waitUntil(copy);
                else await copy;
            }
            return response;
        }
        return env.ASSETS.fetch(request);
    } catch (error) {
        if (error instanceof Refused) return json({ error: error.message }, error.status);
        throw error;
    }
}

export default { fetch: handle };
