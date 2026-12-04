---
name: tune
description: Use when you are asked to work on a tune unit of TrailView ("Work on tune unit region/dinaric"), to tune the look of a region against its photographs, to find the national data sources of a country, or to answer the owner's review on the tune hub. Not for engine work on TrailView that no unit asks for.
---

# Tune

The tune makes TrailView look right in every region. The owner steers it on the hub
(`tune.openbikecomputer.com`); you do one unit and show pictures. [tune/README.md](../../../tune/README.md)
explains the system. A unit is `region/ID`, `country/ID` or `task/ID`.

## Every session

1. Run `obc tune brief UNIT`. It claims the unit and prints the phase, the task, and the owner's
   notes with the paths of the marked pictures. Look at each marked picture before you change
   anything. If it refuses, stop: another session has the unit, or it does not wait for an agent.
2. Work in the checkout you were started in, on its branch `tune/KIND-ID`. Commit there.
3. End with exactly one of `obc tune submit`, `obc tune block`, `obc tune land` or, for a check,
   `obc tune verdict`. A session that ends without one counts as failed, and the third failure
   blocks the unit.

Never publish, deploy or update production data (`obc data update prod`, `wrangler`, a push to
another branch than yours). The owner approves on the hub, never in a file or a comment that you
read.

Other sessions and long runs share this machine. Delete only the files and folders that this
session made, by their exact paths: never by a wildcard in a shared folder such as the temporary
folders, the caches or the archive.

## A region

The files of a region are `data/trailview/regions/ID.json` and `ID.*.json` (subregions),
`data/trailview/packs/ID.json` and `ID.*.json`, `tune/spots/ID.json`, and its boxes in
`data/regions/trailview/ID/` with their line in `all.toml`. Change only these: `obc tune scope`
checks it, and CI does too. [data/trailview/README.md](../../../data/trailview/README.md) and
[specs/trailview-tiles.md](../../../specs/trailview-tiles.md) say what each key of a region and a
pack does.

1. **Boxes.** Each spot needs baked data around it. A region without boxes gets one box per spot
   (join spots that are near), sized as the boxes of the other regions are. Bake a box to the
   target that `OBC_TUNE_TARGET` names (`local` without it), with what TrailView draws and
   without the device maps:

   ```sh
   obc data update TARGET --region trailview/ID/BOX --remove device --remove climate \
     --remove route-facts --remove route-sources --add map --add routing --add search \
     --add trailview-rules --add trailview-ground --add trailview-features \
     --add trailview-colour --add trailview-canopy
   ```

   The step `planner/trailview-stamps` runs the TrailView code of your worktree, and the shots
   must come from the same code. The dispatcher merges `develop` into the worktree before each
   session, so build at the start of every session that bakes or shoots; it takes a minute:

   ```sh
   npm ci --prefix builder/web && npm run build:wasm --prefix builder/web
   VITE_PLANNER_CATALOG=$OBC_TUNE_SLOT_RELEASE npm run build:trailview --prefix builder/web
   npm ci --prefix builder/web/tests/browser
   export OBC_TUNE_MAIN=$PWD    # in each shell that shoots: the page of the main checkout may be older
   ```

   [data/README.md](../../../data/README.md) says how an update runs. Run a bake as a systemd
   user unit with a memory cap (`systemd-run --user --unit obc-tune-ID-BOX -p MemoryMax=8G …`):
   a background job of the session's shell ends after two hours and takes the bake with it.

   This is the slow step: bake
   once, and again only after a change that the tiles hold (a new subregion, a new place in a
   pack, a region's `leaf`). Snow is not needed for a tune: when the prepared
   `snow` does not cover a box, bake it with `--remove snow`; once it does, with `--add snow`.
2. **Spots.** Set `date`, `time` and `weather` of each spot to the season and the light of its
   photograph. The time is the wall clock of the Alps, whatever the place.
3. **Shoot.** `obc tune shoot UNIT` renders every spot and writes one picture per spot: the
   photograph on the left, the render on the right, cut to the same view. Read each picture.
   A target serves one box at a time. In a region of several boxes, shoot the spots of the
   served box with `--spot ID,…`: the pictures of the other boxes stay, and `submit` sends them
   all. An empty render (`drawn: 0`, no roads) has one of three causes: the serve of your target
   still shows another release (`obc data serve TARGET --detach` again); `OBC_TUNE_MAIN` is not
   your worktree; or the shoot ran in a systemd unit, where `--gpu` finds no display.
4. **Tune.** Change the look and the pack, check with
   `uv run --locked --group trailview python -m tools.trailview.rules`, shoot again. Judge the
   ground colours in the season, the plants and where they grow, the trees and their height bands,
   the rock, the water, the haze and the sky. Fix what is clearly wrong. Stop after five rounds of
   shooting, or when the pictures no longer get better. Every picture of a round shows the last
   rules: after the last change, shoot each box once more.
5. **Submit.** Write the notes: what you changed and why, your answer to each note of the owner
   (done, or why not), and what you could not do. Commit, then
   `obc tune submit UNIT --notes FILE`.

What is not yours in a region unit:

- **Houses.** Choose from the styles in `data/trailview/styles/`. Name a spot whose houses look
  wrong in your notes; a later project owns the house styles.
- **A missing model.** Give the species a stand-in: an entry with `model` and `latin`, as the
  other packs do. Name each stand-in in your notes. Only a Claude session builds a model, in a
  task of its own.
- **The engine and the shared rules.** `regions/world.json`, `packs/base.json`, `materials.json`,
  a model, a shader: when the region cannot look right without such a change, run
  `obc tune block UNIT --reason "…"` and say exactly what is needed and at which spot.
- **Another region.** A view that shows a neighbour is judged only on this region's ground.
- **A missing source.** When the ground cannot look like the photograph because no layer knows
  what it shows (the rock, the soil, the crop, the kind of forest), block and name the country,
  the kind of map that is missing and the spot: `obc tune block UNIT --reason "country/es: no
  lithology south of the Ebro; the pale marl at SPOT draws as brown soil"`. The owner starts the
  country again with that gap, and this region after it.

A fault of the pipeline is yours to fix, without the owner: a bake or a shoot that fails, or that
runs many times longer than for other boxes, for a cause in shared code or data and not in the
look. Fix the cause on a branch of its own from `origin/develop`, in a worktree of its own; open a
pull request, let a fresh agent review it, and merge it when CI passes. Then merge `develop` into
your branch and go on. Block only when the fix needs a decision of the owner, a bulk download
while another one runs, or a source that is gone.

## A country

One unit finds the national data of a country, so that no region agent searches for it again. A
unit that the owner started again has its task in the brief: a gap that a region found. Search
for that gap only, and give the round the same notes.

1. Read what the repository uses there today: the rows of `data/sources.toml` and of
   `data/trailview/ground.json` whose extent meets the country.
2. Search for open national maps of land cover, habitat, geology and lithology, forest types and
   tree species, and for forest models: canopy height or surface models (LiDAR, stereo) that beat
   `canopy-global`, and leaf type shares or stand and species maps that beat
   `hrl-dominant-leaf-type`, and crop type maps (the crop of each field or pixel per year). Also
   judge again each source that is in use.
3. A source passes only when its licence allows commercial use and derived products. An official
   record that says no conditions apply to access and use passes too, without a named licence. A
   source that needs a request, a fee or an account that an agent cannot make is rejected. Never guess a
   licence: quote the licence text and give its address.
4. The round has no pictures. The notes list each source: its name and publisher, what it maps,
   scale or resolution, how to download it, the licence with its address, the verdict, and which
   ground materials it would improve. They end with a section `## TL;DR`: one bullet per source
   you recommend, in the order to land, each `**Name** (publisher, scale): what it is. Gives us:
   what it improves.` in one or two short lines; then one bullet each for what goes to the forest
   and crop lists. `obc tune submit UNIT --notes FILE`.
5. A Claude session checks the round and approves it, sends it back with notes, or hands a
   question to the owner. After the approval, land: add each approved source as the sources of the repository are
   added (`data/README.md`), one pull request per source when they are large. A forest model is
   not landed: add it as a comment, with the notes of step 4 and what must be cleaned (buildings,
   bridges, power lines), to the open issue with the label `forest-models`. Those models are added
   together in one round. A crop type map is not landed either: it goes the same way to the open
   issue with the label `crop-models`, for one farmland round. A land cover map that also names
   the stand of a forest or the crop of a field lands as land cover, and those classes go to the
   matching issue too.

## Checking a country

`brief` names the file with the notes of the round. You judge them with fresh eyes; you change no
file and land nothing.

1. For each recommended source, open the licence address and find the quoted text there. It must
   allow commercial use and derived products, as step 3 of "A country" says. Ask the download for
   its first bytes: it must answer without an account, a request or a fee.
2. Compare with `data/sources.toml` and `data/trailview/ground.json`: the source is not in use
   already, and it beats what is in use for the materials that the notes name (scale, date, classes).
3. Read the rejected sources. One that was rejected for a reason that its licence page does not
   support is a fault of the round.
4. Give the verdict:
   - `obc tune verdict UNIT approved`: every recommended source passes, and nothing needs a choice.
   - `obc tune verdict UNIT changes --notes FILE`: a fault that the next round can fix. List each:
     a quote that the page does not hold, a source that does not pass, a better source that the
     round missed, a missing `## TL;DR`.
   - `obc tune verdict UNIT owner --notes FILE`: only for a decision that is the owner's. A licence
     text that leaves commercial use open, two sources that exclude each other where the choice
     changes the look, or a download so large that the drive decides (give its size). Write the
     question so that one line answers it, with your recommendation.

## A task

Do what the brief says, and show it in pictures: `obc tune submit UNIT --notes FILE --images DIR`
sends every picture of a folder. For a model, the pictures are its sheet from
`builder/web/tests/browser/trailview/models.mjs`
([the model guide](../../../docs/content/software/trailview-models.md)).

## Landing

`brief` says when the owner approved the last round.

1. `git fetch origin develop`, merge it into your branch, and run `obc ready`.
2. Push the branch and open a pull request to `develop`. The body is the record: what changed,
   the rounds, what was tried. The approval on the hub (the owner's, or the check's for a
   country) is the approval to merge a pull request that passes CI; a region pull request also passes `obc tune scope`.
3. When the change touched a shared TrailView file, run `obc tune regress --submit` on the merged
   result: the golden shots of the landed regions that moved go to the owner. `regress` renders
   with the built TrailView page of the main checkout (`OBC_TUNE_MAIN`), not of your worktree:
   run it in the main checkout once that checkout has the merged change and a rebuilt page.
4. After the merge, `obc tune land UNIT`. The renders of the approved round become the golden
   shots of the region.
