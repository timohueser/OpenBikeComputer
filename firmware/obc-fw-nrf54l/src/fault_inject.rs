//! Fault injection over VCOM, so the fault path can be tested again on a board. Each `fault <arg>`
//! line is echoed as `D L fault <arg>`, then fired. Each boot sends `D L boot …` with the reset
//! reason and the taken record.

use core::fmt::Write;
use core::mem::MaybeUninit;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;

/// Set by `fault early`, so the next boot panics right after its boot line.
#[link_section = ".fault_record"]
static mut EARLY: MaybeUninit<u32> = MaybeUninit::uninit();
const EARLY_SET: u32 = 0xEA51_FA17;

/// A fault for the boots to come, beside `EARLY`, so it outlives a soft reset. After a power-on the
/// word is noise, which matches neither value.
#[link_section = ".fault_record"]
static mut NEXT: MaybeUninit<u32> = MaybeUninit::uninit();
/// `fault panel 2`: every boot finds the display blob dead, until `fault panel 0`.
const NEXT_PANEL: u32 = 0x9A7E_0002;
/// `fault nocard`: the next boot's card bring-up fails as a missing card.
const NEXT_NO_CARD: u32 = 0x5DC0_0001;

/// `fault panel 1` or `2`: the display blob does not start, so every launch fails.
static PANEL_DEAD: AtomicBool = AtomicBool::new(false);
/// This boot's card bring-up fails.
static NO_CARD: AtomicBool = AtomicBool::new(false);
/// `fault card 1`: every card operation fails as a dead card would, until the next restart.
static CARD_DEAD: AtomicBool = AtomicBool::new(false);

fn next() -> u32 {
    // SAFETY: only `boot` and `command` touch the word, both on the thread executor.
    unsafe { addr_of_mut!(NEXT).cast::<u32>().read_volatile() }
}

fn set_next(v: u32) {
    // SAFETY: as in `next`.
    unsafe { addr_of_mut!(NEXT).cast::<u32>().write_volatile(v) }
}

fn say(args: core::fmt::Arguments) {
    let mut s: heapless::String<96> = heapless::String::new();
    let _ = s.write_fmt(args);
    obc_platform::debug_link::dfu_status(&s);
}

/// Send the boot line, then panic once if `fault early` asked for it.
pub(crate) async fn boot(restart: crate::fault::Restart) {
    let r = restart;
    say(format_args!(
        "L boot {:?} reas=0x{:x} rec={:?} count={}",
        r.reset,
        r.resetreas,
        r.record.map(|r| r.kind),
        crate::board::read_count().0
    ));
    if let Some(r) = r.record {
        say(format_args!(
            "L rec pc=0x{:08x} lr=0x{:08x} cfsr=0x{:08x} hfsr=0x{:08x} far=0x{:08x}",
            r.pc, r.lr, r.cfsr, r.hfsr, r.far
        ));
    }
    match next() {
        NEXT_PANEL => PANEL_DEAD.store(true, Ordering::Relaxed),
        NEXT_NO_CARD => {
            NO_CARD.store(true, Ordering::Relaxed);
            set_next(0);
        }
        _ => {}
    }
    // SAFETY: only `boot` and `command` touch the flag, both on the thread executor.
    let early = unsafe { addr_of_mut!(EARLY).cast::<u32>().read_volatile() } == EARLY_SET;
    if early {
        unsafe { addr_of_mut!(EARLY).cast::<u32>().write_volatile(0) };
        Timer::after_millis(100).await;
        panic!("injected early panic");
    }
}

/// Collect `bytes` into `line` and run each complete `fault …` line.
pub(crate) async fn feed(line: &mut heapless::Vec<u8, 24>, bytes: &[u8]) {
    for &b in bytes {
        if b != b'\n' {
            let _ = line.push(b);
            continue;
        }
        if let Some(arg) = line.strip_prefix(b"fault ") {
            command(core::str::from_utf8(arg).unwrap_or("").trim()).await;
        }
        line.clear();
    }
}

async fn command(arg: &str) {
    say(format_args!("L fault {}", arg));
    // Let the echo leave before the fault.
    Timer::after_millis(100).await;
    let (kind, k) = arg.split_once(' ').unwrap_or((arg, ""));
    let k = k.parse().unwrap_or(0);
    match kind {
        "panic" => panic!("injected panic"),
        "defmt" => defmt::panic!("injected defmt panic"),
        "udf" => udf(),
        "bus" => bus(),
        "stack" => say(format_args!("L stack returned {}", overflow(k))),
        "hpstack" => HP_STACK.signal(k),
        "spin" => loop {
            core::hint::spin_loop();
        },
        // SAFETY: see `boot`.
        "early" => unsafe { addr_of_mut!(EARLY).cast::<u32>().write_volatile(EARLY_SET) },
        "tear" => TEAR.store(k.clamp(1, 255) as u8, Ordering::Relaxed),
        "panel" => {
            set_next(if k == 2 { NEXT_PANEL } else { 0 });
            PANEL_DEAD.store(k != 0, Ordering::Relaxed);
            // Stop the running blob; every launch after this finds it dead.
            if k != 0 {
                crate::semmc::park_hart();
            }
        }
        "card" => CARD_DEAD.store(k != 0, Ordering::Relaxed),
        "nocard" => {
            set_next(NEXT_NO_CARD);
            crate::board::restart()
        }
        _ => say(format_args!("L fault unknown")),
    }
}

/// One line per durable ride checkpoint, so a board run sees the journal advance.
pub(crate) fn checkpoint(stats: &obc_route::RideStats) {
    say(format_args!("L ckpt dist={} moving={}", stats.distance_m, stats.moving_time_s));
}

/// Whether `fault panel` has killed the display blob: `start_flpr` then leaves the core parked.
pub(crate) fn panel_dead() -> bool {
    PANEL_DEAD.load(Ordering::Relaxed)
}

/// Whether `fault card` has killed the card for this boot.
pub(crate) fn card_dead() -> bool {
    CARD_DEAD.load(Ordering::Relaxed)
}

/// Whether `fault nocard` asked this boot to find no card.
pub(crate) fn no_card() -> bool {
    NO_CARD.load(Ordering::Relaxed)
}

/// Set by `fault tear K`: the lines the settings store may still write before it resets.
static TEAR: AtomicU8 = AtomicU8::new(0);

/// Count one line of an RRAM write against a pending `fault tear`; true for the line that ends it.
pub(crate) fn tear_line() -> bool {
    TEAR.try_update(Ordering::Relaxed, Ordering::Relaxed, |k| k.checked_sub(1)) == Ok(1)
}

#[inline(never)]
fn udf() -> ! {
    cortex_m::asm::udf()
}

#[inline(never)]
fn bus() {
    // SAFETY: none; the read is meant to fault.
    let v = unsafe { (0xE010_0000 as *const u32).read_volatile() };
    say(format_args!("L bus read returned 0x{:x}", v));
}

static HP_STACK: Signal<CriticalSectionRawMutex, u32> = Signal::new();

/// Overflows the stack on the SWI01 executor for `fault hpstack K`.
#[embassy_executor::task]
pub(crate) async fn hp_task() {
    let k = HP_STACK.wait().await;
    say(format_args!("L stack returned {}", overflow(k)));
}

#[inline(never)]
fn recurse(depth: u32) -> u32 {
    let mut pad = [0u8; 128];
    core::hint::black_box(&mut pad);
    if core::hint::black_box(depth) == u32::MAX {
        return 0;
    }
    recurse(depth + 1).wrapping_add(pad[(depth & 127) as usize] as u32)
}

/// Takes `P` more bytes of stack once, so the room left above MSPLIM at the overflow varies.
#[inline(never)]
fn offset_then_recurse<const P: usize>() -> u32 {
    let mut pad = [0u8; P];
    core::hint::black_box(&mut pad);
    recurse(0).wrapping_add(pad.first().copied().unwrap_or(0) as u32)
}

/// Recurse until the stack overflows, after taking 8·`k` more bytes (`k` up to 19).
fn overflow(k: u32) -> u32 {
    macro_rules! arms {
        ($($n:literal),*) => {
            match k { $($n => offset_then_recurse::<{ $n * 8 }>(),)* _ => recurse(0) }
        };
    }
    arms!(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19)
}
