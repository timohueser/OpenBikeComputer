# Operator page

The page of `obc data` on one machine. `obc data ui` builds it and serves it on
`http://127.0.0.1:8700/`. The page acts only through `POST /api/cli`, which runs
`obc data --json ARGS` on that machine, and each action shows its command. Keys, a clean and
the deploys are commands of a terminal: the notice of Data shows the command of each key. The
[data contract](../../../../../specs/obc-data-cli.md#the-page) defines the route and its checks.

Its screens are Data (`Data.svelte`: what a bake of an area reads, and `obc data get` of what it
lacks), Bake and Releases, and the view of one run (`#/runs/ID`). Data and Bake name the same
road data day to the engine (`roadDay` in `lib/data/screens.ts`).

## Run

From the repository root:

```sh
obc data ui              # build the page, then serve it until Ctrl-C
obc data open HOST       # the page of the machine HOST, through an SSH tunnel at http://localhost:8701/
```

`obc data ui` needs Node and `npm ci` in `builder/web`. It refuses a request from another page,
and it runs only the commands that the page uses. A command runs to its end also when the page
stops waiting for it.

A systemd unit for `obc data ui` starts `tools/obc data ui`, so that `tools/obc.local` loads, and
sets `KillMode=process`, so that a restart of the page does not stop the runs that it started.

## Develop

From `builder/web`, while `obc data ui` runs:

| Command | Action |
| --- | --- |
| `npm run dev -- --mode data` | Serve the page at `http://localhost:5173/data.html`; `/api` goes to port 8700 |
| `npm run build:data` | Build `dist/data/` |
| `npm run check` | Check the types |
| `npm test` | Run the component tests |
| `npm run test:data --prefix tests/browser` | Check each screen at 390 px; the test answers `/api/cli` |

`test-support/data/` has an example of each JSON that the page reads. `cargo test -p obc-data`
checks each one against the schema of its command; a new example also needs a line in that test.
