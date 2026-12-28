# Docs

The public site, openbikecomputer.com: the landing page with the live device demo
(`index.html`), the guide (`content/`, published at `/docs/`), the blog (`content/blog/`,
published at `/blog/`) and the legal pages. `testing.md` is not a site page: it explains the
test plan of the repository.

Not here: the web planner at `/plan/` (`builder/web`; the deploy copies it in), the byte
contracts (`specs/`), and the code of the landing-page demo (`sim/web-demo`).

## Where to start

| Path | What |
| --- | --- |
| `build_docs.py` | Renders the guide and the blog, and checks the links. Python standard library only. Its docstring lists the supported Markdown. |
| `content/nav.json` | The sections, order and titles of the guide. A page is published only if this file lists it. |
| `content/` | The guide pages and, under `blog/<slug>/`, the posts. |
| `templates/`, `assets/` | The page shells, the shared header `_sitehead.html`, the CSS, the fonts, and the diagrams in `assets/diagrams/`. |
| `assets/theme.css`, `assets/parts.css` | The tokens and the parts that the site shares with the planner: a change shows on both. [The look](../builder/README.md#the-look) has their rules. |
| `index.html`, `Trunk.toml` | The landing page and the site build. Trunk runs `build_docs.py` first, then builds `sim/web-demo` to WebAssembly. |
| `assets/assembly/` | The exploded view of the landing page: one render per layer, from the Fusion assembly and the KiCad boards. No build makes them. |
| `wrangler.toml`, `_headers` | The host: a Cloudflare Worker with static assets and no script, and its cache rules. |
| [BLOG.md](BLOG.md) | How to write a post: scaffold, images, the `compare` and `model` fences. |
| [contact/](contact/README.md) | The Cloudflare Worker that turns the form of the contact page into an e-mail. The site build does not publish it. |
| [testing.md](testing.md) | Test routes, `suites.toml` and CI artifacts. |

## Run and test

```sh
obc check-docs                               # python3 docs/build_docs.py --check-links
python3 docs/serve.py "$PWD/docs" 8090       # then open http://127.0.0.1:8090/docs/
trunk serve --config docs/Trunk.toml         # the whole site with the live demo, on :8080
```

`serve.py` does not build the landing-page demo. `obc site` builds the web planner, not this site.

`--check-links` checks the links between rendered pages, including each `#fragment`. It does not
see `src:` links or pages that `nav.json` leaves out; `tools/check_paths.py` checks those, and
the relative links of every other Markdown file.

`.github/workflows/deploy-site.yml` deploys the Worker `obc-site` on a push to `develop`: this
site and the web planner under `/plan/`. It uses the secret
`CLOUDFLARE_SITE_TOKEN`, an Account API token with two policies (Entire Account: Workers Scripts
Edit; `openbikecomputer.com`: Workers Routes Edit), and the variable `CLOUDFLARE_ACCOUNT_ID`.
The token page of a user token cannot hold both policies. The suite `ci.docs` runs
`obc check-docs`; `web.demo-browser` tests the landing page.

Zone settings of the site that `wrangler.toml` does not hold; check them after an account change:

- Always Use HTTPS on. A custom domain of a Worker answers plain HTTP without it.
- Email Address Obfuscation off. It would rewrite the address of the Impressum and add a script.
- `www` is a proxied CNAME to the apex, and the redirect rule "www to the apex" sends it with 301
  to `https://openbikecomputer.com` with the path and the query.
- Workers Caching off. It bills each request for a static file.

Wrangler does not replace the DNS records that conflict with the custom domain, also in CI: the
deploy fails with error 100117. Delete the records, then attach the domain through the API at once.

## Writing a guide page

- A page explains how a part of the product works and why. Byte and wire contracts stay in
  `specs/`: link the spec, do not restate its tables. Build and run instructions stay in the
  README next to the code.
- Link to code with `[text](src:path)`, never a line number. The link goes to the file on
  `develop`.
- Check every technical claim against the current source.
- The tables of `content/software/data-sources.md` come from `data/sources.toml` through
  ```` ```sources ```` fences. Change the registry, not the page.
- A change to the public docs is its own `docs:` commit.

## Diagrams

Diagrams are SVG assets in `assets/diagrams/`. Use a relative
`<img src="..." alt="..." data-inline-svg>` tag. The renderer embeds the asset in the page.
Screen captures and hardware renders use normal image tags.
Follow the existing diagrams in [formats](content/software/formats.md) and
[ui](content/software/ui.md): a 720-unit viewBox, the `d-*` classes, forest for structure,
coral for the hot path, amber for rider or route emphasis, colour never the only distinction.
Every SVG has an `aria-label`, a caption outside the drawing, and a `diagram-scroll` wrapper with
`--diagram-width` set to its viewBox width. The card decides the size, with a container query on
`figure.fig` in `assets/docs.css`: a card wider than 600 px scales the diagram to fit, a narrower
one keeps the drawn width, scrolls and shows the hint. Do not use a window breakpoint: with the
contents list beside the text, the column of a wider window can be the narrower one. After a
change, check the rendered page at desktop and phone width.

## Gotchas

- `docs/docs/` and `docs/blog/` are build output. Each build deletes them. Their `.gitkeep`
  files must stay, because Trunk resolves its watch-ignore paths before the build hook runs.
- A `nav.json` entry with no file gives a warning, not a failure.
- Raw HTML passes through only when the tag starts at column 0.
- Every published URL is relative. The deploy fails on a baked-in site path and serves the
  artifact under a deep prefix to prove it. Only the head of the landing page names the origin:
  the canonical link, the share-card tags and the site-name data.
- `_headers` makes a file `immutable` for a year. Only a file with a content hash in its name may
  match a rule there: a fixed name would stay stale in the browsers for a year. Every other file
  is asked for again on each visit; HTML pages carry no ETag, so they come whole each time.
- The host sends no COOP or COEP headers, so no page has `SharedArrayBuffer`.
- The host sends `text/plain` without a charset. A text file with non-ASCII
  characters needs a `Content-Type` rule in `_headers`.
- Trunk publishes only what `index.html` names with a `data-trunk` `copy-file` or `copy-dir`
  link. A new file of the landing page needs one.
- A folder without its slash, and `index.html`, redirect with 307 to the folder with its slash.
- A blog post needs `title:` and an ISO `date:` in its front matter, or the build stops.
- The renderer gives each heading its slug as an `id`. A raw HTML element with the same `id`
  loses to the heading in `getElementById`.
- The site opens light whatever the system prefers. It shares the `obc-theme` key with the
  planner, which alone offers a "system" look; the site reads a missing value as light.
- The button hints of `index.html` (`HINTS`) are keyed by screen name. A dev-time check of the
  page compares them with `obc_demo_screens`, as it does for the scenarios.
- The demo controls send Select and Back as button edges (`down:`, `up:`, `cancel:`). The app's
  own recogniser decides between a tap and a hold and fills the hold bar. The page times only
  the pressed look; a press timed in the page never fills the bar.
- The guided demo presses the keys and housing buttons it uses. A control lets go only of a press
  it made itself: a pointer that leaves it must not release a key that the guided part holds.
- The device pictures of the root README (`assets/device/`) are not UI frames, so no one
  command renders them again. They come from `obc sim` runs with `--at`, `--heading` and
  `--script-after`: the `map` and `statistics` frames start off route, and on the Grimsel route
  the Climb screen takes over after about five minutes of replay.

## Decisions

- The renderer uses only the standard library, so the site build cannot fail on a missing
  package and the Trunk hook runs anywhere.
- The landing-page demo is the firmware render path compiled to WebAssembly. Each push rebuilds
  it, so the site never shows a stale screenshot.
- The demo is most of the weight of the landing page, so it downloads when a visitor starts it.
  Until then the page shows a real frame of the device. `Trunk.toml` replaces the script and the
  preload of Trunk for this. Its loader is a plain `<script>`: a module script runs only after the
  page is parsed, and a `#demo/<id>` link asks for the demo before that.
- One deploy, from `develop` only. Two deploying branches would fight over one Worker.
- The host is a Worker with static assets, not GitHub Pages: a request for a file is free, has no
  monthly limit, and is still served when the Workers spending limit is reached. Pages cached
  every file for ten minutes and sent gzip only.
- Relative URLs only, so a move to another domain or path costs a DNS record.
- The header is one shared partial, so the guide and the blog cannot differ.
- The `compare` and `model` blocks work without JavaScript; the script only improves them.
- The privacy notice states what the code does: the site Worker and the contact
  Worker keep no logs or traces at Cloudflare. A change of what a host receives or keeps changes
  the code or both notices, `content/privacy.md` and `content/datenschutz.md`, in a `docs:` commit.
