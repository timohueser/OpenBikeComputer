// The statuses of a tune unit and the moves between them. The Worker is the only caller that
// stores a result; the hub page reads the names and the turns.

export const KINDS = ['region', 'country', 'task'];

/** Who acts next in each status. A closed unit is `done`. */
export const TURN = {
    queued: 'agent', working: 'agent', check: 'agent', review: 'owner', changes: 'agent', approved: 'agent', blocked: 'owner', done: 'none',
};

/** The work of the session that claims a unit in this status. */
const PHASE = { queued: 'tune', changes: 'fix', approved: 'land', check: 'check' };
/** Where a unit of this phase waits when its session ends without a result. */
const WAITS = { tune: 'queued', fix: 'changes', land: 'approved', check: 'check' };
/** Where a unit goes after the verdict of the session that checked its round. `owner` hands the round to the owner. */
const VERDICT = { approved: 'approved', changes: 'changes', owner: 'review' };

/**
 * The session label of a unit that names none: Codex searches the sources of a country, and
 * Claude does the rest. The round of a country has no picture for the owner to judge, so a
 * Claude session checks it (`check`) before it lands.
 */
export const sessionOf = (key, unit) => unit?.model ?? (key.startsWith('country/') ? 'astra-high' : 'claude');
/** A unit that ends early this many times in a row is blocked. */
export const ATTEMPTS = 3;

/** An answer that is not a success: the HTTP status and what to tell the caller. */
export class Refused extends Error {
    constructor(status, message) {
        super(message);
        this.status = status;
    }
}

const ROLE = { start: 'owner', model: 'owner', feedback: 'owner', open: 'agent', claim: 'agent', requeue: 'agent', block: 'agent', submit: 'agent', verdict: 'agent', land: 'agent' };

/** The id of a unit, `KIND/ID`, or throws. */
export function unitKey(kind, id) {
    if (!KINDS.includes(kind) || !/^[a-z0-9][a-z0-9.-]{0,63}$/.test(id)) throw new Refused(404, `no unit ${kind}/${id}`);
    return `${kind}/${id}`;
}

const text = (value, name, max = 20000) => {
    if (typeof value !== 'string' || !value.trim()) throw new Refused(400, `${name} is missing`);
    if (value.length > max) throw new Refused(400, `${name} is longer than ${max} characters`);
    return value.trim();
};

/**
 * The unit `key` after `action`, and the comment that its issue gets. `unit` is undefined for a
 * unit that never started. Throws Refused for a role or a status that may not make the move.
 */
export function step(key, unit, action, role, input, now) {
    if (ROLE[action] !== role) throw new Refused(403, `only the ${ROLE[action] ?? 'service'} may ${action}`);
    const status = unit?.status;
    const from = (...statuses) => {
        if (!statuses.includes(status)) {
            throw new Refused(409, `cannot ${action}: the unit is ${status ?? 'not started'}, not ${statuses.map(s => s ?? 'new').join(' or ')}`);
        }
    };
    // Only the session that holds a unit acts on it: one that lost its claim is refused.
    const holder = () => {
        if (input.by !== unit.by) throw new Refused(409, `cannot ${action}: the unit is with "${unit.by}", not "${input.by ?? 'an unnamed session'}"`);
    };
    const next = change => ({ round: 0, attempts: 0, ...unit, ...change, updated: now });
    switch (action) {
        case 'start': {
            from(undefined, 'blocked', 'done');
            const title = input.title ?? unit?.title;
            return {
                unit: next({ status: status === 'blocked' ? WAITS[unit.phase] : 'queued', attempts: 0, reason: undefined,
                    ...(title ? { title: text(title, 'title', 200) } : {}),
                    // A start that names no brief keeps the one of the unit; an empty brief removes it.
                    ...(typeof input.brief === 'string' ? { brief: input.brief.trim() ? text(input.brief, 'brief') : undefined } : {}),
                    model: input.model ? text(input.model, 'model', 40) : sessionOf(key, unit) }),
                comment: status ? `**Started again** by the owner.` : undefined,
            };
        }
        case 'model':
            from('queued', 'changes', 'approved');
            // The unit keeps its place in the queue.
            return { unit: { ...unit, model: text(input.model, 'model', 40) } };
        case 'open':
            if (!key.startsWith('task/')) throw new Refused(403, 'an agent opens only a task; the owner starts a region or a country');
            from(undefined);
            return { unit: next({ status: 'working', phase: 'tune', by: text(input.by, 'by', 80), title: text(input.title, 'title', 200),
                ...(input.brief ? { brief: text(input.brief, 'brief') } : {}) }) };
        case 'claim':
            // `take` moves a working unit to a session whose predecessor is gone.
            if (input.take) from('working');
            else from('queued', 'changes', 'approved', 'check');
            // The dispatcher names the status that it chose the session for: the owner may have moved the unit since.
            if (input.from && input.from !== status) throw new Refused(409, `cannot claim: the unit is ${status}, not ${input.from}`);
            if (status === 'check' && input.by === unit.by) throw new Refused(409, 'cannot claim: the session that wrote a round does not check it');
            return { unit: next({ status: 'working', phase: input.take ? unit.phase : PHASE[status], by: text(input.by, 'by', 80) }) };
        case 'requeue': {
            from('working');
            const attempts = unit.attempts + 1;
            if (attempts >= ATTEMPTS) {
                const log = String(input.log ?? '').trim();
                const reason = `The session ended ${ATTEMPTS} times without a result.${log ? `\n\n${text(log, 'log', 4000)}` : ''}`;
                return { unit: next({ status: 'blocked', attempts, reason }), comment: `**Blocked.** ${reason}` };
            }
            return { unit: next({ status: WAITS[unit.phase], attempts }) };
        }
        case 'block': {
            from('working');
            holder();
            const reason = text(input.reason, 'reason', 4000);
            return { unit: next({ status: 'blocked', reason }), comment: `**Blocked** by ${unit.by}.\n\n${reason}` };
        }
        case 'submit':
            from('working');
            holder();
            if (unit.phase === 'land') throw new Refused(409, 'cannot submit: the unit is approved and waits to land');
            if (unit.phase === 'check') throw new Refused(409, 'cannot submit: this session checks a round and ends with a verdict');
            return { unit: next({ status: key.startsWith('country/') ? 'check' : 'review', round: unit.round + 1, attempts: 0 }) };
        case 'verdict': {
            from('working');
            holder();
            if (unit.phase !== 'check') throw new Refused(409, 'cannot give a verdict: this session does not check a round');
            if (!Object.hasOwn(VERDICT, input.verdict)) throw new Refused(400, 'verdict is approved, changes or owner');
            // What the owner must decide stays on the unit until the owner's review.
            return { unit: next({ status: VERDICT[input.verdict], attempts: 0, reason: input.verdict === 'owner' ? text(input.note, 'note', 4000) : undefined }) };
        }
        case 'feedback':
            // The owner may review a round before its check starts.
            from('review', 'check');
            if (input.verdict !== 'changes' && input.verdict !== 'approved') throw new Refused(400, 'verdict is changes or approved');
            return { unit: next({ status: input.verdict, attempts: 0, reason: undefined }) };
        case 'land':
            from('working');
            holder();
            if (unit.phase !== 'land') throw new Refused(409, 'cannot land: the owner has not approved the last round');
            return { unit: next({ status: 'done', attempts: 0 }), comment: `**Landed** by ${unit.by}.` };
        default:
            throw new Refused(404, `no action ${action}`);
    }
}
