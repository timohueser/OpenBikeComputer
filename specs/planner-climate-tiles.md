# Planner climate tiles

The planner climate archive of one region, `climate.pmtiles`: rain, temperature and wind for each
week of ten years.

- Writers: `tools/planner_climate.py`, from the daily values of the prepared source
  [`climate`](obc-data-producers.md#climate).
- Readers: the web planner climate layer (`builder/web/src/lib/planner/layers/climate.ts`),
  `tools/planner_verify.py`.
- Related: [planner release](planner-release.md), [planner snow tiles](planner-snow-tiles.md).

## Archive

| Field | Value |
| --- | --- |
| Format | PMTiles v3 |
| Tile type | `unknown` (0) |
| Tile compression | gzip |
| Bounds | The region bounds |
| Zoom levels | 8 (overview) and 9 (detail) |

The tiles are blocks of grid cells. They are not Web Mercator tiles.

## Cells

The grid is the ERA5-Land grid of 0.1° × 0.1° cells. Cell column i, from 0 to 3599, has its centre
at longitude −180 + 0.1 i. Cell row j, from 0 to 1800, has its centre at latitude 90 − 0.1 j. A
point is in column ⌊10 (lon + 180) + 0.5⌋ mod 3600 and row ⌊10 (90 − lat) + 0.5⌋.

| Zoom | Columns × rows | Tile x holds columns | Tile y holds rows |
| --- | --- | --- | --- |
| 8 | 24 × 16 | 24x to 24x + 23 | 16y to 16y + 15 |
| 9 | 12 × 8 | 12x to 12x + 11 | 8y to 8y + 7 |

The zoom 8 tile x, y holds the same cells as the zoom 9 tiles 2x to 2x + 1 and 2y to 2y + 1.

The archive holds the cells that touch the bounds. Every other cell, and every cell without source
data (sea), has the missing code in every plane. A tile without a cell with data is absent.

## Tile body

The body is a sequence of planes. A plane has one value per cell for each of its indexes. For each
index, from 0 in order, the cells follow in row order: row 0 is the north edge and column 0 is the
west edge. A 2-byte value is little-endian.

Zoom 9, the detail tile, has 96 cells and these planes:

| Plane | Indexes |
| --- | --- |
| `orography` | 1 |
| `lapse_tmax` | 12: month − 1 |
| `lapse_tmin` | 12: month − 1 |
| `wet_days` | 520: 52 × year + week |
| `rain` | 520: 52 × year + week |
| `tmax` | 520: 52 × year + week |
| `tmin` | 520: 52 × year + week |
| `wind` | 520: 52 × year + week |

The detail body is 252,096 bytes.

Zoom 8, the overview tile, has 384 cells and these planes:

| Plane | Indexes |
| --- | --- |
| `orography` | 1 |
| `lapse_tmax` | 12: month − 1 |
| `lapse_tmin` | 12: month − 1 |
| `rose` | 192: 16 × (month − 1) + sector |
| `wet_share` | 52: week |
| `rain` | 52: week |
| `tmax` | 52: week |
| `tmin` | 52: week |
| `wind` | 52: week |

The overview body is 183,552 bytes.

## Codes

A value takes the nearest code, with a half rounded up, and is clamped to the codes of its plane.

| Plane | Type | Missing | Codes | Value |
| --- | --- | --- | --- | --- |
| `wet_days` | uint8 | 255 | 0–254 | code days |
| `wet_share` | uint8 | 255 | 0–100 | code % of days |
| `rain` | uint8 | 255 | 0–100 | code mm |
| | | | 101–254 | 100 + 5 (code − 100) mm |
| `tmax`, `tmin` | int8 | −128 | −127–127 | 0.5 code °C |
| `wind` | uint8 | 255 | 0–254 | 0.5 code m/s |
| `orography` | int16 | −32768 | −32767–32767 | code m |
| `lapse_tmax`, `lapse_tmin` | int8 | −128 | −127–127 | 0.1 code K/km |
| `rose` | uint8 | 255 | 0–200 | 0.5 code % |

## Time

Year 0 is `first_year`. A day is a local solar day: local time is UTC plus ⌊lon ÷ 15 + 0.5⌋ hours,
with the longitude of the cell centre.

Week w of a year holds the days 7w to 7w + 6 of the year, from day 0 on 1 January. Week 51 also
holds days 364 and 365, so it has 8 days, or 9 days in a leap year.

The month of week w is the month of day 7w + 3 of a year that is not a leap year, in all years.

## Values

Daily values:

| Value | Rule |
| --- | --- |
| Maximum temperature | Maximum of the hourly 2 m temperatures at local 00:00 to 23:00 |
| Minimum temperature | Minimum of the same 24 values |
| Rain | Sum of the 24 nonnegative hourly precipitation totals (negative values count as zero) that end at local 01:00 to 24:00 |
| Daytime wind | Mean of the 10 hourly 10 m wind speeds at local 09:00 to 18:00 |

Detail planes, for each year and week:

| Plane | Value |
| --- | --- |
| `wet_days` | Days with rain ≥ `wet_day_mm` |
| `rain` | Sum of daily rain × the `rain_factors` value of the month of the week |
| `tmax` | Mean of the daily maximum temperatures |
| `tmin` | Mean of the daily minimum temperatures |
| `wind` | Mean of the daily daytime wind × `wind_factor` |

A missing hourly input makes the weekly fields that use it missing for that cell.

Overview planes, for each week, use the decoded detail values of the years that are not missing:

| Plane | Value |
| --- | --- |
| `wet_share` | 100 × the sum of `wet_days` ÷ the sum of the days of the week |
| `rain`, `tmax`, `tmin`, `wind` | Mean of the detail values |

Static planes:

| Plane | Value |
| --- | --- |
| `orography` | ERA5-Land model height of the cell: the geopotential ÷ 9.80665 m/s² |
| `lapse_tmax`, `lapse_tmin` | Change of the maximum and the minimum temperature with height |
| `rose` | Share of the daytime hourly samples of the month, in all years, with wind from the sector |

The temperatures of a cell are at its orography. At height h, a maximum temperature is
T + `lapse_tmax` × (h − `orography`) ÷ 1000, and a minimum temperature is
T + `lapse_tmin` × (h − `orography`) ÷ 1000, with the rate of the month.

`lapse_tmax`: the monthly mean of a cell is the mean of the daily maximum temperatures over the days
of the month in all years. A least-squares fit T = a + b × height + c × lon + d × lat through the
5 × 5 cells around the cell gives b. Only cells with height and all monthly means enter the fit. A missing monthly mean at the centre
leaves its rates missing. With fewer than six usable cells or less than 100 m of relief, b is −6.5 K/km. `lapse_tmin` is the same for the daily minimum temperatures.

`rose`: the wind comes from the direction atan2(−u, −v), clockwise from north. Sector s holds the
directions from 22.5 s − 11.25° up to, but not including, 22.5 s + 11.25°. A missing daytime wind
sample leaves every month of that cell’s rose missing.

## Metadata

The archive metadata is a JSON object:

| Key | Value |
| --- | --- |
| `first_year` | Integer year of year 0 |
| `years` | `10` |
| `source` | `era5-land` |
| `wet_day_mm` | Daily rain in mm from which a day counts as wet |
| `rain_factors` | Array of 12 numbers, January first: the calibration factor of the weekly rain of each month |
| `wind_factor` | Number: the calibration factor of the weekly daytime wind |
| `attribution` | Text to show with the layer |
| `inputs` | Object: `doi`, `orography_sha256`, and `climate`: the version of `climate` that the bake read, `<version>/<manifest SHA-256>` |

## Source

The source is ERA5-Land hourly data, DOI 10.24381/cds.e2161bac, licence CC BY 4.0. The producer of
`climate` reads the ECMWF ARCO geo-chunked Zarr stores of ERA5-Land: `t2m`, `u10`, `v10` and `tp`.
`tp` holds the precipitation of each hour. It uses final data only: a chunk is final in a store that
reaches 120 days past the end of the chunk or, when that is earlier, past the end of the year that
it is read for. A chunk that the store omits has no data. The orography is the ERA5-Land
geopotential file `geo_1279l4_0.1x0.1.grib2_v4_unpack.nc` with the SHA-256 in `orography_sha256`.
