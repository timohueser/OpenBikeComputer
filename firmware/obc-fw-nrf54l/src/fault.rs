//! What the device does on a fault. A panic, a HardFault (the other fault exceptions are not
//! enabled, so they escalate to it), an NMI or an unbound interrupt writes a [`Record`] and resets
//! at once through [`crate::board::reset`]. The next boot calls [`take`], which logs why the device
//! restarted and returns it. The firmware's one automatic restart ([`crate::board::restart_once`])
//! writes a record too, so that boot also counts as one no rider asked for.
//!
//! The record lives in the `.fault_record` section, which the startup code does not zero and which
//! lies below the stack, out of reach of the bootloader's stack at the top of RAM.
//!
//! This module also arms the stack limit (MSPLIM) at the true stack bottom before RAM is
//! initialised. The fault entry never needs room below it: it moves the stack pointer to the top
//! of the stack before anything is pushed, so a stack overflow cannot become a lockup.

use core::mem::MaybeUninit;
use core::panic::PanicInfo;
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicBool, Ordering};

/// Why this boot happened.
#[derive(Clone, Copy)]
pub(crate) struct Restart {
    pub(crate) reset: Reset,
    /// The raw RESETREAS value.
    pub(crate) resetreas: u32,
    pub(crate) record: Option<Record>,
}

impl Restart {
    /// Whether this boot follows a fault or a watchdog reset, which no rider asked for. A power-on
    /// or a reset pin may be the rider's own.
    pub(crate) fn after_fault(&self) -> bool {
        self.record.is_some() || matches!(self.reset, Reset::Watchdog | Reset::Lockup)
    }
}

/// The reset reason, by the RESETREAS bit that names it.
#[derive(Clone, Copy, Debug, PartialEq, defmt::Format)]
pub(crate) enum Reset {
    PowerOn,
    Pin,
    Watchdog,
    Soft,
    Lockup,
    Debugger,
    WakeFromOff,
    Other,
}

impl Reset {
    fn from_resetreas(v: u32) -> Self {
        match v {
            0 => Reset::PowerOn,
            _ if v & 1 << 7 != 0 => Reset::Lockup,
            _ if v & 0b110 != 0 => Reset::Watchdog,
            _ if v & 1 << 6 != 0 => Reset::Soft,
            _ if v & 1 != 0 => Reset::Pin,
            // CTRL-AP soft, hard and pin resets, and the debug interface.
            _ if v & (0b111 << 3 | 1 << 10) != 0 => Reset::Debugger,
            // GPIO, LPCOMP, GRTC, NFC and VBUS wakeups.
            _ if v & (0b11 << 8 | 0b11 << 11 | 1 << 14) != 0 => Reset::WakeFromOff,
            _ => Reset::Other,
        }
    }
}

/// What a fault left behind. For a fault, `pc` and `lr` are the stacked registers, 0 when the
/// stacked frame cannot be trusted. For a core panic, `pc` is the address of the source file name
/// in the ELF and `lr` the line. For a defmt panic, `pc` is the address of the call into defmt's
/// panic. Decode a `pc` with `addr2line -i` or `llvm-symbolizer` on the ELF: the call site sits
/// behind inlined frames.
#[derive(Clone, Copy)]
pub(crate) struct Record {
    pub(crate) kind: Kind,
    pub(crate) pc: u32,
    pub(crate) lr: u32,
    pub(crate) cfsr: u32,
    pub(crate) hfsr: u32,
    /// BFAR or MMFAR when CFSR marks it valid, else 0.
    pub(crate) far: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, defmt::Format)]
pub(crate) enum Kind {
    Panic,
    /// `defmt::panic!`, `defmt::unwrap!`, `defmt::assert!` and the like.
    DefmtPanic,
    Fault,
    StackOverflow,
    /// An NMI or an interrupt with no handler, by exception number.
    Interrupt(u16),
    /// The automatic restart for a lost panel or card.
    Restart,
}

impl Kind {
    fn encode(self) -> u32 {
        match self {
            Kind::Panic => 1,
            Kind::Fault => 2,
            Kind::StackOverflow => 3,
            Kind::Interrupt(n) => 4 | (n as u32) << 16,
            Kind::DefmtPanic => 5,
            Kind::Restart => 6,
        }
    }
    fn decode(v: u32) -> Option<Self> {
        match v & 0xFFFF {
            1 => Some(Kind::Panic),
            2 => Some(Kind::Fault),
            3 => Some(Kind::StackOverflow),
            4 => Some(Kind::Interrupt((v >> 16) as u16)),
            5 => Some(Kind::DefmtPanic),
            6 => Some(Kind::Restart),
            _ => None,
        }
    }
}

const MAGIC: u32 = 0x0BCF_A017;

/// The stored form: valid only with the magic and the CRC over the six words.
#[repr(C)]
struct Slot {
    magic: u32,
    words: [u32; 6],
    check: u32,
}

#[link_section = ".fault_record"]
static mut SLOT: MaybeUninit<Slot> = MaybeUninit::uninit();

fn crc(words: &[u32; 6]) -> u32 {
    let mut crc = obc_crc::Crc32::new();
    for w in words {
        crc.update(&w.to_le_bytes());
    }
    crc.finalize()
}

fn store(r: Record) {
    let words = [r.kind.encode(), r.pc, r.lr, r.cfsr, r.hfsr, r.far];
    let slot = Slot { magic: MAGIC, words, check: crc(&words) };
    // SAFETY: only the fault paths and the automatic restart, which never return, and `take` touch
    // the slot.
    unsafe { addr_of_mut!(SLOT).cast::<Slot>().write_volatile(slot) };
}

/// Record the automatic restart, just before its reset.
pub(crate) fn record_restart() {
    store(Record { kind: Kind::Restart, pc: 0, lr: 0, cfsr: 0, hfsr: 0, far: 0 });
}

/// Take the record (read it, then invalidate it, so each record is reported once), combine it with
/// the reset reason and log one line. Call once, early in `main`.
pub(crate) fn take(resetreas: u32) -> Restart {
    // SAFETY: any bit pattern is a `Slot`; nothing else touches the slot while `main` boots.
    let slot = unsafe { addr_of!(SLOT).cast::<Slot>().read_volatile() };
    unsafe { addr_of_mut!(SLOT).cast::<u32>().write_volatile(0) };
    let valid = slot.magic == MAGIC && slot.check == crc(&slot.words);
    let [kind, pc, lr, cfsr, hfsr, far] = slot.words;
    let record = Kind::decode(kind).filter(|_| valid).map(|kind| Record { kind, pc, lr, cfsr, hfsr, far });
    let restart = Restart { reset: Reset::from_resetreas(resetreas), resetreas, record };
    match restart.record {
        Some(r) => defmt::error!(
            "boot: {} reset (RESETREAS=0x{=u32:08x}) after {}: pc=0x{=u32:08x} lr=0x{=u32:08x} cfsr=0x{=u32:08x} hfsr=0x{=u32:08x} far=0x{=u32:08x}",
            restart.reset, restart.resetreas, r.kind, r.pc, r.lr, r.cfsr, r.hfsr, r.far
        ),
        None => defmt::info!("boot: {} reset (RESETREAS=0x{=u32:08x})", restart.reset, restart.resetreas),
    }
    restart
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    static PANICKED: AtomicBool = AtomicBool::new(false);
    cortex_m::interrupt::disable();
    // A panic inside the logging below keeps the first record and resets.
    if !PANICKED.swap(true, Ordering::Relaxed) {
        let (pc, lr) = info.location().map_or((0, 0), |l| (l.file().as_ptr() as u32, l.line()));
        store(Record { kind: Kind::Panic, pc, lr, cfsr: 0, hfsr: 0, far: 0 });
        // RTT never blocks in this image, so the message cannot delay the reset.
        defmt::error!("{}", defmt::Display2Format(info));
    }
    crate::board::reset()
}

/// Runs after defmt has printed the panic message. `ret` is the return address of the `bl` into
/// `_defmt_panic`; the call itself sits 4 bytes before it.
extern "C" fn on_defmt_panic(ret: u32) -> ! {
    let pc = (ret & !1).wrapping_sub(4);
    store(Record { kind: Kind::DefmtPanic, pc, lr: 0, cfsr: 0, hfsr: 0, far: 0 });
    crate::board::reset()
}

// The fault entry is HardFault, NMI and the default handler. It masks interrupts first, so a stray
// interrupt's handler cannot be preempted before the reset. Before anything touches the stack it
// loads MSP with the top of the stack: it never returns, so the old stack is not needed, and a
// push at or below MSPLIM would fault again inside HardFault and lock the core up.
//
// `_defmt_panic` replaces defmt's default, which calls `panic!` from inside defmt and so would
// record defmt's own source line. It passes its return address on before anything is pushed.
//
// `__pre_init` runs before RAM is initialised: the earliest point the stack limit can be armed.
core::arch::global_asm!(
    ".section .text.obc_fault_entry, \"ax\"",
    ".global HardFault",
    ".type HardFault, %function",
    ".thumb_func",
    "HardFault:",
    "cpsid i",
    "mrs r0, msp",
    "mov r1, lr",
    "ldr r2, =_stack_start",
    "msr msp, r2",
    "b {on_fault}",
    ".global NonMaskableInt",
    ".thumb_set NonMaskableInt, HardFault",
    ".global DefaultHandler",
    ".thumb_set DefaultHandler, HardFault",
    ".section .text.obc_defmt_panic, \"ax\"",
    ".global _defmt_panic",
    ".type _defmt_panic, %function",
    ".thumb_func",
    "_defmt_panic:",
    "cpsid i",
    "mov r0, lr",
    "b {on_defmt_panic}",
    ".section .text.obc_pre_init, \"ax\"",
    ".global __pre_init",
    ".type __pre_init, %function",
    ".thumb_func",
    "__pre_init:",
    "ldr r0, =_stack_end",
    "msr msplim, r0",
    "bx lr",
    on_fault = sym on_fault,
    on_defmt_panic = sym on_defmt_panic,
);

const SCB_ICSR: *const u32 = 0xE000_ED04 as *const u32;
const SCB_CFSR: *const u32 = 0xE000_ED28 as *const u32;
const SCB_HFSR: *const u32 = 0xE000_ED2C as *const u32;
const SCB_MMFAR: *const u32 = 0xE000_ED34 as *const u32;
const SCB_BFAR: *const u32 = 0xE000_ED38 as *const u32;
const MMARVALID: u32 = 1 << 7;
const MSTKERR: u32 = 1 << 4;
const STKERR: u32 = 1 << 12;
const BFARVALID: u32 = 1 << 15;
const STKOF: u32 = 1 << 20;

/// Runs on the fresh stack. `sp` is the stack pointer at entry and `exc_return` the EXC_RETURN
/// value. Nothing here may fault: a fault at HardFault priority is a lockup.
unsafe extern "C" fn on_fault(sp: u32, exc_return: u32) -> ! {
    extern "C" {
        static _stack_start: u32;
        static _stack_end: u32;
    }
    // SAFETY: SCB registers are always readable.
    let (icsr, cfsr, hfsr) = unsafe { (SCB_ICSR.read_volatile(), SCB_CFSR.read_volatile(), SCB_HFSR.read_volatile()) };
    let exception = icsr & 0x1FF;
    let far = match cfsr {
        _ if cfsr & BFARVALID != 0 => unsafe { SCB_BFAR.read_volatile() },
        _ if cfsr & MMARVALID != 0 => unsafe { SCB_MMFAR.read_volatile() },
        _ => 0,
    };
    let kind = match exception {
        _ if cfsr & STKOF != 0 => Kind::StackOverflow,
        3..=7 => Kind::Fault,
        n => Kind::Interrupt(n as u16),
    };
    // The frame was stacked on MSP with no callee registers (EXC_RETURN bits 2 and 5), the stacking
    // did not fail, and all 32 bytes of it lie inside the stack.
    let (bottom, top) = (addr_of!(_stack_end) as u32, addr_of!(_stack_start) as u32);
    let frame_ok = exc_return & 0b10_0100 == 0b10_0000
        && cfsr & (STKOF | STKERR | MSTKERR) == 0
        && sp.is_multiple_of(4)
        && (bottom..=top - 32).contains(&sp);
    let (pc, lr) = if frame_ok {
        let frame = sp as *const u32;
        // SAFETY: the frame lies inside the stack, checked above.
        unsafe { (frame.add(6).read_volatile(), frame.add(5).read_volatile()) }
    } else {
        (0, 0)
    };
    store(Record { kind, pc, lr, cfsr, hfsr, far });
    crate::board::reset()
}
