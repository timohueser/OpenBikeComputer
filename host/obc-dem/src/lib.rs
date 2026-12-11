//! `obc-dem` — the source DEM to OBCT terrain cells, deterministically.
//!
//! This crate owns exactly one arrow: Copernicus GLO-30 to OBCT. Of OSM it knows only the coastlines
//! and summits that correct GLO-30 in the planner terrain (`shape`), and nothing about maps,
//! routes or the catalog. `obc-pack` samples the cells this writes; it never sees a GeoTIFF, which
//! is what keeps libGEOS the last native dependency in the tree — this crate has none at all.
//!
//! ```text
//! obc-dem fetch --bbox 46.48,8.15,46.73,8.47 --out sources/
//! obc-dem bake  --sources sources/ --bbox 46.48,8.15,46.73,8.47 --out cells/
//! obc-dem bake  --sources sources/ --bbox 46.48,8.15,46.73,8.47 --shard grimsel.obcd
//! ```
//!
//! `fetch` is the only thing here that touches the network, and `bake` never does: a bake is a pure
//! function of a directory of tiles and a bounding box.
//!
//! For every OBCT lattice point owned by a cell that intersects the requested box, a bake takes a
//! bilinear point sample of the source surface at that exact coordinate and quantises it to whole
//! metres. There is no reprojection, no smoothing and no gap filling. The lattice is µdeg-uniform,
//! so the ground spacing is anisotropic (≈ 57 × 39 m at 47 °N) and narrows towards the poles,
//! accepted for the same reason OBCA accepts non-square-on-the-ground cells: the whole addressing
//! contract rests on the lattice being a shift of the coordinate.
//!
//! ## Determinism is a contract, not an aspiration
//!
//! Same tiles plus same box gives byte-identical output, on any host. Four things make that true,
//! and all four are load-bearing:
//!
//! 1. The resample is `f64` with a fixed expression order ([`geotiff::DemMosaic::height`]).
//!    IEEE-754 `+ - * /` are correctly rounded, Rust does not contract them into FMAs, and nothing
//!    here reads a rounding mode.
//! 2. One stated rounding rule: half away from zero ([`bake::quantise`]), the same rule the format
//!    pins for the read side, so a value never shifts a metre as it crosses the format.
//! 3. Fixed iteration order everywhere. Cells are walked row-major over the rectangle, tiles are
//!    loaded in sorted path order, and nothing in the crate iterates a `HashMap`.
//! 4. Rows are flipped once, on ingest, so no downstream step has to decide which way is north.
//!
//! [`bake::bake_cell`] is therefore a pure function of `(mosaic, cell, lift map)` and nothing else,
//! and a [`crest::LiftMap`] is itself a pure function of the cell and the two DEMs — which is why a
//! cell baked inside a wide shard is byte-identical to the same cell baked on its own.
//!
//! `bake --reference <archive root>` raises the samples at crest nodes to a finer national DTM.
//! That reference is not a directory of arbitrary GeoTIFFs: it is the archive [`reference`]
//! describes, written by `reference/ingest.py`. A bake streams the hundred tiles one cell's rule
//! reads, one decoded tile in memory at a time, so a country-sized reference costs the same memory
//! as a one-box one. A mirror of the box is enough; a cell with no coverage is byte-identical to a
//! cell baked without a reference.
//!
//! The Copernicus credit in data/sources.toml must travel with anything derived from GLO-30. `bake`
//! prints it, and the catalog and the builder carry it onward to a rider.

/// The producer half — a GeoTIFF decoder (`geotiff`) and an HTTP client (`fetch`), together the
/// default `dem` feature. [`container`] stands without either, so the assembler can reuse the one
/// OBCT writer from a browser tab.
#[cfg(feature = "geotiff")]
pub mod bake;
pub mod container;
/// The lift rule. On the `geotiff` feature because it reads the reference archive's GeoTIFF tiles;
/// nothing in the wasm-reachable half knows about a lift.
#[cfg(feature = "geotiff")]
pub mod crest;
#[cfg(feature = "fetch")]
pub mod fetch;
#[cfg(feature = "geotiff")]
pub mod geotiff;
#[cfg(all(feature = "geotiff", feature = "fetch"))]
pub mod planner;
pub mod published;
#[cfg(feature = "geotiff")]
pub mod reference;
#[cfg(all(feature = "geotiff", feature = "fetch"))]
pub mod shape;
#[cfg(all(feature = "geotiff", feature = "fetch"))]
pub mod step;
pub mod surface;
/// The planner map terrain writer. Its own feature, because only it needs a WebP encoder and SQLite.
#[cfg(feature = "terrain-rgb")]
pub mod terrain_rgb;

/// A geographic box in integer microdegrees — the unit every OBC coordinate is in, so the box that
/// selects cells is exact rather than a float that nearly lands on a cell boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BboxUdeg {
    pub min_lat: i32,
    pub min_lon: i32,
    pub max_lat: i32,
    pub max_lon: i32,
}

impl BboxUdeg {
    /// Parse `min_lat,min_lon,max_lat,max_lon` in degrees.
    ///
    /// Latitude first. That is the opposite of `obc-pack --bbox`, which is `lon,lat,lon,lat`, and
    /// the difference is deliberate: this tool selects grid cells, and every grid expression in the
    /// platform puts latitude first. Getting the two orders confused mostly produces a box that
    /// fails the range checks below; in the Alps, where both numbers are plausible longitudes, it
    /// does not, so the flag is spelled out in every usage string.
    pub fn parse(text: &str) -> Result<BboxUdeg, String> {
        let parts: Vec<&str> = text.split(',').map(str::trim).collect();
        let [min_lat, min_lon, max_lat, max_lon] = parts[..] else {
            return Err(format!("bbox `{text}` is not `min_lat,min_lon,max_lat,max_lon`"));
        };
        let deg = |name: &str, text: &str, limit: f64| -> Result<i32, String> {
            let v: f64 = text.parse().map_err(|_| format!("bbox {name}: `{text}` is not a number"))?;
            if !v.is_finite() || v.abs() > limit {
                return Err(format!("bbox {name}: {v} is outside ±{limit}"));
            }
            Ok((v * 1e6).round() as i32)
        };
        let bbox = BboxUdeg {
            min_lat: deg("min_lat", min_lat, 90.0)?,
            min_lon: deg("min_lon", min_lon, 180.0)?,
            max_lat: deg("max_lat", max_lat, 90.0)?,
            max_lon: deg("max_lon", max_lon, 180.0)?,
        };
        if bbox.min_lat >= bbox.max_lat || bbox.min_lon >= bbox.max_lon {
            return Err(format!("bbox `{text}` is empty — expected min_lat,min_lon,max_lat,max_lon"));
        }
        Ok(bbox)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bbox_is_latitude_first_and_exact_in_microdegrees() {
        let b = BboxUdeg::parse("46.48261,8.15034,46.72070,8.46007").unwrap();
        assert_eq!(b, BboxUdeg { min_lat: 46_482_610, min_lon: 8_150_340, max_lat: 46_720_700, max_lon: 8_460_070 });
        // Whitespace is tolerated; the shape is not.
        assert!(BboxUdeg::parse(" 1, 2, 3, 4 ").is_ok());
        assert!(BboxUdeg::parse("1,2,3").is_err());
        assert!(BboxUdeg::parse("1,2,3,4,5").is_err());
        // An inverted or empty box is a mistake, not an empty result.
        assert!(BboxUdeg::parse("3,2,1,4").is_err());
        assert!(BboxUdeg::parse("1,2,1,4").is_err());
        // A latitude out of range catches most lon,lat,lon,lat mix-ups…
        assert!(BboxUdeg::parse("100,0,110,1").is_err());
        assert!(BboxUdeg::parse("0,-200,1,-190").is_err());
        // …but not the Alpine ones, where both numbers are plausible on either axis. Monaco's packer
        // bbox parses here as a box off the coast of Somalia, and nothing about the numbers says
        // otherwise. A heuristic that fired on some inputs and not others would be worse than a
        // rule an operator can read.
        assert!(BboxUdeg::parse("7.39,43.71,7.47,43.77").is_ok());
    }
}
