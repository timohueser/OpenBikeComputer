import assert from 'node:assert/strict';
import test from 'node:test';
import worker from '../src/worker.mjs';

const ORIGIN = 'https://site.test';

/** The Worker's bindings: `sent` takes each e-mail, and `allow` is the answer of the rate limit. */
function environment({ allow = true, fail = false } = {}) {
    const sent = [];
    return { sent, ORIGIN, FROM: 'contact@site.test', TO: 'owner@site.test',
        LIMITER: { limit: async () => ({ success: allow }) },
        MAIL: { send: async message => { if (fail) throw new Error('refused'); sent.push(message); } } };
}

/** One form from the page of `origin`; the answer's status and text. */
async function post(env, fields, origin = ORIGIN) {
    const body = new URLSearchParams(fields).toString();
    const response = await worker.fetch(new Request('https://contact.test/', { method: 'POST', body,
        headers: { origin, 'content-type': 'application/x-www-form-urlencoded', 'content-length': String(body.length), 'cf-connecting-ip': '192.0.2.1' } }), env);
    return { status: response.status, text: await response.text(), origin: response.headers.get('access-control-allow-origin') };
}

const form = { name: ' Ada Rider ', email: 'ada@example.org', message: 'Does the device float?\nSecond line.', website: '' };

test('a form of the site becomes one e-mail to the owner, with the sender as the reply address', async () => {
    const env = environment();
    assert.deepEqual(await post(env, form), { status: 200, text: 'Your message is sent.', origin: ORIGIN });
    assert.deepEqual(env.sent, [{ from: { email: 'contact@site.test', name: 'OpenBikeComputer contact form' }, to: 'owner@site.test',
        replyTo: { email: 'ada@example.org', name: 'Ada Rider' }, subject: 'Contact form: Ada Rider',
        text: 'Does the device float?\nSecond line.\n\nAda Rider <ada@example.org>' }]);
});

test('a form that the owner cannot answer, or that could change the e-mail, sends nothing', async () => {
    const env = environment();
    for (const fields of [{ ...form, email: 'ada@example' }, { ...form, email: 'ada@example.org\nBcc: all@example.org' }, { ...form, name: 'Ada\r\nBcc: all@example.org' },
        { ...form, message: ' ' }, { ...form, message: 'x'.repeat(5001) }]) assert.equal((await post(env, fields)).status, 400);
    assert.equal((await post(env, form, 'https://other.test')).status, 403);
    assert.equal((await post(env, { ...form, message: 'x'.repeat(40_000) })).status, 413);
    assert.equal((await worker.fetch(new Request('https://contact.test/'), env)).status, 405);
    assert.deepEqual(env.sent, []);
});

test('a program that fills the hidden field gets the answer of a sent message, and no e-mail goes out', async () => {
    const env = environment();
    assert.deepEqual(await post(env, { ...form, website: 'https://spam.test' }), { status: 200, text: 'Your message is sent.', origin: ORIGIN });
    assert.deepEqual(env.sent, []);
});

test('the rate limit and a failed send each answer with what to do', async () => {
    assert.equal((await post(environment({ allow: false }), form)).status, 429);
    const failed = await post(environment({ fail: true }), form);
    assert.equal(failed.status, 502);
    assert.match(failed.text, /Impressum/);
});
