OpenBikeComputer is an open-source GPS computer for bikepacking: a device built on the
**nRF54LM20**, a web planner and an iPhone app. [PRODUCT.md](PRODUCT.md) holds the principles that
decide a design question.

## Code

- Look for the simplest system, also when that means replacing what exists. Say so when an
  existing one forces you into verbose or work-around code: large decisions can be reopened.
- Make the smallest change that meets the request. Do not add adjacent features without approval.
- Nothing is deployed to consumers yet, so change formats and data structures without migrations
  or backwards compatibility. The one exception is the settings blob in RRAM: released devices will
  receive firmware updates that change settings, so its versioned codec stays.
- A comment states an invariant, a non-obvious reason or a gotcha, not what the code does or used
  to do.

## Memory

- The `README.md` of each top-level directory holds the gotchas and decisions of that area. Read it
  before you work there. The web planner's interface is in `builder/`, its services are in
  `planner/`, and the map bakers and `obc data` are in `host/`.
- A page states the present and what the code cannot show. Pages, specs and comments hold no date,
  no issue number and no measurement of a past build.
- Do not create a notes, evidence or plans file: GitHub issues are the plan, and the pull request
  is the record of what was measured and tried.

## Verification

- `obc test -p <crate>` is the inner loop. `obc ready` runs the local gates before a push; it
  compares with the local `origin/develop`, so fetch first. CI runs every other suite: do not
  mirror it locally. A surface that is not Rust has its commands in its README.
- Run a command that no task covers with `obc exec`: a raw shell lacks GEOS, the tools of
  `obc.local` and the Cargo target of the checkout.
- Take the smallest sample that answers the question. Before a run over 5 minutes repeats or
  becomes routine, tell the owner what it costs and why it is needed.
- A pull request gets one review round; a re-review covers the delta. Do not break code on purpose
  to demonstrate a test unless the reviewer asks for one specific case.
- Read a red run with `obc ci`: a raw CI log is about a megabyte.

## Limits

- Never print `tools/obc.local` or the files in `~/.config/openbikecomputer/`: they hold secrets,
  and `.claude/settings.json` denies reading them. `obc data setup` shows which credentials are set.
- Publish to production only with a review ID that the owner approved
  (`obc data publish prod --yes --expect ID`), and never run two publications or deployments at
  the same time.
- Ask the owner before you move builds or working data to another machine.
