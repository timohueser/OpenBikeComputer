# Tune

The system that tunes the look of TrailView region by region, for months: a hub where the owner
sees every region, compares renders with photographs, marks what is wrong and starts the work; a
command for the agents; and a dispatcher that starts their sessions. The rules that a tune changes
are in [`data/trailview/`](../data/trailview/README.md); the engine that draws them is in
[`builder/web/src/lib/trailview/`](../builder/web/src/lib/trailview/README.md). Nothing here is
specific to Europe.

An agent that works on a unit starts with the skill [`tune`](../.agents/skills/tune/SKILL.md), not
here. This page is for changing the system and for running it.

## How it works

- **Unit.** One piece of work: `region/ID` (a ruleset with its subregions and its pack),
  `country/ID` (the national data sources of a country) or `task/ID` (anything else that ends in
  pictures to review).
- **Round.** The pictures and notes that an agent submits. The owner answers on the hub with
  numbered notes and drawn lines on the pictures, and a verdict.
- **Status.** `queued`, `working`, `check`, `review`, `changes`, `approved`, `blocked`, `done`.
  Each says whose turn it is. `queued` and `changes` both wait for an agent; they are two so that
  the tracker shows a unit that is being fixed.
- **Check.** The round of a country has no picture, so the owner does not review it: it waits in
  `check` for a Claude session, which approves it, sends it back with notes, or hands a question
  to the owner (`review`). The owner may review such a round first. The rounds of a region and of
  a task go to the owner.
- **Session.** Each unit names the session that works on it, a label of `agents.json`: Codex for
  a country, Claude for the rest, unless the owner picks another on the hub.
- **One writer.** The Worker is the only code that touches the bucket and GitHub. The status and
  the rounds are in the bucket; each unit has a GitHub issue that the Worker keeps as a copy for
  people: a label `tune:STATUS` and a comment per round and per review.

## Where to start

| Path | What |
| --- | --- |
| `hub/src/units.mjs` | The statuses, who may make each move, and what a move changes |
| `hub/src/worker.mjs` | The service: auth, the API, the bucket layout, the copy to GitHub |
| `hub/src/local.mjs` | The same handler in Node with a folder as the bucket, for tests and a look |
| `hub/site/` | The hub page: static files, no build step. `hub.js` (home, unit pages), `review.js` (the review), `markdown.js` (the notes of a round) |
| `cli.mjs`, `client.mjs` | `obc tune`: a client of the service |
| `catalog.mjs` | The catalog of the hub from the ruleset: regions, countries, packs, outlines |
| `shoot.mjs`, `pictures.mjs` | The spots of a region as pairs of photograph and render |
| `dispatch.mjs`, `agents.json` | The dispatcher, and the session command (`run`) and weekly-usage command (`usage`) of each model label |
| `scope.mjs` | The guard: the branch of a region unit changes only the files of its region, and no branch moves a region id of `data/trailview/ids.json` |
| `spots/` | The spots of each region: a place, a view and, for most, a photograph on Wikimedia Commons |

A spot holds `id`, `name`, `lat`, `lon`, `heading`, `pitch`, an eye height (`eye` in metres above
the ground, or `alt` above sea level; else 1.6 m), optional `date`, `time` and `weather`, and
`photo`: `url`, `credit`, `vfov` (the vertical field of view in degrees) and `roll`.

## Run and test

```sh
obc tune                                   # the commands
node --test tune/hub/test/*.test.mjs tune/test/*.test.mjs                  # the suite tune.hub
node --test tune/hub/test/browser/*.test.mjs tune/test/browser/*.test.mjs  # tune.browser: needs Playwright
node tune/hub/src/local.mjs                # the hub on this machine; the passwords are owner and agent
```

The browser suite takes Playwright from `builder/web/tests/browser` (`npm ci` there), and
`OBC_CHROMIUM` names another Chromium. Its picture tests replace the TrailView shoot script with
one that writes plain pictures, so they need no engine.

## The hub on Cloudflare

The Worker `obc-tune-hub` serves `tune.openbikecomputer.com` from the private bucket `obc-tune`.
A deploy acts on the owner's Cloudflare account: do it with the owner's go-ahead. Wrangler needs
Node 22 or later.

```sh
npm ci --prefix tune/hub
(cd tune/hub && npx wrangler r2 bucket create obc-tune)
(cd tune/hub && npx wrangler secret put OWNER_PASSWORD)   # the owner types it in the browser
(cd tune/hub && npx wrangler secret put AGENT_TOKEN)      # OBC_TUNE_TOKEN of the tune machine
(cd tune/hub && npx wrangler secret put GITHUB_TOKEN)     # fine-grained: this repository, Issues read and write
npm run deploy --prefix tune/hub                           # CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID, as planner/tiles
obc tune catalog                                           # after a change of data/trailview or tune/spots
```

Every path needs a password, the static files too. The password decides the role: only the
owner starts a unit, reviews and changes the session of a waiting unit; only the agent claims,
submits, checks, blocks and lands. The labels `tune`, `group:trailview`, `tune:queued`, `tune:working`, `tune:check`, `tune:review`, `tune:changes`,
`tune:approved` and `tune:blocked` must exist in the repository, and `model:LABEL` for each label
of `agents.json`.

## The tune machine

The machine with the GPU and the baked data runs the sessions. Its settings:

| Setting | Where | What |
| --- | --- | --- |
| `OBC_TUNE_TOKEN` | `~/.config/openbikecomputer/credentials.env` | The agent token |
| `OBC_TUNE_HUB` | `tools/obc.local` | Another hub than `https://tune.openbikecomputer.com` |
| `OBC_TUNE_SHOOT` | `tools/obc.local` | More arguments of `builder/web/tests/browser/trailview/shoot.mjs`, such as `--gpu` |
| `OBC_TUNE_RELEASE` | `tools/obc.local` | The planner catalogue that `shoot` draws without the dispatcher, the one of `tune-1`: `http://127.0.0.1:8720/planner/catalog.json`. `shoot` draws its release with the rules of the unit's checkout in place of the release's (`shoot.mjs --catalog --rules`) |
| `OBC_TUNE_SLOTS` | `tools/obc.local` | The target and the catalogue of each region slot of the dispatcher, `TARGET=CATALOG` apart by spaces, such as `tune-1=http://127.0.0.1:8720/planner/catalog.json tune-2=http://127.0.0.1:8730/planner/catalog.json`. A session gets them as `OBC_TUNE_TARGET` and `OBC_TUNE_SLOT_RELEASE`, which `shoot` reads before `OBC_TUNE_RELEASE`. Name as many slots as `--slots` |
| `OBC_TUNE_WORKTREES` | `tools/obc.local` | Where the worktrees of the units go (default: a folder obc-tune beside the checkout) |

`obc tune dispatch --slots 2 --light 3` runs in the main checkout, in a terminal that stays open.
Each minute it claims the units that wait and starts one session per free slot with the command
of `agents.json`, in a worktree of the unit, which it first brings up to `develop` (a merge that
does not apply is left to the session): regions first, then a unit that has a round before a new
one, then the oldest. A region or a task takes one of the `--slots`, each with a data
target; a country bakes and renders nothing, so it takes one of the `--light` slots, which need
no target. The memory of the machine bounds the slots (a box bake takes gigabytes), not the GPU:
the shoots take turns on it through a lock. It passes `OBC_TUNE_MAIN`, the main checkout, whose
built TrailView page and shoot script `shoot` uses. A region session builds the page in its own
worktree and points `OBC_TUNE_MAIN` there, as the skill says: the stamp bake runs the TrailView
code of the worktree, and the shots must come from the same code. Build a page as the
[TrailView README](../builder/web/src/lib/trailview/README.md) says, against `obc data serve`:
with `VITE_PLANNER_CATALOG=http://127.0.0.1:8720/planner/catalog.json` the page reads the release that `tune-1` serves, and `shoot` needs no data arguments, only `--gpu`. The
release shows one box, so a region's spots need a box of theirs baked and served. A region unit
bakes its boxes to one target, so each slot needs a target of its own and its serve:
`obc data serve tune-1 --port 8720 --detach` and `obc data serve tune-2 --port 8730 --detach`, and
`OBC_TUNE_SLOTS`. `local` and its port 8710 are never a slot: a box would replace what this
computer serves. Both targets have `device = false` in `data/targets.toml`: a box bakes the
planner and the TrailView parts without the device maps, which take most of the time of a box
bake. Without the dispatcher, paste the prompt of a unit from the hub into a session.

## Pitfalls

- The commands of `agents.json` run a session with no permission prompt, as the owner's user.
  The owner chose this. Check both commands on the machine before the first unit: that they use
  the subscription login, and that the session reaches the hub and the GPU lock.
- The dispatcher's output has a line per ended session: its minutes and the login's weekly
  limit before and after. The weekly share moves with every session of that login, so only a
  session that ran alone measures its own cost; a Claude session's log ends with its tokens.
- A dispatcher that starts keeps each session of an earlier one whose process still runs (found
  by its prompt), so a restart neither stops nor doubles a session.
- A session that ends with its unit still `working` goes back to the queue, and the dispatcher
  rests five minutes, then ten, up to an hour: a subscription limit ends every session at once.
  The third such end in a row blocks the unit.
- A session that lacks the data for a step builds a stand-in for it rather than stop. A step that
  cannot work on the tune machine must not be in the skill.
- The field `golden` of a round's image is the id of its spot: `shoot --spot` keeps and orders
  the pictures of a round that is shot box by box with it.
- `shoot` refuses when the rules of the checkout number the regions and places in another way
  than the baked region tiles. A new subregion or a new place in a pack needs a bake first.
- The TrailView camera has one field of view, 60° vertical. A narrower photograph cuts the
  render, so a telephoto pair shows the render enlarged.
- The clock of a view is the wall clock of the Alps (`TIME_ZONE` of `view.ts`). A spot gives its
  time in that clock. A spot never takes today's date: a picture must not change with the
  calendar.
- A pair picture holds a copy of its photograph. The hub shows the credit and links the Commons
  page; the bucket is private.
- After a deploy, two `claim`s of one unit must give one refusal (`onlyIf` of R2).
- The hub owns the labels of a tune issue: it writes the whole set on each change.
- The page loads its typeface from Google Fonts.

## Decisions

- The dispatcher runs no model and holds no context, so it survives a restart, a usage limit and
  a reboot; each session reads one unit from `obc tune brief`.
- No tool compares a round's pictures with earlier ones. A target serves one box, so such a
  comparison would need every landed box baked again first
  ([#4294](https://github.com/timohueser/OpenBikeComputer/pull/4294)).
