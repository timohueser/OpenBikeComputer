//! Bare-metal render harness for instruction counting under an emulator. The host side maps the
//! OBCM bytes at MAP_BASE and the scene parameters at MMIO; every `Clock::now_us` call and every
//! `mark` is an MMIO write the host turns into a stage boundary.
#![no_std]
#![no_main]

use core::mem::MaybeUninit;
use core::panic::PanicInfo;

use embedded_graphics::pixelcolor::{raw::RawU16, Rgb565};
use obc_display::FbDevice64;
use obc_reader::{MapCache, MapTables, Reader, SliceSource};
use obc_render::{zoom_for_mpp, Clock, RenderConfig, RenderScratch, Viewport};

const MMIO: *mut u32 = 0x5000_0000 as *mut u32;
const MAP_BASE: *const u8 = 0x6000_0000 as *const u8;
const W: u32 = 240;
const H: u32 = 320;

#[inline(never)]
fn mark(id: u32) {
    unsafe { MMIO.add(64).write_volatile(id) }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    mark(0xDEAD);
    loop {}
}

struct MarkClock;
impl Clock for MarkClock {
    #[inline(never)]
    fn now_us(&self) -> u64 {
        mark(1);
        0
    }
}

static mut SCRATCH: MaybeUninit<RenderScratch> = MaybeUninit::uninit();
static mut CACHE: MaybeUninit<MapCache> = MaybeUninit::uninit();
static mut TABLES: MaybeUninit<MapTables> = MaybeUninit::uninit();
#[no_mangle]
#[used]
static mut FB: [u8; (W * H) as usize] = [0; (W * H) as usize];
#[no_mangle]
#[used]
static mut STATS: [u32; 32] = [0; 32];

fn param(i: usize) -> u32 {
    unsafe { MMIO.add(i).read_volatile() }
}

#[no_mangle]
pub unsafe extern "C" fn _start() -> ! {
    let map = core::slice::from_raw_parts(MAP_BASE, param(0) as usize);
    let src = SliceSource(map);
    let scratch = &mut *core::ptr::addr_of_mut!(SCRATCH);
    RenderScratch::init_zeroed(scratch.as_mut_ptr());
    let scratch = scratch.assume_init_mut();
    let cache_slot = &mut *core::ptr::addr_of_mut!(CACHE);
    core::ptr::write_bytes(cache_slot.as_mut_ptr(), 0, 1);
    let cache = cache_slot.assume_init_ref();
    let tables = match MapTables::parse_in_place(&src, &mut *core::ptr::addr_of_mut!(TABLES)) {
        Ok(t) => t,
        Err(_) => {
            mark(0xBAD0);
            loop {}
        }
    };
    let reader = Reader::new(&src, tables, cache);
    let (lon, lat) = (param(1) as i32, param(2) as i32);
    let mpp = f32::from_bits(param(3));
    let heading = f32::from_bits(param(4));
    let frames = param(5);
    let terrain = param(6) != 0;
    let bg = Rgb565::from(RawU16::new(reader.backdrop_style().map(|s| s.color).unwrap_or(0xFFFF)));
    let color_fn = |c: u16| Rgb565::from(RawU16::new(c));
    let vp = Viewport::new_rotated(W as f32, H as f32, lon, lat, zoom_for_mpp(mpp), heading);
    let fbuf = &mut *core::ptr::addr_of_mut!(FB);
    let stats_out = &mut *core::ptr::addr_of_mut!(STATS);
    if param(7) == 1 {
        // Text bench: the map chrome's haloed strings, as `halo_text` draws them (five passes).
        use embedded_graphics::prelude::Point;
        use obc_render::{Font, TextAlign};
        let mut fb = FbDevice64::new(&mut fbuf[..], W, H);
        let ink = color_fn(0x0000);
        let halo = |fb: &mut FbDevice64, s: &str, at: Point, font: Font| {
            obc_render::draw_text_halo(fb, s, at, font, TextAlign::Center, ink, color_fn(0xFFFF));
        };
        mark(0x100);
        mark(1);
        halo(&mut fb, "12:34", Point::new(120, 8), Font::Body);
        mark(1);
        halo(&mut fb, "Emmendingen", Point::new(120, 100), Font::Label);
        mark(1);
        halo(&mut fb, "500 m", Point::new(40, 280), Font::Label);
        mark(1);
        mark(1);
        mark(0x200);
        mark(0xD0E);
        loop {}
    }
    for f in 0..frames {
        mark(0x100 + f);
        let mut fb = FbDevice64::new(&mut fbuf[..], W, H);
        let s = scratch.render_timed(
            &mut fb,
            &reader,
            &vp,
            bg,
            RenderConfig { terrain_layer: terrain },
            color_fn,
            &MarkClock,
        );
        *stats_out = [
            s.lod as u32,
            s.chunks_visited as u32,
            s.features_tried as u32,
            s.features_drawn as u32,
            s.features_dropped as u32,
            s.points_tried as u32,
            s.points_drawn as u32,
            s.line_spans as u32,
            s.line_points as u32,
            s.poly_spans as u32,
            s.poly_points as u32,
            s.poly_rings as u32,
            s.map_chunk_hits,
            s.map_chunk_misses,
            s.map_sd_reads,
            s.map_bytes_read,
            s.stub_evictions,
            s.chunks_refetched,
            s.malformed_features,
            s.map_read_failures,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        mark(0x200 + f);
    }
    mark(0xD0E);
    loop {}
}
