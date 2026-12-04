//! Bare-metal Peak View harness for instruction counting under an emulator. The host side maps the
//! OBCM bytes at MAP_BASE and the viewpoint at MMIO. The open, the build, the label passes and the
//! redraws run as the board runs them (`arena::claim_peak`, `peak_view::Hook::step`, the frame
//! render). Every stage, and every read of the map source, is an MMIO write the host turns into a
//! boundary.
#![no_std]
#![no_main]

use core::mem::MaybeUninit;
use core::panic::PanicInfo;

use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use obc_app::peak_view::{
    self, panorama::Panorama, runtime::Status, surface::Builder, terrain::Terrain, Candidates, SummitSearch,
};
use obc_app::{App, AppState, Gesture, PeakViewProfile};
use obc_display::FbDevice64;
use obc_formats::io::{ByteSource, Error, WindowSource};
use obc_reader::{MapCache, MapTables, Reader};
use obc_render::Clock;

const MMIO: *mut u32 = 0x5000_0000 as *mut u32;
const MAP_BASE: *const u8 = 0x6000_0000 as *const u8;
const W: u32 = 240;
const H: u32 = 320;

/// Stage starts. The host names them in this order.
const TERRAIN: u32 = 0x10;
const SUMMITS: u32 = 0x11;
const INIT: u32 = 0x12;
const BUILD_VIEW: u32 = 0x13;
const BUILD_REST: u32 = 0x14;
const REFILL: u32 = 0x15;
const LABELS: u32 = 0x16;
const DRAW_LIVE: u32 = 0x17;
const DRAW_TURNED: u32 = 0x18;
const DRAW_BROWSE: u32 = 0x19;
const STAGE_END: u32 = 0x20;
const MARK_READ: u32 = 0x30;
const MARK_READ_END: u32 = 0x31;
const MARK_DONE: u32 = 0xD0E;

#[inline(never)]
fn mark(id: u32) {
    unsafe { MMIO.add(64).write_volatile(id) }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    mark(0xDEAD);
    loop {}
}

fn param(i: usize) -> u32 {
    unsafe { MMIO.add(i).read_volatile() }
}

/// The map bytes. A read is bracketed by marks, so the host counts reads and bytes and keeps the
/// copy out of the instruction total: on the device that time belongs to the card.
struct MarkSource(&'static [u8]);
impl ByteSource for MarkSource {
    #[inline(never)]
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        unsafe { MMIO.add(65).write_volatile(buf.len() as u32) };
        mark(MARK_READ);
        let start = offset as usize;
        let r = match start.checked_add(buf.len()).and_then(|end| self.0.get(start..end)) {
            Some(bytes) => {
                buf.copy_from_slice(bytes);
                Ok(())
            }
            None => Err(Error::BadOffset),
        };
        mark(MARK_READ_END);
        r
    }
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

struct NoClock;
impl Clock for NoClock {
    fn now_us(&self) -> u64 {
        0
    }
}

#[no_mangle]
#[used]
static mut FB: [u8; (W * H) as usize] = [0; (W * H) as usize];
#[no_mangle]
#[used]
static mut STATS: [u32; 16] = [0; 16];
/// The label state of every candidate, in a layout no compiler chooses.
#[no_mangle]
#[used]
static mut PEAKS: [u8; 64 * 40] = [0; 64 * 40];

static mut CACHE: MaybeUninit<MapCache> = MaybeUninit::uninit();
static mut TABLES: MaybeUninit<MapTables> = MaybeUninit::uninit();
static mut TERRAIN_SLOT: MaybeUninit<Terrain<'static>> = MaybeUninit::uninit();
static mut BUILDER: MaybeUninit<Builder> = MaybeUninit::uninit();
static mut APP: MaybeUninit<App> = MaybeUninit::uninit();
static mut SOURCE: MaybeUninit<MarkSource> = MaybeUninit::uninit();
static mut WINDOW: MaybeUninit<WindowSource<'static>> = MaybeUninit::uninit();

fn fail() -> ! {
    mark(0xBAD0);
    loop {}
}

fn publish(app: &mut App, builder: &Builder) {
    for (out, peak) in app.state.peak_view_peaks.iter_mut().zip(builder.display_peaks()) {
        *out = peak;
    }
    app.state.peak_view_peak_count = builder.peaks.len() as u8;
}

fn draw(app: &mut App, reader: &Reader<'_>, panorama: &Panorama, stage: u32) {
    let fbuf = unsafe { &mut *core::ptr::addr_of_mut!(FB) };
    let mut fb = FbDevice64::new(&mut fbuf[..], W, H);
    let color_fn = |c: u16| Rgb565::from(RawU16::new(c));
    mark(stage);
    app.render_scene_map_photo_timed(
        None,
        &mut fb,
        Some(reader),
        None,
        Some(panorama),
        W as f32,
        H as f32,
        color_fn,
        &NoClock,
        None,
    );
    mark(STAGE_END);
}

#[no_mangle]
pub unsafe extern "C" fn _start() -> ! {
    let map = core::slice::from_raw_parts(MAP_BASE, param(0) as usize);
    let src: &'static MarkSource = (*core::ptr::addr_of_mut!(SOURCE)).write(MarkSource(map));
    let cache_slot = &mut *core::ptr::addr_of_mut!(CACHE);
    core::ptr::write_bytes(cache_slot.as_mut_ptr(), 0, 1);
    let cache = cache_slot.assume_init_ref();
    let Ok(tables) = MapTables::parse_in_place(src, &mut *core::ptr::addr_of_mut!(TABLES)) else { fail() };
    let reader = Reader::new(src, tables, cache);
    let Some(region) = tables.terrain() else { fail() };
    let Some(window) = WindowSource::new(src, region.offset, region.len) else { fail() };
    let window: &'static WindowSource<'static> = (*core::ptr::addr_of_mut!(WINDOW)).write(window);

    let (lat, lon) = (param(1) as i32, param(2) as i32);
    let heading_q4 = param(3) as u16;
    let measured = (param(4) != 0).then(|| f32::from_bits(param(5)));

    // The open, as `arena::claim_peak`.
    mark(TERRAIN);
    let terrain_slot = &mut *core::ptr::addr_of_mut!(TERRAIN_SLOT);
    if Terrain::init_at(terrain_slot.as_mut_ptr(), window).is_err() {
        fail()
    }
    let terrain = terrain_slot.assume_init_mut();
    let mut profile = PeakViewProfile::at(lat, lon, 0);
    profile.default_heading_q4 = heading_q4;
    let Some(ground) = terrain.eye_ground(lat, lon, measured) else { fail() };
    profile.set_ground(ground);
    mark(STAGE_END);
    mark(SUMMITS);
    let mut peaks = Candidates::new();
    if peak_view::collect_summits(&reader, (lat, lon), profile.observer_elevation_m, &[], &mut peaks).is_err() {
        fail()
    }
    mark(STAGE_END);
    mark(INIT);
    let mut framed = PeakViewProfile { peaks: &peaks, ..profile };
    framed.set_ground(ground);
    profile = framed.detached();
    let builder_slot = &mut *core::ptr::addr_of_mut!(BUILDER);
    Builder::init_at(builder_slot.as_mut_ptr(), &framed);
    let builder = builder_slot.assume_init_mut();
    mark(STAGE_END);

    // The build and the label passes, as `Hook::step`: 16 units at a time.
    let mut search = SummitSearch::default();
    let mut units = [0u32; 3];
    mark(BUILD_VIEW);
    while !builder.view_ready(heading_q4) {
        builder.step(terrain, 16);
        units[0] += 16;
    }
    mark(STAGE_END);
    mark(BUILD_REST);
    while !builder.complete() {
        builder.step(terrain, 16);
        units[1] += 16;
    }
    mark(STAGE_END);
    loop {
        mark(REFILL);
        if search.refill(builder, &reader).is_err() {
            fail()
        }
        mark(STAGE_END);
        if builder.complete() {
            break;
        }
        mark(LABELS);
        while !builder.complete() {
            builder.step(terrain, 16);
            units[2] += 16;
        }
        mark(STAGE_END);
    }
    if terrain.failed() {
        fail()
    }

    // The redraws: live at the heading, live turned by 30 degrees, and one summit selected.
    let app_slot = &mut *core::ptr::addr_of_mut!(APP);
    App::init_idle(app_slot.as_mut_ptr(), AppState::new(lon, lat, 1.0));
    let app = app_slot.assume_init_mut();
    app.state.peak_view_profile = Some(profile);
    publish(app, builder);
    if !app.show_peak_view() {
        fail()
    }
    app.set_peak_view_status(Status::Ready);
    app.state.compass_deg = Some(f32::from(heading_q4) / 4.0);
    draw(app, &reader, &builder.panorama, DRAW_LIVE);
    app.state.compass_deg = Some(f32::from((heading_q4 + 120) % 1440) / 4.0);
    draw(app, &reader, &builder.panorama, DRAW_TURNED);
    app.state.compass_deg = Some(f32::from(heading_q4) / 4.0);
    app.apply_gesture(Gesture::Step(1));
    draw(app, &reader, &builder.panorama, DRAW_BROWSE);

    let out = &mut *core::ptr::addr_of_mut!(PEAKS);
    let mut visible = 0;
    for (record, peak) in out.chunks_exact_mut(40).zip(builder.display_peaks()) {
        let name = peak.name.as_str().as_bytes();
        record[..name.len()].copy_from_slice(name);
        record[24] = name.len() as u8;
        record[25] = peak.visible as u8;
        record[26..28].copy_from_slice(&peak.azimuth_q4.to_le_bytes());
        record[28..30].copy_from_slice(&peak.angle_q4.to_le_bytes());
        record[30..32].copy_from_slice(&peak.elevation_m.unwrap_or(i16::MIN).to_le_bytes());
        record[32..36].copy_from_slice(&peak.distance_m.to_le_bytes());
        record[36..40].copy_from_slice(&peak.score.to_le_bytes());
        visible += peak.visible as u32;
    }
    *core::ptr::addr_of_mut!(STATS) = [
        profile.observer_elevation_m as u32,
        profile.fov_q4 as u32,
        profile.vertical_span_q4 as u32,
        builder.peaks.len() as u32,
        visible,
        units[0],
        units[1],
        units[2],
        core::ptr::addr_of!(builder.panorama) as u32,
        core::mem::size_of::<Panorama>() as u32,
        builder.panorama.has_incomplete_coverage() as u32,
        core::mem::size_of::<Builder>() as u32,
        core::mem::size_of::<Terrain>() as u32,
        0,
        0,
        0,
    ];
    mark(MARK_DONE);
    loop {}
}
