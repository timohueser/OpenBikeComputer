//! Whole frames of the app over a hostile `.obcm` and `.obcr`: what the map screen draws on top
//! of the map, which is the settlement names, the map icons and the route.

use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use obc_app::settings::Theme;
use obc_app::{App, AppState};
use obc_display::Framebuffer565;
use obc_ports::InputClock;
use obc_reader::{MapCache, MapTables, Reader};
use obc_render::{zoom_for_mpp, NoopClock, RenderScratch};
use obc_route::{RouteIndex, RouteReader};

use crate::map::{position, position_of_data};
use crate::map_render::mpp;
use crate::{Input, Source};

const FACTOR: u64 = 4;
const STEER: usize = 13;
/// The icons load a few steps a frame, so a view shows them only some frames after it opens.
const FRAMES: u32 = 4;
/// The panel: the app lays its screen out for this size.
const SIZE: (u32, u32) = (240, 320);

const DARK: u8 = 1;
const HEADING_UP: u8 = 2;
const RAW_POSITION: u8 = 4;

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let mut steer = Input(input.take(STEER));
    let route_len = input.u16() as usize;
    let route_file = Source::new(input.take(route_len), fail_at, FACTOR);
    let map = Source::new(input.rest(), fail_at, FACTOR);
    let Ok(tables) = MapTables::parse(&map) else { return };
    let cache = MapCache::new_boxed();
    let reader = Reader::new(&map, &tables, &cache);
    let index = RouteIndex::read(&route_file).ok();
    let route = index.as_ref().map(|index| RouteReader::new(index, &route_file));

    let flags = steer.u8();
    let (lon, lat) = position(&tables.bbox, flags & RAW_POSITION != 0, steer.i32(), steer.i32());
    let mut app = Box::new(App::new(AppState::new(lon, lat, zoom_for_mpp(mpp(steer.u8())))));
    // The camera's way from one frame to the next, so the icons refill a view that moved.
    let step = [steer.u8(), steer.u8()].map(|step| i32::from(step as i8) * 64);
    app.state.heading_up = flags & HEADING_UP != 0;
    app.state.compass_deg = Some(f32::from(steer.u8()) * (360.0 / 256.0));
    if flags & DARK != 0 {
        app.set_theme(Theme::Dark);
    }

    let mut scratch = Box::new(RenderScratch::new());
    let mut pixels = vec![0u16; (SIZE.0 * SIZE.1) as usize];
    let mut target = Framebuffer565::new(&mut pixels, SIZE.0, SIZE.1);
    let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
    let color = |color: u16| Rgb565::from(RawU16::new(color));
    for frame in 0..FRAMES {
        // The icon loader waits for the clock between its steps.
        app.advance_animations(InputClock(frame * 100));
        let _ = app.render_scene_map_photo_timed(
            Some(&mut scratch),
            &mut target,
            Some(&reader),
            route.as_ref(),
            None,
            w,
            h,
            color,
            &NoopClock,
            None,
        );
        app.render_overlay(&mut target, w, h, color);
        let moved = (app.state.cam_lon + step[0], app.state.cam_lat + step[1]);
        (app.state.cam_lon, app.state.cam_lat) = position(&tables.bbox, true, moved.0, moved.1);
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let route: &[u8] = include_bytes!("../../../specs/vectors/route-plain.obcr");
    // No fault, then the camera on the map's data, still, north up. 8 m a pixel shows the icons
    // and the names of villages, 16 m the landmarks and the names of towns.
    let seed = |map: &Vec<u8>, flags: u8, scale: u8, route: &[u8]| {
        let steering = [&[0, 0, flags][..], &position_of_data(map), &[scale, 0, 0, 0]].concat();
        assert_eq!(steering.len(), 2 + STEER);
        [&steering[..], &(route.len() as u16).to_le_bytes(), route, map].concat()
    };
    let maps = crate::map::maps();
    [(0, 112, &[][..]), (DARK | HEADING_UP, 128, route)]
        .iter()
        .flat_map(|&(flags, scale, route)| maps.iter().map(move |map| seed(map, flags, scale, route)))
        .collect()
}
