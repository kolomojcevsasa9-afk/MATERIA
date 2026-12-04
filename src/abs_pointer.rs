//! EFI_ABSOLUTE_POINTER_PROTOCOL support.
//!
//! OVMF exposes QEMU's `usb-tablet` only through the *absolute* pointer
//! protocol (driver `UsbMouseAbsolutePointerDxe`), not through
//! `EFI_SIMPLE_POINTER`. The `uefi` 0.9 crate does not define this protocol,
//! so it is declared manually here (plain C ABI struct, UEFI spec 2.9 §12.10).

use core::mem::MaybeUninit;

use uefi::data_types::Guid;
use uefi::proto::Protocol;
use uefi::{Event, Identify, Result, Status};

/// Absolute coordinate range and device capabilities.
#[repr(C)]
pub struct AbsolutePointerMode {
    pub absolute_min_x: u64,
    pub absolute_min_y: u64,
    pub absolute_min_z: u64,
    pub absolute_max_x: u64,
    pub absolute_max_y: u64,
    pub absolute_max_z: u64,
    pub attributes: u32,
}

/// Current absolute position and button state.
/// Bit 0 of `active_buttons` is the left button / touch-active flag,
/// bit 1 is the right button (UEFI spec 2.9 §12.10).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AbsolutePointerState {
    pub current_x: u64,
    pub current_y: u64,
    pub current_z: u64,
    pub active_buttons: u32,
}

/// EFI_ABSOLUTE_POINTER_PROTOCOL GUID: 2899c8f6-461d-4ea9-861b-1eb66f687a8e.
///
/// The `unsafe_guid`/`Protocol` derives from `uefi` 0.9 only work inside the
/// `uefi` crate itself, so the traits are implemented manually here.
impl Protocol for AbsolutePointer {}

unsafe impl Identify for AbsolutePointer {
    const GUID: Guid = Guid::from_values(
        0x2899c8f6,
        0x461d,
        0x4ea9,
        0x861b,
        [0x1e, 0xb6, 0x6f, 0x68, 0x7a, 0x8e],
    );
}

pub struct AbsolutePointer {
    reset: extern "efiapi" fn(this: &mut AbsolutePointer, extended_verification: bool) -> Status,
    get_state: extern "efiapi" fn(this: &AbsolutePointer, state: *mut AbsolutePointerState) -> Status,
    #[allow(dead_code)] // part of the UEFI protocol layout, unused by us
    wait_for_input: Event,
    mode: &'static AbsolutePointerMode,
}

impl AbsolutePointer {
    /// Resets the pointer device hardware.
    pub fn reset(&mut self, extended_verification: bool) -> Result {
        (self.reset)(self, extended_verification).into()
    }

    /// Retrieves the pointer's current state, if it changed since the last call.
    /// Returns `Ok(None)` on `EFI_NOT_READY` (no new input).
    pub fn read_state(&mut self) -> Result<Option<AbsolutePointerState>> {
        let mut state = MaybeUninit::<AbsolutePointerState>::uninit();
        match (self.get_state)(self, state.as_mut_ptr()) {
            Status::NOT_READY => Ok(None.into()),
            other => other.into_with_val(|| unsafe { Some(state.assume_init()) }),
        }
    }

    /// Returns the device's coordinate range information.
    pub fn mode(&self) -> &AbsolutePointerMode {
        self.mode
    }
}

