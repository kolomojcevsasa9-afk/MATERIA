//! Polling PS/2 mouse driver for the QEMU i8042 controller (ports 0x60/0x64).
//!
//! OVMF does not ship any USB mouse driver (only USB keyboard), so the
//! firmware exposes no pointer protocol for QEMU's pointing devices at all.
//! QEMU's built-in PS/2 mouse, however, is always present and receives the
//! host's relative mouse motion.
//!
//! The mouse is put into *remote mode*: it only produces a data sample when
//! we explicitly ask for one (command 0xEB). That keeps the shared i8042
//! data port race-free — asynchronous stream bytes would otherwise be
//! randomly consumed by the firmware's PS/2 keyboard driver.

const PS2_DATA: u16 = 0x60;
const PS2_STATUS: u16 = 0x64;
const PS2_COMMAND: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 0x01;
const STATUS_AUX_DATA: u8 = 0x20;

const ACK: u8 = 0xFA;

#[inline]
fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe { asm!("in al, dx", out("al") value, in("dx") port, options(nomem, nostack)) };
    value
}

#[inline]
fn outb(port: u16, value: u8) {
    unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack)) };
}

/// Wait until the i8042 input buffer (command/data) is free to accept a byte.
fn wait_write() {
    for _ in 0..100_000 {
        if inb(PS2_STATUS) & 0x02 == 0 {
            return;
        }
    }
}

/// Wait until the i8042 output buffer has a byte, or give up.
fn wait_read() -> bool {
    for _ in 0..100_000 {
        if inb(PS2_STATUS) & STATUS_OUTPUT_FULL != 0 {
            return true;
        }
    }
    false
}

fn send_command(cmd: u8) {
    wait_write();
    outb(PS2_COMMAND, cmd);
}

fn send_data(data: u8) {
    wait_write();
    outb(PS2_DATA, data);
}

/// Send a byte to the auxiliary (mouse) device and wait for its ACK.
fn send_mouse(cmd: u8) -> bool {
    send_command(0xD4);
    send_data(cmd);
    for _ in 0..1000 {
        if wait_read() {
            let status = inb(PS2_STATUS);
            let byte = inb(PS2_DATA);
            if status & STATUS_AUX_DATA != 0 && byte == ACK {
                return true;
            }
        }
    }
    false
}

/// Bring the PS/2 mouse into remote mode with one-sample-on-demand reads.
/// Returns false if the controller/mouse did not respond as expected.
pub fn init() -> bool {
    // Flush any stale bytes from the output buffer.
    for _ in 0..64 {
        if inb(PS2_STATUS) & STATUS_OUTPUT_FULL == 0 {
            break;
        }
        let _ = inb(PS2_DATA);
    }

    // Enable the auxiliary (mouse) port.
    send_command(0xA8);

    // Read the controller configuration byte: turn the AUX interrupt off
    // (remote mode needs no IRQs) and start the mouse clock line.
    send_command(0x20);
    if !wait_read() {
        return false;
    }
    let mut cfg = inb(PS2_DATA);
    cfg &= !0x02; // AUX interrupt off
    cfg &= !0x20; // mouse clock line enabled
    send_command(0x60);
    send_data(cfg);

    // Reset mouse defaults, switch to remote mode, enable the device.
    if !send_mouse(0xF6) {
        return false;
    }
    if !send_mouse(0xF0) {
        return false;
    }
    if !send_mouse(0xF4) {
        return false;
    }

    true
}

/// One decoded PS/2 mouse sample.
pub struct MouseDelta {
    pub dx: i32,
    pub dy: i32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

/// Request and decode one mouse sample from the controller.
///
/// Called once per frame: in remote mode the mouse answers command 0xEB with
/// exactly one three-byte sample, so no asynchronous FIFO race with the
/// firmware's keyboard driver can corrupt the byte stream.
///
/// Keyboard bytes encountered along the way are snooped for key events
/// (returned via `keys`) — most importantly the Windows / Super keys, which
/// the UEFI SimpleTextIn protocol never reports.
pub fn poll(out: &mut alloc::vec::Vec<MouseDelta>, keys: &mut alloc::vec::Vec<KeyEvent>) {
    // Snoop keyboard bytes already queued in the controller before asking
    // the mouse for a sample. AUX bytes found here are stale mouse data
    // (remote mode only speaks when asked) and are dropped.
    for _ in 0..32 {
        let status = inb(PS2_STATUS);
        if status & STATUS_OUTPUT_FULL == 0 {
            break;
        }
        let byte = inb(PS2_DATA);
        if status & STATUS_AUX_DATA == 0 {
            snoop_keyboard(byte, keys);
        }
    }

    send_command(0xD4);
    send_data(0xEB);

    // Read ACK followed by the three sample bytes, snooping any keyboard
    // bytes that show up in between (they carry no AUX flag).
    let mut packet = [0u8; 3];
    let mut have = 0usize;
    let mut got_ack = false;
    for _ in 0..16 {
        if !wait_read() {
            return;
        }
        let status = inb(PS2_STATUS);
        let byte = inb(PS2_DATA);
        if status & STATUS_AUX_DATA == 0 {
            snoop_keyboard(byte, keys); // keyboard byte — not ours
            continue;
        }
        if !got_ack {
            got_ack = byte == ACK;
            continue;
        }
        packet[have] = byte;
        have += 1;
        if have == 3 {
            let flags = packet[0];
            let dx = if flags & 0x10 != 0 {
                packet[1] as i32 - 256
            } else {
                packet[1] as i32
            };
            // PS/2 reports "up" as positive Y; the framebuffer Y axis grows
            // downwards, so invert it.
            let dy = if flags & 0x20 != 0 {
                256 - packet[2] as i32
            } else {
                -(packet[2] as i32)
            };
            out.push(MouseDelta {
                dx,
                dy,
                left: flags & 0x01 != 0,
                right: flags & 0x02 != 0,
                middle: flags & 0x04 != 0,
            });
            return;
        }
    }
}

// --- Keyboard snoop (translated set-1 scancodes) ---

/// Keys reported by the snoop parser.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ps2Key {
    W,
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Space,
    R,
}

/// One decoded keyboard make/break event.
pub struct KeyEvent {
    pub key: Ps2Key,
    pub pressed: bool,
}

static WIN_HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static EXT_PREFIX: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// True while either Windows key is held down (as seen on the i8042).
/// Both the firmware and our snoop may compete for bytes, so this reflects
/// the last make/break we observed.
pub fn win_held() -> bool {
    WIN_HELD.load(core::sync::atomic::Ordering::Relaxed)
}

// Translated set-1 make/break codes.
const SC_W_MAKE: u8 = 0x11;
const SC_W_BREAK: u8 = 0x91;
const SC_ENTER_MAKE: u8 = 0x1C;
const SC_ENTER_BREAK: u8 = 0x9C;
const SC_ESC_MAKE: u8 = 0x01;
const SC_ESC_BREAK: u8 = 0x81;
const SC_SPACE_MAKE: u8 = 0x39;
const SC_SPACE_BREAK: u8 = 0xB9;
const SC_R_MAKE: u8 = 0x13;
const SC_R_BREAK: u8 = 0x93;
// 0xE0-prefixed (extended) codes.
const SC_EXT_UP_MAKE: u8 = 0x48;
const SC_EXT_UP_BREAK: u8 = 0xC8;
const SC_EXT_DOWN_MAKE: u8 = 0x50;
const SC_EXT_DOWN_BREAK: u8 = 0xD0;
const SC_EXT_LEFT_MAKE: u8 = 0x4B;
const SC_EXT_LEFT_BREAK: u8 = 0xCB;
const SC_EXT_RIGHT_MAKE: u8 = 0x4D;
const SC_EXT_RIGHT_BREAK: u8 = 0xCD;
const SC_EXT_LWIN_MAKE: u8 = 0x1F;
const SC_EXT_LWIN_BREAK: u8 = 0x9F;
const SC_EXT_RWIN_MAKE: u8 = 0x27;
const SC_EXT_RWIN_BREAK: u8 = 0xA7;

/// Feed one translated set-1 keyboard byte into the snoop parser.
/// `break` codes carry bit 7; 0xE0 prefixes the extended (multimedia,
/// arrows, Win keys) codes and is remembered across calls.
fn snoop_keyboard(byte: u8, out: &mut alloc::vec::Vec<KeyEvent>) {
    use core::sync::atomic::Ordering::Relaxed;

    if EXT_PREFIX.swap(false, Relaxed) {
        let pressed = byte & 0x80 == 0;
        let make = byte & 0x7F;
        let key = match make {
            SC_EXT_UP_MAKE | SC_EXT_UP_BREAK => Some(Ps2Key::Up),
            SC_EXT_DOWN_MAKE | SC_EXT_DOWN_BREAK => Some(Ps2Key::Down),
            SC_EXT_LEFT_MAKE | SC_EXT_LEFT_BREAK => Some(Ps2Key::Left),
            SC_EXT_RIGHT_MAKE | SC_EXT_RIGHT_BREAK => Some(Ps2Key::Right),
            SC_ENTER_MAKE | SC_ENTER_BREAK => Some(Ps2Key::Enter),
            SC_EXT_LWIN_MAKE | SC_EXT_LWIN_BREAK | SC_EXT_RWIN_MAKE | SC_EXT_RWIN_BREAK => {
                WIN_HELD.store(pressed, Relaxed);
                None
            }
            _ => None,
        };
        if let Some(key) = key {
            out.push(KeyEvent { key, pressed });
        }
        return;
    }
    match byte {
        0xE0 => EXT_PREFIX.store(true, Relaxed),
        SC_W_MAKE => out.push(KeyEvent { key: Ps2Key::W, pressed: true }),
        SC_W_BREAK => out.push(KeyEvent { key: Ps2Key::W, pressed: false }),
        SC_ENTER_MAKE => out.push(KeyEvent { key: Ps2Key::Enter, pressed: true }),
        SC_ENTER_BREAK => out.push(KeyEvent { key: Ps2Key::Enter, pressed: false }),
        SC_ESC_MAKE => out.push(KeyEvent { key: Ps2Key::Escape, pressed: true }),
        SC_ESC_BREAK => out.push(KeyEvent { key: Ps2Key::Escape, pressed: false }),
        SC_SPACE_MAKE => out.push(KeyEvent { key: Ps2Key::Space, pressed: true }),
        SC_SPACE_BREAK => out.push(KeyEvent { key: Ps2Key::Space, pressed: false }),
        SC_R_MAKE => out.push(KeyEvent { key: Ps2Key::R, pressed: true }),
        SC_R_BREAK => out.push(KeyEvent { key: Ps2Key::R, pressed: false }),
        _ => {}
    }
}
