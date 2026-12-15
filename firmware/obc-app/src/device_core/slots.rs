use crate::ble::{BondEffect, BondOutcome};
use crate::catalog_state::{CatalogEffect, CatalogOutcome};
use crate::device_core::storage_info::{StorageInfoEffect, StorageInfoOutcome};
use crate::dfu::{DfuEffect, DfuOutcome};
use crate::metadata::{MetadataEffect, MetadataOutcome};
use crate::navigator::{NavigatorEffect, NavigatorOutcome};
use crate::recorder::{RecorderEffect, RecorderOutcome};
use crate::settings::{SettingsEffect, SettingsOutcome};

/// A [`Slot::try_put`] that found the slot occupied, carrying the rejected value back to its owner.
/// Named rather than a bare `Err(T)`, so a caller's `if let Err(full)` reads as "the slot was busy,
/// keep this" rather than "this value is bad".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotFull<T> {
    /// The value that did not fit. Its owner keeps it and offers it again on the next pass.
    pub rejected: T,
}

/// One bounded output slot: capacity one, first value wins.
///
/// A newtype over `Option<T>` so the capacity-one rule is enforced by the type rather than policed
/// at every call site: a plain `Option` would let any writer overwrite an unconsumed effect with
/// `=`. Deliberately not `Clone` or `Copy` either, because the slot fields are `pub` and a copied
/// slot could be drained beside the original.
#[derive(Debug, PartialEq, Eq)]
pub struct Slot<T> {
    held: Option<T>,
}

impl<T> Slot<T> {
    pub const fn new() -> Self {
        Slot { held: None }
    }

    /// Fill the slot, or refuse and hand `value` back when it is already full. Never overwrites.
    pub fn try_put(&mut self, value: T) -> Result<(), SlotFull<T>> {
        if self.held.is_some() {
            return Err(SlotFull { rejected: value });
        }
        self.held = Some(value);
        Ok(())
    }

    /// Take the held value, emptying the slot. The executor's "consume at most once" is this call.
    pub fn take(&mut self) -> Option<T> {
        self.held.take()
    }

    /// Take the held value only when `pick` accepts it, so an executor serves one kind and leaves
    /// the rest.
    pub fn take_if(&mut self, pick: impl FnOnce(&T) -> bool) -> Option<T> {
        self.held.take_if(|value| pick(value))
    }

    /// Inspect admission without consuming the operation that still waits.
    pub fn as_ref(&self) -> Option<&T> {
        self.held.as_ref()
    }

    /// Whether the slot holds nothing: the admission test before issuing a new operation.
    pub fn is_empty(&self) -> bool {
        self.held.is_none()
    }
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot::new()
    }
}

/// Macro for the two eight-field slot structs. They differ only in which types their fields hold,
/// and writing `new`, `Default` and `has_pending` twice by hand leaves eight places to forget a
/// domain.
macro_rules! domain_slots {
    ($(#[$meta:meta])* $name:ident { $( $(#[$field_meta:meta])* $field:ident : $ty:ty ),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Default, PartialEq, Eq)]
        pub struct $name {
            $( $(#[$field_meta])* pub $field: Slot<$ty>, )+
        }

        impl $name {
            pub const fn new() -> Self {
                $name { $( $field: Slot::new(), )+ }
            }

            pub fn has_pending(&self) -> bool {
                $( if !self.$field.is_empty() { return true; } )+
                false
            }
        }
    };
}

domain_slots! {
    /// What DeviceCore asks the platform to do this pass — one bounded operation per domain.
    ///
    /// The executor takes each field it can serve, performs exactly that operation, and answers
    /// through the matching [`OutcomeSlots`] field. A field it cannot serve is simply left; the
    /// domain re-offers it next pass.
    EffectSlots {
        catalog: CatalogEffect,
        recorder: RecorderEffect,
        navigator: NavigatorEffect,
        metadata: MetadataEffect,
        settings: SettingsEffect,
        dfu: DfuEffect,
        bond: BondEffect,
        storage_info: StorageInfoEffect,
    }
}

domain_slots! {
    /// What the platform finished since the last pass — one terminal result per domain.
    ///
    /// DeviceCore consumes these first, before anything else in a pass, and each domain validates
    /// its own [`OperationToken`](super::OperationToken) before believing a word of it.
    OutcomeSlots {
        catalog: CatalogOutcome,
        recorder: RecorderOutcome,
        navigator: NavigatorOutcome,
        metadata: MetadataOutcome,
        settings: SettingsOutcome,
        dfu: DfuOutcome,
        bond: BondOutcome,
        storage_info: StorageInfoOutcome,
    }
}

// Layout tripwires, at 64-bit host ceilings. Both structs are per-pass values on the executor's
// stack, but they cross the seam on every pass, and a growth here means a payload crept into a
// message. `OutcomeSlots` is dominated by `DfuOutcome`'s two fixed 32-byte version strings.
const _: () = assert!(core::mem::size_of::<EffectSlots>() <= 216, "eight bounded effects, no payloads");
const _: () = assert!(core::mem::size_of::<OutcomeSlots>() <= 248, "eight bounded outcomes, no payloads");
