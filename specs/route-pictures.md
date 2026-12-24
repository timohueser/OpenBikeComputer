# Route pictures

A route picture (a cover) is a TrailView still image of a signed route from the air, one for each
month that a set holds, with the place of each point of the route's line in the image, so that a
page draws the line on it. This contract defines the keys in the bucket, the manifest and the cell
files of a set of covers, the key of a cover, and how a reader finds the cover of a route record.

- Version: manifest, cell file `format` `1`. A reader refuses every other `format`.
- Writers: `route-pictures.mjs` (`builder/web/tests/browser/trailview/`).
- Readers: the pages of the web planner and of the iPhone app that list signed routes or show one.
- Code authority: `builder/web/tests/browser/trailview/route-pictures.mjs` (the size, camera rule
  version, months, light and `pointsOf` encoding), `builder/web/src/lib/covers/line.ts`
  (the distance and visibility in `eye`).
- Related: [route-catalog.md](route-catalog.md) (the records and their cells),
  [planner-release.md](planner-release.md) (the release and its credits),
  [home-views.md](home-views.md) (the same bucket and host).

## Conventions

- Render times use the wall clock of Europe/Zurich. In a light identifier the time is `HHMM`.
- A route record is a record of the route catalog with `line_udeg`, also a section of a cut line.
  A long route has no cover.
- `<id>` is the `id` of a route record in decimal. A section and a record of a second source have
  a negative `id`, as in `covers/-345678902/`.
- A hash is the start of a SHA-256 as 16 lowercase hexadecimal digits.

## 1. Keys

The keys are in the bucket `obc-maps`, which `https://maps.openbikecomputer.com` serves. That host
blocks a query string.

| Key | Content | `Cache-Control` |
| --- | --- | --- |
| `route-pictures/manifest.json` | The [manifest](#2-manifest) of the live set | `public, max-age=60, must-revalidate` |
| `route-pictures/sets/<set>/manifest.json` | The manifest of the set `<set>` | `public, max-age=31536000, immutable` |
| `route-pictures/sets/<set>/cells/9-X-Y.json` | The [cell file](#3-cell-file) of the grid cell `9-X-Y` | `public, max-age=31536000, immutable` |
| `route-pictures/covers/<id>/<key>-<light>.webp` | The [full image](#4-cover) of the cover `<key>` of the route record `<id>` in the light `<light>` of a month in [`months`](#2-manifest) | `public, max-age=31536000, immutable` |
| `route-pictures/covers/<id>/<key>-<light>-row.webp` | The [row image](#4-cover) of the full image `<key>-<light>.webp` | `public, max-age=31536000, immutable` |
| `route-pictures/covers/<id>/<key>.json` | The [points](#4-cover) of that cover, for each month | `public, max-age=31536000, immutable` |

The writer never replaces a key other than the live manifest. It puts the manifest of a set there
to make that set live, after it checks in the bucket that the cell files and the manifest of the
set give its `set`, and that each cover of each cell file is there: its points, and its full image
and its row image of each month of the set. It puts the points file of a cover before its images,
so that each image in the bucket has its points. The public host is no proof: its cache
keeps a file for a year. Sets share the files of the covers: a file that the bucket holds is not
sent again. So a set that adds a month sends only the images of that month. The name of an image
holds its light, so a set that changes the light of a month names new images of that month only.

## 2. Manifest

A UTF-8 JSON object.

| Field | Value |
| --- | --- |
| `format` | `1` |
| `set` | The hash of, for each cell file of the set in ascending order of the cell IDs as text, its cell ID, a line feed and the cell file, and then of this manifest as JSON with an empty `set` |
| `release` | The ID of the planner release whose catalog the set was made for. It is information for the owner. |
| `look` | `C\|L\|W\|H`: the version `C` of the camera rule, the light `L` of the [camera](#4-cover) as `MMDD-HHMM`, and the size of each full image. Now `2\|0715-1000\|960\|640`. |
| `months` | Object: for each month `MM` (`01` to `12`) that the set holds, the light of its images as `MMDD-HHMM`, the date and the time in the year of the render. The `MM` of a light is its key. `DD` is a day of each year, so never `0229`. `HHMM` is from `0000` to `2359`. Each cover of the set has an image of each of these months. Now `{"07": "0715-1000"}`. |
| `default_month` | A key of `months`: the month that a reader shows when the set does not hold the current month. A writer refuses to make live a set where it is not a key of `months`. Now `07`. |
| `width`, `height` | `960`, `640`: the size of each full image in pixels. Each is a multiple of 2, so the row image is `width / 2` × `height / 2`. |
| `covers` | The count of covers of the set |
| `credits` | Array of strings: each credit of each cover, one time each. The page shows them with a cover. |

## 3. Cell file

A UTF-8 JSON object `{"format": 1, "routes": {"<id>": "<key>"}}`. It maps the `id` of each route
record that has a cover and that names this cell in its `cells` to the key of its cover. This
holds for a grid release and for a regional release. A cell with no cover has no file.

## 4. Cover

The key of a cover is the hash of the text of `look`, `|`, and the numbers of `line_udeg` of the
record in decimal, joined with commas. So a cover belongs to one line and one look, a new render of
the same line has the same key, and the months and their light do not change it.

The camera of a cover is `coverView()` of TrailView for the line of the record, in the light `L` of
`look` in the year of the render, sunny. It is the same for each month of the cover, so
one points file serves all of its images. A route with no view has no cover: TrailView has no data
there, or no view holds the line.

Each full image is a WebP of `width` × `height` pixels with the camera of the cover in sunny weather.
The light identifier gives the base time. For a 10:00 image, `routeLight()` uses 15:30 on the same
day if the morning sun is within 30° of directly behind the camera and the afternoon sun is 60° to
120° from the heading and more than 15° above the horizon. Bearings use the camera position.
Each full image has a row image for a list row: the same picture, scaled to `width / 2` ×
`height / 2` pixels (now 480 × 320), WebP. The writer makes it from the full image, with no render.
A writer renders a full image only with `camera` of the points file of its key, and never
writes a points file again. When its output folder does not have the points file of a key, it
reads that file from the public host first, and chooses a new camera only when the host answers
404.

The points file is a UTF-8 JSON object with one entry in `x`, `y` and `eye` for each vertex of
`line_udeg`:

| Field | Value |
| --- | --- |
| `x`, `y` | The place of the vertex in pixels of the full image, with one decimal. The place (x, y) is the place (x / 2, y / 2) in the row image. A place can be outside the image; the reader clips the line itself. `null` for a vertex with no place: it is behind the eye, or TrailView has no terrain data there. |
| `eye` | An integer from 0 to 255. `0`: the vertex has no place. Else the low 7 bits are a code `c` from 1 to 127 of the distance from the eye, `min(127, 1 + round(8 · log2(max(d, 10) / 10)))` for `d` metres, so the distance is about `10 · 2^((c − 1) / 8)` metres. Bit 7 (`128`) is set when the vertex is visible: inside the image, and not hidden by the terrain. |
| `credits` | Array of strings: the credits of the images |
| `camera` | Object `{lat, lon, heading, pitch, height}` of numbers: the TrailView fly view of the images, in degrees, and `height` in metres above sea level. A reader ignores it. |

## 5. Reader

1. The reader loads `route-pictures/manifest.json` on the first cover request and caches it for
   the page. The URL has no query string.
2. For a route record, it reads the cell file of the first ID in the record's `cells`. A cell file
   that answers 404 has no cover.
3. It uses the cover only when the key in the cell file is the key that it computes from `look` and
   the record's `line_udeg`. So the covers stay through a new planner release, and a route whose
   line changed shows no cover until the next render.
4. A list row shows the row image, a card the full image. When the reader loads the manifest,
   it chooses the current month on the rider's device if `months` holds it, else `default_month`.
5. When a cover image or points file answers 404, the reader reloads the manifest if at least
   one minute has passed since it last requested it.
