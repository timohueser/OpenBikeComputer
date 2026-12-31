# TrailView: less power while the view moves

A prototype of 2026-12-24. The change is the commit 0f174de680 of this branch (12 files). This folder holds what was measured and
the tools. The branch never merges: the owner decides first whether TrailView gets one of the variants, and which.

## Look at it

    npm run build:trailview --prefix builder/web      # needs the bridges, see builder/README.md
    cd prototype/moving-power/viewer
    clang -O2 -fblocks -framework CoreFoundation -framework IOKit -lIOReport meter0.c -o meter0      # only for the watts
    node serve.mjs

- http://127.0.0.1:9550/ : keys 1 to 5 switch the variants while the view moves. The place buttons fly by themselves, a
  drag or a key takes over. The number is the graphics chip's watts, with every other program that uses it.
- http://127.0.0.1:9550/stills/index.html : the same moment of a movement in each variant.
- `trailview.html` of a build of this branch takes `moving=0.5`, `shows=2` and `rate=30` in its address. The planner is not wired.

## The variants

Watts of the graphics chip, M1 Pro, window of 1512 x 858 at ratio 2, 5 to 6 s each, three or four rounds in alternating
order. An idle chip takes about 0.5 W.

| | Valley flight | Forest road, walking | Turning on a summit |
|---|---|---|---|
| 1 Today | 12.1 | 8.7 | 11.0 |
| 2 Fewer pixels (render scale 0.5, not 0.7) | 9.6 (-21 %) | 7.3 (-16 %) | 8.9 (-19 %) |
| 3 Every 2nd picture drawn | 8.0 (-34 %) | 6.5 (-26 %) | 7.4 (-33 %) |
| 4 Both | 6.8 (-43 %) | 5.5 (-37 %) | 6.2 (-44 %) |
| 5 30 pictures a second | 6.6 (-45 %) | 5.3 (-39 %) | 5.9 (-46 %) |

The browser's processor work falls too. With it, variant 3 saves 2.7 to 4.6 W of the 27 W that the whole Mac took in the
indoor ride's test: about a tenth when walking and a sixth in flight (an estimate, not a battery run).

All GPU passes as a sum, ms per second, in the order 1 to 5: valley 1660, 1217, 913, 700, 837; road 1463, 1005, 825, 629, 758;
summit 1421, 1100, 771, 644, 731.

Sharpness while moving, as the share of the finished picture's finest detail: today 76 to 84 %, variant 3 78 to 86 %,
render scale 0.5 61 to 75 %.

From the start of a frame until its picture is ready, valley, median: today 46 ms, variant 3 6 ms, 30 a second 22 ms.

**The indoor ride** at its smaller canvas (2012 x 1142), forest road: 30 a second as now 2.9 W, 60 a second 6.1 W, variant 3
(60 shown, 30 drawn) 4.2 W. So variant 3 would make the ride smoother, not save more: the ride's own settings already do.
Its cars and moving water would step 30 times a second while the view glides at 60: not tried.

## Where the power goes

The watts that one part adds to an empty frame, today's settings, one round each, so rough (`rig/weigh.sh` repeats it). The walk
is another one than the forest road above and took 11.4 W in all.

| | Valley flight | A walk |
|---|---|---|
| Colouring the ground, per pixel | 7.4 | 4.8 |
| Water, structures, pieces of roads and houses | 0.7 | 4.3 |
| Plants, with their placing | 1.4 | 1.6 |
| Sky | none | not measured |

So the other lever is a cheaper ground: it would help at every frame rate, in the ride and on phones. Render scale 0.35 took
7.8 W on the valley flight, about as little as variant 3, with half the pixels of scale 0.5, so softer still.

## How variant 3 works

Each shown frame draws the canvas from the last picture (the TAA history), moved to where the camera is now by that
picture's depth (`resolve/show.wgsl`, 1.4 ms). Every second frame also draws the landscape, into the history only. That
picture is drawn from the middle of the two frames that will show it, so both are equally sharp, and a little wider than
the view, so that a fast turn has no empty edge (`motion.ts`). A view at rest never takes this path.

Known limits: while walking, the edges of plants at one's feet are rougher than today (Meadow in the viewer, keys 1 and 3;
seen in the stills when enlarged). A change that does not come from the camera (a tile that arrives) shows with the next drawn
picture, 17 ms later at most. Where something in front uncovers ground, the pixels beside it fill in for one frame. `shows=3`
alternates between sharp and soft, so it is not offered.

## Close to an idea that the owner cut

On 2026-11-21 the owner cut re-using the last picture while the eye only turns, on the desktop too. Variant 3 is related.
Different now: no larger targets (that one took 83 MiB), it works for flying and walking, the load is steady, and tiles load
as fast as today. It still is a second way to draw the canvas: one more shader file and about 300 lines.

## Phones

Leave them as they are. They show 30 pictures a second. On an iPhone 13 a picture took 27 to 30 of the 33 ms, so a picture
shown in between would wait behind the drawn one and come late: the stutter of November. Fewer pixels saved nothing
there on 2026-11-21 (0.5 and 0.7 took the same time). That is older than the `once` pass of 2026-12-09, so only a new run on
an iPhone can say whether it still holds.

An idea for phones, not built: split the work of a drawn picture over two frames by holding back its second command buffer,
so that the picture in between finds room.

## Checked

- At rest: the finished picture is that of develop (2 of 4.1 million pixels differ by more than 8 of 255 in the valley, none
  on the meadow; develop against itself 0 and 1).
- The stop: no change of brightness, and no larger step from the last moving to the first still picture than today.
- Loading in a flight of 500 m/s: complete 1.36 s after the stop, today 1.30 s.
- A route and pins in the valley: they stand and move as today.
- 395 unit tests, the shader check, the type check of TrailView.

Not checked: motion on a real display (all runs were headless at 60 Hz), a 120 Hz display, another graphics chip than the
M1 Pro, a full battery run, the browser tests of TrailView.

## After the pick

1. Keep the picked variant only: the other fields of `Motion` and their address parameters go.
2. Give it to the `desktop` tier in `budget.ts`, so that the planner has it too.
3. PR #4934 (indoor ride) also changes `engine.ts`: two conflicts. Beside `pacer`, keep both sides. At the end of `render()`,
   keep the ride's order: it clears `moved` before it calls `onView`, because the ride sets its next view in there. That block
   must stay after the line that puts `this.pose` back. The ride sets `pacer.rate` itself, so the engine must not write it
   without a variant that asks for a rate.
4. If `rate` stays: a switch away from it at run time must put `pacer.rate` back, as `viewer/overlay.js` does.

## For whoever measures again

- Load the page twice after each build: the first load can draw broken ground (`../broken-load`), and then every number is wrong.
- The chip keeps its top clock down to some 70 % of use, so milliseconds and watts do not fall together: weigh the watts.
- Other programs share the chip (they took 15 to 35 % here): alternate the variants.
- The battery's own reading comes too late and too coarse for runs of seconds.
- A few frames after a stop the engine leaves the canvas as it is, today too. A recorder that copies the canvas in such a frame
  gets a black picture: that is not a fault of the view.

`rig/` holds the scripts and the raw numbers (`watts.jsonl`, `ride.jsonl`). It needs a Mac with Apple's graphics chip and the
watt meter from above. What it makes goes to `prototype/work/`: delete that folder at the end, a browser profile takes up to 400 MB.

    cd prototype/moving-power/rig
    ./build.sh               # the page of this checkout
    node rig.mjs &           # one headless browser, which takes commands
    ./start.sh new fly       # loads twice; good ground at Engelberg reads [[15,990,1068],0]
    ./weigh3.sh fly 1        # one round of the five variants; other flights are road, meadow, walk and look
    ./cmd.sh quit

## Pictures

The large stills are compressed again for this branch, the small ones are exact: judge the sharpness by those or in the viewer.
They show map data of OpenStreetMap contributors and Copernicus; `data/sources.toml` has every source.
