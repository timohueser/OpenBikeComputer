OpenBikeComputer is an open-source GPS computer for bikepacking: a device built on the
**nRF54LM20**, a web planner and an iPhone app. [PRODUCT.md](PRODUCT.md) holds the principles that
decide a design question.

The software must feel obvious, to the rider and to the next developer. Look for the change that
makes a reader think: "I did not know that this could be so simple." Never preserve complexity
because it already exists.

## Coding preferences

- Make the smallest change that meets the request. Do not add adjacent features without approval,
  and justify a large addition: this codebase must not grow out of control.
- Say so when a system that we built forces you to write verbose or work-around code. Large
  architectural decisions can be reopened.
- Prefer small modules with clear boundaries to one that keeps growing.
- Nothing is deployed to consumers yet, so change formats and data structures freely, without
  migrations or backwards compatibility. The one exception is the settings blob in RRAM: released
  devices will receive firmware updates that change settings, so its versioned codec stays. It may
  be simplified, never deleted.
- A comment states an invariant, a non-obvious reason or a gotcha. It never says what the code
  plainly does, what it used to do, or which issue changed it.
- Write focused tests. Before you remove a redundant test, check that a retained test fails for
  each behavior the removed test asserts: running the same code does not establish coverage.

## Memory

The `README.md` of each top-level directory is the memory of that area. Read it before you work
there. The READMEs further down hold the build, flash and run instructions of their code.

- The interface of the web planner is in `builder/`; `planner/` holds only its services. The map
  bakers and `obc data` are in `host/`.
- The board image, the bootloader, the sensor simulator, the fuzz targets and the M33 profile are
  Cargo roots of their own: a command on the root workspace does not reach them.
- A page holds what the code cannot show, and states the present. A page, a comment, a guard, a
  spec and a guide page hold no date, no issue number and no measurement of a past build. A page
  may link the pull request that made a decision.
- Do not create a notes, evidence, scratch or plans file. GitHub issues are the plan. The pull
  request is the record: what happened, what was measured, what was tried. Search git history and
  pull request bodies when you need the past.
- A pull request may end with a `Learned:` section: what the next agent should know. A weekly job
  (`tools/dream/`) reads it and keeps the area pages current.
- A rule is a check, or it is one sentence in a page. A number in a gate says where it came from:
  measured on a named build, or chosen by the owner for a stated reason.
- Before a large change, the plan is in its issue and a fresh reader reviews it there (the skill
  `plan-review`).

## Build and verification

- Run `obc` inside the task's checkout and check the printed root: elsewhere it uses the installed
  checkout. `obc help TASK` describes a task.
- Verify a change with two commands:

  ```sh
  obc test -p <crate>   # the inner loop: one package's tests, then its doctests
  obc ready             # before a push: the local gates of the change
  ```

  `obc ready` compares with the local `origin/develop` and counts untracked files, so fetch first.
  It prints each gate it runs or skips, with the reason. CI runs every other suite; do not mirror
  it locally. [docs/testing.md](docs/testing.md) explains the gates and the plan.
- Run a command that no task covers with `obc exec`: a raw shell lacks the tools of `obc.local`,
  GEOS and the Cargo target of the checkout.
- For a non-Rust surface, run that surface's own command from its README. Select whole suites,
  never single tests.
- Prove claims with tests and measurements, and take the smallest sample that answers the
  question. Do not repeat a run of minutes without a reason. Before a run over 5 minutes becomes
  routine or repeats, report to the owner what it costs and why it is needed.
- Report the exact checks run and left out.
- `obc clean` frees disk space: old test scratch and old artifacts in `$CARGO_TARGET_DIR`. Read its
  dry run before `--apply`.
- Obtain explicit owner permission before offloading builds or working data to another machine to
  bypass local memory or disk limits.
- Never print `tools/obc.local` or the files in `~/.config/openbikecomputer/`: they hold operator
  settings and secrets. List the names with `grep -oE '^\s*(export\s+)?[A-Za-z0-9_]+=' FILE`.
- Production: publish only with a review ID that the owner approved
  (`obc data publish prod --yes --expect ID`), and never run two publications or deployments at
  the same time. [data/README.md](data/README.md) has what follows a production update.

## Reviews

- A pull request gets one review round; a re-review covers the delta. Do not demonstrate a test
  against deliberately broken code unless the reviewer asks for one specific case.
- Read a red run with `obc ci` and a pull request with `obc pr list|view|body|comments|checks`.
  A raw CI log is about a megabyte, and a whole `gh` answer is large too: select `--json` fields.
