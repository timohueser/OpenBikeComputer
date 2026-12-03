//! The map renderer over a hostile `.obcm`: the frames a ride draws of a map from an SD card.

use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use obc_display::Framebuffer565;
use obc_reader::{MapCache, MapStyleSet, MapTables, Reader};
use obc_render::{zoom_for_mpp, RenderConfig, RenderScratch, Viewport};

use crate::map::{position, position_of_data};
use crate::{Input, Source};

const FACTOR: u64 = 4;
/// One scratch draws every frame, as on the device, so a frame meets what the last one left.
const FRAMES: usize = 2;
const FRAME_STEER: usize = 11;
const SIDE: u32 = 64;

const DARK: u8 = 1;
const RAW_POSITION: u8 = 2;
const NO_TERRAIN: u8 = 4;

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let mut steer = Input(input.take(FRAMES * FRAME_STEER));
    let source = Source::new(input.rest(), fail_at, FACTOR);
    let Ok(tables) = MapTables::parse(&source) else { return };
    let cache = MapCache::new_boxed();
    let reader = Reader::new(&source, &tables, &cache);
    let mut scratch = Box::new(RenderScratch::new());
    let mut pixels = vec![0u16; (SIDE * SIDE) as usize];
    let mut target = Framebuffer565::new(&mut pixels, SIDE, SIDE);
    let color = |color: u16| Rgb565::from(RawU16::new(color));
    for _ in 0..FRAMES {
        let flags = steer.u8();
        let (lon, lat) = position(&tables.bbox, flags & RAW_POSITION != 0, steer.i32(), steer.i32());
        let zoom = zoom_for_mpp(mpp(steer.u8()));
        let course = f32::from(steer.u8()) * (core::f32::consts::TAU / 256.0);
        let viewport = Viewport::new_rotated(SIDE as f32, SIDE as f32, lon, lat, zoom, course);
        let reader = reader.with_style_set(if flags & DARK != 0 { MapStyleSet::Dark } else { MapStyleSet::Light });
        let background = color(reader.backdrop_style().map_or(0xFFFF, |style| style.color));
        let config = RenderConfig { terrain_layer: flags & NO_TERRAIN == 0 };
        let _ = scratch.render(&mut target, &reader, &viewport, background, config, color);
    }
}

/// A map scale in metres a pixel: 16 steps double it, from 1/16 m to 4 km, past both ends of
/// the scales the device draws at.
pub(crate) fn mpp(steps: u8) -> f32 {
    2f32.powf(f32::from(steps) / 16.0 - 4.0)
}

/// The steering of one frame over the first feature of `map`: at 2 m a pixel, where the finest
/// level draws, or at 128 m a pixel.
pub(crate) fn frame(map: &[u8], flags: u8, coarse: bool, course: u8) -> Vec<u8> {
    [&[flags][..], &position_of_data(map), &[if coarse { 176 } else { 80 }, course]].concat()
}

pub fn seeds() -> Vec<Vec<u8>> {
    let maps = crate::map::maps();
    let seed = |map: &Vec<u8>, flags: u8, course: u8| {
        [&[0, 0][..], &frame(map, flags, false, course), &frame(map, flags, true, course), map].concat()
    };
    [(0, 0), (DARK | NO_TERRAIN, 32)]
        .iter()
        .flat_map(|&(flags, course)| maps.iter().map(move |map| seed(map, flags, course)))
        .collect()
}
