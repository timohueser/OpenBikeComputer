# TrailView records

The ground plan of TrailView builds two blocks of words per zoom-16 cell. The near block holds the cell's
candidates, listed per bin, so that a reader gives any point the overlay's label by the overlay's own decision.
The far block holds the record lines that reach the cell, each with a run of its samples, for the pages that
draw the ways from their lines alone. The viewer keeps both blocks in its records texture and in its device
cache.

- Version: word 0 of each block, `MAGIC` 0x4f42_521a of the near block and `MAGIC_FAR` 0x4f42_4603 of the far
  block. A change of a layout changes its magic.
- Writers: `records::near` and `records::far_block` of `host/obc-ground-plan/src/faces/records/`, through the
  bridge `builder/ground-plan-wasm` in the viewer's plan worker.
- Readers: `builder/web/src/lib/trailview/terrain/`: `records.wgsl`, `model.wgsl` and `heights.wgsl` (the near
  block), `strokes.ts`, `strokes.wgsl` and `stamp.wgsl` (the far block), `model.ts` (both, and the device cache).
- Code authority: `faces/records/mod.rs` (`HEAD`, `CAND`, `LABEL`, `LINE`, `SAMPLE` and the other sizes) and
  `faces/records/far.rs` (`MAGIC_FAR`, `WINDOW`, `PAD`).

## 1. The near block

A block is little-endian words; coordinates are frame units from the cell's origin. A change of
the layout changes `MAGIC`.

| Words | Holds |
| --- | --- |
| head | `HEAD` words: `MAGIC`; the counts of candidates, labels and lines; the offsets of the candidates, labels, lines, samples, extras and bin headers; the cell's row of zoom 16; the offset of the blend edges; the offset of the junction table and the count of its records; the offset of the outline edges; the offset of the sidewalks' table |
| rules | `heights::RULES` words: the rule values of the heights (`HeightRules::words`) |
| candidates | `CAND` words each: kind, key, glob order, label, line, then offset and count of its discs, beyond cuts and parts in the extras |
| labels | `LABEL` words each: surface, owner kind, rank, height rule; owner id (a junction's: the index of its junction record); material line; rail line of a crossing (a beside face's: the other way's line); 4 host lines (a forecourt's: its lanes'); 4 other lines (a blend face's crossing line among them; none for a junction: its record holds its arms) |
| lines | `LINE` words each, one per leg of a way (`legs`), a way's legs in order, the water after the ways: way, finish code (0 for water) with flags, material and the leg (`LEG_SHIFT`), first sample, sample count, cut, fill, reach (m), the painter's rank (0 for a forecourt, the approach of a clear opening, else the class rank + 1), shoulder, verge (m), return grade, half-width (m), the kind of each end, the steepest fill and cut, the fill's rise and crest (m); then the ceiling lines (`CEILING`), whose cut and fill words hold their flat ends and whose return grade holds their drop |
| samples | `SAMPLE` words each: x, y, half-width (units), metres along, glob order, height, bank, grade, mitre direction x, y, health radius left and right (units) |
| extras | discs (`DISC` words), beyond cuts (a cut and a label), parts (a way and two cuts, each with a flag) |
| junctions | the table, a word per junction record: its offset; then the records (`junction`) |
| sidewalks | the ramps' `end_slope` and `end_round_m`, the count of record lines R; per record line `WALK_LINE` words: its first rule (bits 0-19) and its count of rules, its class's sidewalk width in cm (low half), kerb rise in mm (bits 16-23) and kerb top's width in cm; then the rules, `WALK_RULE` words each: the tip x, y (units), its unit direction (`pack2x16snorm`), the target width in cm (bits 0-14), whether the rule lowers only the kerb at a flush path connection (bit 15), whether its slab lies on the direction's left (bit 16) and how far across it reaches in cm (bits 17-31) (`walk::End`) |
| blend edges | `BLEND` words each: the ends a (x, y) and b (x, y) as i32 bits, the label of the blend face, the label of the face beyond (u32::MAX for terrain) |
| outline edges | `EDGE` words each (`edge_ends`, `edge_line`): the end a (x, y) as i32 bits with the paved face on the left; b − a as two i16 (x low); the host line, low half, and the terrain's grade outward at a in 1/`GRADE_STEPS` (i16, `i16::MIN` unknown), high half; the paved height at a and at b; the plain terrain where the cones from a and from b start to let go (NaN unknown); the grade at b, low half, and the turn at b in 1/`TURN_STEPS` of π (i16, `i16::MIN` none), high half; the turn at a, low half, and whether the edge borders a blend face in bit 16 |
| bins | `BINS`² headers of `HEADER` words (the first word of the bin's items; the counts of items and segments; the count of height segments; the words of the items and the count of blend edges), then per bin its candidate items, segments, height segments, blend edges, and in half words (the first low) the count of its outline edges followed by them |

Floats are f32 bits. A side is right or left of the line's direction in frame axes (y south).
A candidate item is its index with its winding number at the bin's reference point (its middle
plus half a unit) + 128 << 16, its run count, then per run a vertex count and the vertices (x, y)
of a ring's consecutive edges that meet the bin grown by `MARGIN_M`. The vertices are the rings'
own, so two cells hold the same edges. A segment item `line | sample << 16` is the centre line
from that sample to the next. A blend edge is an edge of the overlay's faces between a blend face
(a junction's region or band, a joint's face, a beside face, a level crossing) and a face of another label, with the
blend face on its left (the side where cross(b − a, q − a) > 0); a bin lists by index every one within `MARGIN_M` of its square. A
bin lists by index every outline edge within its host's reach of its square, by host line.
Two cells give a point the same distance to the blend edges, bit for bit below
`heights.region_fade_m` and within `check::BLEND_TOL` up to `MARGIN_M`: past that, an edge may end
elsewhere. Snap rounding does not guarantee the bits; the border check holds them.

## 2. The far block

Little-endian words; coordinates are frame units from the cell's origin. Words 3, 6, 7 and 10 of
the head, the rules, the lines and the samples sit where the near block's do, so a reader of those
reads both blocks. Words 8 and 9 are not the near block's extras and bins, so a reader of bins or
candidates never reads a far block. A change of the layout changes `MAGIC_FAR`.

| Words | Holds |
| --- | --- |
| 0 | `MAGIC_FAR` |
| 1, 2 | 0: no candidates, no labels |
| 3 | the count of record lines L |
| 4, 5, 6 | the offset of the lines: `HEAD` + `heights::RULES` |
| 7, 8, 9 | the offsets of the samples, the keys and the sides |
| 10 | the cell's row of zoom 16 |
| 11, 12, 14 | the length of the block: the near block's blend edges, junctions and outline edges are empty; 13 is 0 |
| 15 | 0: no sidewalks' table |
| rules | `heights::RULES` words, as the near block's |
| lines | `LINE` words per record line, as the near block's, but word 2 is its first sample in this block and word 3 its count of samples here |
| samples | `SAMPLE` words each, as the near block's, but word 4 is the rank (0 to n − 1, below 2^20) of the sample's global name among the n names of this block's samples |
| keys | a word per record line: the key of its way's carriageway or rail bed candidate, rank << 16, class << 8, kind; its numeric order is the overlay's order of keys |
| sides | 2 words per sample: the plain terrain (f32 bits) where the cones of its left and of its right side let go; unknown is the NaN 0x7fc0_0000 |

A line is in the block when one of its segments reaches the cell: the segment's box grown by the
line's `reach` meets the cell square. Then each of its legs is a record line, in the near block's
order. A leg with no segment in reach holds no samples. Else its run ends at its leg's end, or
`PAD` segments before its first segment in reach and `PAD` + 1 samples after its last. The line
words are the whole leg's, so at a run end that is not its leg's end the end kinds (line words 12
and 13) and `h_segment`'s first and last segment are not true: a reader reads there only what the
stroke of a segment in reach reads, the segments within `WINDOW` of it and their neighbours.

A side's point is the sample moved along the left normal (m.y, −m.x) of its mitre m by ± (its
shoulder's outer offset + the class's slope reach × (1 − `fade_share`)), rounded to whole units:
where the cones of an outline edge let go (`outline_edges`).

## 3. The device cache

`model.ts` stores a cell built in full under the key `x/y/cell` of its cache as three parts: the near block,
the rim of the cell's mesh, and the far block, empty where the crate refused it. An entry of fewer parts is
a miss. A cell that builds its far block alone stores it under `x/y/far` as one part; such a build reads
`x/y/far`, then the far part of `x/y/cell`.
The cache's name holds the bridge's digest, so a build of another layout reads none of its entries.
