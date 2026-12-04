/** The contact form of the site: one POST of the form becomes one e-mail to the owner. Nothing is stored. */

/** The most characters of each field, and the most bytes of the form. A larger form is not read. */
const NAME = 100, EMAIL = 200, MESSAGE = 5000, FORM_BYTES = 32_768;
const ADDRESS = /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/;
const SENT = 'Your message is sent.';

export default {
    async fetch(request, env) {
        // The page reads the answer, so it carries the site's origin; `no-store` keeps the answer out of every cache.
        const say = (status, text) => new Response(text, { status, headers: {
            'content-type': 'text/plain; charset=utf-8', 'access-control-allow-origin': env.ORIGIN, 'cache-control': 'no-store' } });
        if (request.method !== 'POST') return say(405, 'This address takes the contact form of openbikecomputer.com.');
        // A browser names the page that sends a form: a form on another site is refused.
        if (request.headers.get('origin') !== env.ORIGIN) return say(403, 'Send the contact form of openbikecomputer.com.');
        const bytes = request.headers.get('content-length');
        if (bytes === null || Number(bytes) > FORM_BYTES) return say(413, 'The message is too long.');
        const { success } = await env.LIMITER.limit({ key: request.headers.get('cf-connecting-ip') ?? '' });
        if (!success) return say(429, 'Too many messages in a short time. Try again in a minute.');

        const form = await request.formData().catch(() => null);
        const field = name => { const value = form?.get(name); return typeof value === 'string' ? value.trim() : ''; };
        // A person does not see the field `website`. A program that fills it gets the answer of a sent message.
        if (field('website')) return say(200, SENT);
        const name = field('name'), email = field('email'), message = field('message');
        // A control character in the name or the address could start a header line of the e-mail.
        if (!name || /\p{Cc}/u.test(name) || !ADDRESS.test(email) || !message) return say(400, 'Enter your name, a valid e-mail address and a message.');
        if (name.length > NAME || email.length > EMAIL || message.length > MESSAGE) return say(400, 'The message is too long.');
        try {
            await env.MAIL.send({ from: { email: env.FROM, name: 'OpenBikeComputer contact form' }, to: env.TO, replyTo: { email, name },
                subject: `Contact form: ${name}`, text: `${message}\n\n${name} <${email}>` });
        } catch {
            return say(502, 'The message could not be sent. Write an e-mail to the address in the Impressum.');
        }
        return say(200, SENT);
    },
};
