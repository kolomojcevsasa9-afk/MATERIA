//! PC speaker (i8042 gate + PIT channel 2) beeps.
//!
//! The classic beep path: PIT channel 2 is programmed to the wanted
//! frequency, then the speaker gate (bits 0-1 of port 0x61) is opened for
//! the beep duration using the UEFI Boot Services `stall()` call.

use uefi::data_types::CStr16;
use uefi::proto::console::text::Output;
use uefi::table::boot::BootServices;

const PIT_CMD_PORT: u16 = 0x43;
const PIT_CH2_PORT: u16 = 0x42;
const SPEAKER_PORT: u16 = 0x61;

/// PIT input clock (crystal frequency / 3) feeding channel 2.
const PIT_BASE_HZ: u32 = 1_193_182;

fn outb(port: u16, value: u8) {
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack));
    }
}

fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!("in al, dx", out("al") value, in("dx") port, options(nomem, nostack));
    }
    value
}

/// Blocking beep: plays `freq_hz` for `duration_ms` milliseconds.
/// Uses `stall()` so nothing else runs while the beep plays.
pub fn beep(bs: &BootServices, freq_hz: u32, duration_ms: u32) {
    if freq_hz == 0 || duration_ms == 0 {
        return;
    }
    // Channel 2, mode 3 (square wave), 16-bit binary divisor.
    let divisor = (PIT_BASE_HZ / freq_hz).max(1).min(65535) as u16;
    outb(PIT_CMD_PORT, 0xB6);
    outb(PIT_CH2_PORT, (divisor & 0xFF) as u8);
    outb(PIT_CH2_PORT, (divisor >> 8) as u8);

    // Open the gate and the speaker data line (bits 0-1 of port 0x61).
    outb(SPEAKER_PORT, inb(SPEAKER_PORT) | 0x03);
    bs.stall(duration_ms as usize * 1000);
    outb(SPEAKER_PORT, inb(SPEAKER_PORT) & !0x03);
}

/// Countdown alarm: three rising short beeps.
pub fn alarm(bs: &BootServices) {
    for i in 0..3 {
        beep(bs, 880 + i * 220, 120);
        bs.stall(80_000);
    }
}

/// Ring the host terminal bell via the UEFI serial console (BEL, 0x07).
/// With QEMU's `-serial stdio` this makes the *terminal* beep, so the alarm
/// is audible even when the VM has no audio backend configured.
pub fn serial_bell(stdout: &mut Output) {
    let bell = [0x0007u16, 0x0000];
    if let Ok(s) = CStr16::from_u16_with_nul(&bell) {
        let _ = stdout.output_string(s);
    }
}
