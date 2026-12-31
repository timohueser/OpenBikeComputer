# TrailView: the first load after a shader change draws broken ground

Found on 2026-12-24 while measuring power, on an untouched build of develop (a9522675e3). It is the open fault of the review of
2026-12-21 ("one load of Engelberg drew no near ground and the far land overhead"), now with a way to repeat it.

**When:** the browser has the page's tiles, stamps and all other shaders cached, and one shader of the first frames
(here `resolve/resolve.wgsl`) is new. That is what a returning visitor has after a deploy that touches such a shader.

**How often:** 5 of 5 such loads broke with only the constant SPREAD changed in the built page (1.25 to 1.2500…).
2 of 2 broke after real rebuilds. A second load of the same page is fine, because macOS keeps the compiled shader, so
every try needs a new constant. 16 loads with an empty shader cache and an empty stamp store were all fine, and so were
all loads with everything cached.

**What it looks like:** [`broken-first-load.jpg`](broken-first-load.jpg). White flat ground at about 1 m of height with plants on
it under the real landscape, or terraces with cliffs of hundreds of metres. It stays until a reload. `requests failed` is 0.

**Files:** `state-of-a-broken-load.json` holds the pages, tiles, origins and node counts of a terraced load; `dump.js` made it.
`cold.mjs` loads builds in turn from a copy of a warm browser profile and tests the ground (`cliffs` in
`../moving-power/rig/page.js`). A good load prints about `15 990 1068`: the largest step, the lowest and the highest ground in metres.

**To repeat**, with the rig of `../moving-power` (its README says how to start it):

1. `./build.sh`, `node rig.mjs &`, `./start.sh new fly` and `./cmd.sh quit` load the page twice at Engelberg in one browser profile.
2. In `prototype/work/`, copy `profile` to `profile-seed` and `builds/new` to `builds/changed`.
3. In `builds/changed/assets/trailview-*.js`, change SPREAD to a value never used before, such as 1.2500001.
4. In this folder, `node cold.mjs 1 changed new` prints about `0 1 1` for the broken load and saves a picture of it in `work/`.
   Both builds must come from one port: the stamp store belongs to the origin.
