//! The critical-section implementation: nrf-mpsl 0.4.0's, with a correct reserved mask.
//!
//! MPSL's radio timing forbids `cpsid i` for longer than a few instructions, so a critical
//! section masks every interrupt in the NVIC except the three MPSL owns. nrf-mpsl 0.4.0 builds
//! that mask with `=`, and on the nRF54L `TIMER10` (133) shares a word with `RADIO_0` (138), so
//! its mask lets each critical section hold the radio interrupt back. Upstream fixed it after the
//! release (alexmoon/nrf-sdc `fc5a943384`); when a release carries it, delete this file and turn
//! `nrf-mpsl/critical-section-impl` back on.

use core::arch::asm;
use core::sync::atomic::{compiler_fence, AtomicBool, Ordering};

use cortex_m::peripheral::NVIC;
use embassy_nrf::interrupt::Interrupt;

const CS_LEN: usize = 10;
const RESERVED: [Interrupt; 3] = [Interrupt::RADIO_0, Interrupt::GRTC_3, Interrupt::TIMER10];

const fn bit(irq: Interrupt) -> (usize, u32) {
    let n = irq as usize;
    (n / 32, 1 << (n % 32))
}

const RESERVED_IRQS: [u32; CS_LEN] = {
    let mut irqs = [0; CS_LEN];
    let mut i = 0;
    while i < RESERVED.len() {
        let (word, mask) = bit(RESERVED[i]);
        irqs[word] |= mask;
        i += 1;
    }
    irqs
};

// Each reserved interrupt keeps its bit in the mask.
const _: () = {
    let mut i = 0;
    while i < RESERVED.len() {
        let (word, mask) = bit(RESERVED[i]);
        assert!(RESERVED_IRQS[word] & mask != 0);
        i += 1;
    }
};

static mut CS_MASK: [u32; CS_LEN] = [0; CS_LEN];
static CS_FLAG: AtomicBool = AtomicBool::new(false);

#[inline]
unsafe fn raw_critical_section<R>(f: impl FnOnce() -> R) -> R {
    let primask: u32;
    asm!("mrs {}, PRIMASK", out(reg) primask);
    asm!("cpsid i");
    compiler_fence(Ordering::SeqCst);
    let r = f();
    compiler_fence(Ordering::SeqCst);
    if primask & 1 == 0 {
        asm!("cpsie i");
    }
    r
}

struct CriticalSection;
critical_section::set_impl!(CriticalSection);

unsafe impl critical_section::Impl for CriticalSection {
    unsafe fn acquire() -> bool {
        let nvic = &*NVIC::PTR;
        let nested_cs = CS_FLAG.load(Ordering::SeqCst);
        if !nested_cs {
            raw_critical_section(|| {
                CS_FLAG.store(true, Ordering::Relaxed);
                let saved = &mut *core::ptr::addr_of_mut!(CS_MASK);
                for (i, word) in saved.iter_mut().enumerate() {
                    *word = nvic.icer[i].read();
                }
                for (i, reserved) in RESERVED_IRQS.iter().enumerate() {
                    nvic.icer[i].write(!reserved);
                }
                // Arm DAI0321A 4.6: no disabled interrupt fires after the DSB and ISB.
                cortex_m::asm::dsb();
                cortex_m::asm::isb();
            });
        }
        compiler_fence(Ordering::SeqCst);
        nested_cs
    }

    unsafe fn release(nested_cs: bool) {
        compiler_fence(Ordering::SeqCst);
        let nvic = &*NVIC::PTR;
        if !nested_cs {
            raw_critical_section(|| {
                CS_FLAG.store(false, Ordering::Relaxed);
                let saved = &*core::ptr::addr_of!(CS_MASK);
                for (i, word) in saved.iter().enumerate() {
                    nvic.iser[i].write(word & !RESERVED_IRQS[i]);
                }
            });
        }
    }
}
