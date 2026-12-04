# Contact form Worker

The Cloudflare Worker behind the form of [`docs/content/contact.md`](../content/contact.md), at
`contact.openbikecomputer.com`. One POST of the form becomes one e-mail to the address `TO` of
`wrangler.toml`, with the sender as the reply address. It stores nothing and writes no logs.

It takes a form only from the page of `ORIGIN`, at most three a minute from one client address, and
drops a form whose hidden field `website` is filled. The answer is plain text: the page shows it, and
a browser without scripts shows it as a page.

## Test

```sh
npm test --prefix docs/contact                       # Node only, nothing to install
cd docs/contact && npx wrangler dev                  # the Worker on this computer; no e-mail leaves it
```

## Deploy

Once, in the Cloudflare dashboard of the account:

1. Onboard `openbikecomputer.com` to Email Service for sending, so that `FROM` can send.
2. Add the address `TO` as a destination address and confirm the e-mail that Cloudflare sends to it.
   The binding `MAIL` can send to this address only.

Then, with `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` as for `planner/tiles`:

```sh
npm ci --prefix docs/contact && npm run deploy --prefix docs/contact
```

The custom domain comes with the deploy. Send the form on the site once: the answer "Your message is
sent." and the e-mail in the mailbox prove the two dashboard steps.
