#![no_std]
#![no_main]
#![feature(abi_efiapi)]
#![feature(default_alloc_error_handler)]
#![feature(asm)]

extern crate alloc;

mod abs_pointer;
mod font;
mod hda;
mod pc_speaker;
mod ps2_mouse;
mod synth;

use abs_pointer::AbsolutePointer;
use alloc::string::String;
use alloc::vec::Vec;
use uefi::prelude::*;
use uefi::proto::console::gop::GraphicsOutput;
use uefi::proto::console::pointer::*;
use uefi::proto::console::text::{Key, ScanCode};
use uefi::proto::device_path::DevicePath;
use uefi::table::boot::MemoryType;
use uefi::table::cfg;
use uefi::table::runtime::ResetType;

/// Which SDF window content is shown. `None` means only the menu is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ModalKind {
    SystemInfo,
    GopTest,
    Timer,
}

/// Countdown timer state. Time is taken from the UEFI RTC (via
/// `get_time()`), so the countdown survives even if the loop hiccups.
struct TimerState {
    /// Configured duration in seconds (also the value shown when paused).
    duration_secs: u32,
    /// RTC seconds-of-day snapshot taken when the countdown was started.
    started_at: u32,
    /// Remaining seconds at the moment the countdown was started.
    started_remaining: u32,
    running: bool,
    finished: bool,
}

impl TimerState {
    fn new(duration_secs: u32) -> Self {
        TimerState {
            duration_secs,
            started_at: 0,
            started_remaining: duration_secs,
            running: false,
            finished: false,
        }
    }

    /// Seconds of day (00:00:00 UTC) from the RTC; 0 if the read fails.
    fn rtc_now(st: &SystemTable<Boot>) -> u32 {
        if let Ok(completion) = st.runtime_services().get_time() {
            let t = completion.unwrap();
            (t.hour() as u32) * 3600 + (t.minute() as u32) * 60 + t.second() as u32
        } else {
            0
        }
    }

    /// Remaining seconds right now, given the current RTC seconds-of-day.
    /// Midnight is crossed by treating a backwards clock jump as a full-day
    /// wrap (the countdown can never legitimately exceed a day).
    fn remaining_secs(&self, now: u32) -> u32 {
        if !self.running {
            return if self.finished { 0 } else { self.duration_secs };
        }
        let elapsed = if now >= self.started_at {
            now - self.started_at
        } else {
            now + 86400 - self.started_at
        };
        self.started_remaining.saturating_sub(elapsed)
    }

    fn start(&mut self, now: u32) {
        self.started_at = now;
        self.started_remaining = self.duration_secs;
        self.running = true;
        self.finished = false;
    }

    /// Pause: fold the remaining time back into the configured duration.
    fn pause(&mut self, now: u32) {
        self.duration_secs = self.remaining_secs(now);
        self.running = false;
    }

    fn reset(&mut self) {
        self.running = false;
        self.finished = false;
    }
}

/// Full window state: content plus the classic window management toggles.
#[derive(Clone, Copy, PartialEq, Eq)]
struct WindowState {
    kind: ModalKind,
    minimized: bool,
    maximized: bool,
}

/// Title-bar button currently under the cursor (drives the hover highlight).
#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverBtn {
    None,
    Close,
    Maximize,
    Minimize,
    TimerMinus,
    TimerPlus,
    TimerStart,
    TimerReset,
}

#[entry]
fn efi_main(_image_handle: Handle, mut system_table: SystemTable<Boot>) -> Status {
    uefi_services::init(&mut system_table).unwrap().unwrap();

    let boot_services = system_table.boot_services();

    // All SimplePointer instances (QEMU may expose several pointing devices:
    // PS/2, USB mouse, USB tablet, ...). locate_protocol() returns only the
    // first instance, which is not necessarily the one that actually carries
    // the tablet data, so every handle is polled each frame.
    let mut pointer_handles: alloc::vec::Vec<(Handle, *mut Pointer)> = alloc::vec::Vec::new();
    if let Ok(handles) = boot_services.find_handles::<Pointer>() {
        for h in handles.unwrap() {
            if let Ok(cell) = boot_services.handle_protocol::<Pointer>(h) {
                let p = cell.unwrap().get() as *mut Pointer;
                unsafe { let _ = (*p).reset(false); }
                pointer_handles.push((h, p));
            }
        }
    }
    let mut pointer = pointer_handles.first().map(|(_, p)| unsafe { &mut **p });

    // OVMF exposes QEMU's usb-tablet (mouse / touchpad) via the ABSOLUTE pointer
    // protocol, not SimplePointer — so this is the primary input path under QEMU.
    let abs_pointer_proto = boot_services.locate_protocol::<AbsolutePointer>().ok();
    let mut abs_pointer = abs_pointer_proto.map(|p| unsafe { &mut *p.unwrap().get() });
    if let Some(ref mut ap) = abs_pointer {
        let _ = ap.reset(false);
    }

    // Diagnostics (visible on the serial console when running QEMU with -serial stdio)
    log::info!("SimplePointer handles found: {}", pointer_handles.len());
    log::info!("AbsolutePointer protocol present: {}", abs_pointer.is_some());

    // OVMF has no USB mouse driver, so the PS/2 mouse (always present under
    // QEMU) is the primary input path for cursor movement.
    let ps2_ready = ps2_mouse::init();
    log::info!("PS/2 mouse init: {}", ps2_ready);

    // Audio: math synthesis engine rendered into an HD Audio DMA ring.
    // Without an HDA controller the classic PC speaker is the fallback.
    let mut hda = hda::HdaOut::init(&system_table);
    let mut synth = synth::Synth::new();
    log::info!(
        "AUDIO: {}",
        if hda.is_some() { "HD-Audio PCM engine" } else { "PC speaker fallback" }
    );
    // Startup chime doubles as the audio self-test. It is scheduled at
    // absolute sample SCHED_LEAD, which lands in DMA buffer 0 — so buffer 0
    // is rendered here, before playback starts, and the stream is started
    // only afterwards.
    let now0 = hda.as_ref().map(|h| h.played_samples()).unwrap_or(0);
    synth.preset_chime(now0);
    // Heartbeat: a short 880 Hz beep once per second, scheduled by the
    // math synth and serviced in audio_service(). First beep 1 s after
    // the stream starts.
    synth.enable_heartbeat(now0);
    if let Some(h) = hda.as_mut() {
        synth.render_stereo(h.buffer_slice_mut(0), 0);
        h.mark_first_filled();
        h.start();
    }

    let _device_path = boot_services.locate_protocol::<DevicePath>().ok();

    let gop_proto = boot_services
        .locate_protocol::<GraphicsOutput>()
        .expect("GOP not supported");
    let gop = unsafe { &mut *gop_proto.unwrap().get() };

    let info = gop.current_mode_info();
    let (width, height) = info.resolution();

    // Prerender one static buffer per menu item.
    let menu_items = [
        "System & Protocols Info",
        "Graphics Test (GOP)",
        "Timer (Countdown)",
        "Reboot System",
        "Shutdown",
    ];
    let mut back_buffers: Vec<Vec<u32>> = menu_items
        .iter()
        .map(|_| alloc::vec![0u32; width * height])
        .collect();
    for i in 0..menu_items.len() {
        render_sdf_ui_static(width, height, i, &menu_items, &mut back_buffers[i]);
    }

    let mut selected = 0;
    let mut prev_selected = 0;

    // Currently open SDF window (modal). While one is open, menu hover and
    // clicks are ignored; the window is managed with its title-bar buttons
    // (minimize / maximize / close), a right click, or Win+W / Esc on the
    // keyboard.
    let mut modal: Option<WindowState> = None;
    let mut prev_modal: Option<WindowState> = None;
    // Title-bar button under the cursor (hover highlight); assigned at the
    // top of every loop iteration before it is read.
    let mut hover: HoverBtn;
    let mut prev_hover = HoverBtn::None;
    // Text lines rendered inside the window body (filled when it opens).
    let mut modal_lines: Vec<String> = Vec::new();
    // Countdown timer app state (used while the Timer window is open).
    let mut timer = TimerState::new(300);
    // Last remaining-seconds value rendered into the timer window; used to
    // trigger a full redraw once per second tick.
    let mut last_timer_rem: Option<u32> = None;
    // RTC second of the last heartbeat beep (PC speaker fallback, used only
    // when there is no HD Audio controller).
    let mut last_heartbeat_sec = u32::MAX;
    // Pristine composited frame (menu background + window, without cursor)
    // used as the restore source for dirty-rect updates while a window is open.
    let mut modal_bg = alloc::vec![0u32; width * height];

    let mut cursor_x = (width / 2) as i32;
    let mut cursor_y = (height / 2) as i32;
    let mut _cursor_z = 0; // Z coordinate (wheel / depth)
    let mut prev_cursor_x = cursor_x;
    let mut prev_cursor_y = cursor_y;
    let mut prev_left_button = false;
    let mut prev_right_button = false;

    const TRAIL_LEN: usize = 14;
    let mut cursor_history = [(cursor_x, cursor_y); TRAIL_LEN];

    // Triple buffering (Mailbox / Fast Sync): Back Buffer A and Back Buffer B + Screen Framebuffer
    let mut back_buffer_a = alloc::vec![0u32; width * height];
    let mut back_buffer_b = alloc::vec![0u32; width * height];
    let mut mailbox_index = 0;

    // Initial output via Mailbox triple buffering without tearing
    back_buffer_a.copy_from_slice(&back_buffers[selected]);
    draw_cursor_trail(width, height, &mut back_buffer_a, &cursor_history);
    draw_windows_cursor_on_buffer(width, height, &mut back_buffer_a, cursor_x, cursor_y);
    copy_to_framebuffer(gop, width, height, &back_buffer_a);
    // Region of the framebuffer that currently differs from the static menu
    // background (cursor + trail sprites). Used for dirty-rect updates.
    let mut prev_drawn = frame_draw_rect(&cursor_history, cursor_x, cursor_y);

    // 120 FPS Ultra-Responsive Loop with Mailbox Triple Buffering (Fast Sync) for zero latency and zero tearing
    let mut frame_counter: u64 = 0;
    loop {
        // Lightning-fast mouse and touchpad polling.
        // Absolute pointer first (QEMU usb-tablet under OVMF, touchscreens);
        // relative SimplePointer as fallback (physical mice / laptop touchpads).
        // Polled first so the cursor position is applied to the very frame being rendered.
        if abs_pointer.is_none() {
            if let Some(p) = system_table.boot_services().locate_protocol::<AbsolutePointer>().ok() {
                abs_pointer = Some(unsafe { &mut *p.unwrap().get() });
                if let Some(ref mut ap) = abs_pointer {
                    let _ = ap.reset(false);
                }
            }
        }

        // Re-scan for newly installed SimplePointer handles occasionally:
        // OVMF's USB bus driver connects pointing devices asynchronously, so
        // a USB mouse / tablet can appear after the initial scan.
        // NB: frame_counter counts loop iterations (incremented at the bottom
        // of the loop), otherwise the scan would run on every iteration while
        // the screen is idle.
        if frame_counter % 60 == 0 {
            if let Ok(handles) = system_table.boot_services().find_handles::<Pointer>() {
                for h in handles.unwrap() {
                    if let Ok(cell) = system_table.boot_services().handle_protocol::<Pointer>(h) {
                        let p = cell.unwrap().get() as *mut Pointer;
                        if !pointer_handles.iter().any(|&(_, ep)| ep == p) {
                            unsafe { let _ = (*p).reset(false); }
                            pointer_handles.push((h, p));
                            log::info!("SimplePointer handle discovered in loop");
                        }
                    }
                }
            }
        }

        let mut moved = false;
        let mut left_pressed = prev_left_button;
        let mut right_pressed = prev_right_button;

        // Poll the PS/2 mouse (primary path under QEMU: OVMF has no USB
        // mouse driver, so no pointer protocol ever carries the tablet).
        // The same controller read also snoops keyboard scancodes: the UEFI
        // SimpleTextIn protocol never reports the Windows (Super) keys, so
        // Win+W is detected directly on the i8042.
        if ps2_ready {
            let mut deltas = alloc::vec::Vec::new();
            let mut keys = alloc::vec::Vec::new();
            ps2_mouse::poll(&mut deltas, &mut keys);
            for d in deltas {
                const SENSITIVITY: i32 = 2;
                cursor_x = ((cursor_x as i64 + d.dx as i64 * SENSITIVITY as i64).clamp(0, (width - 1) as i64)) as i32;
                cursor_y = ((cursor_y as i64 + d.dy as i64 * SENSITIVITY as i64).clamp(0, (height - 1) as i64)) as i32;
                if d.dx != 0 || d.dy != 0 {
                    moved = true;
                }
                // Each PS/2 sample always carries the full current button
                // state (bit set = pressed), not an edge — so the last
                // sample of the frame wins for both buttons.
                left_pressed = d.left;
                right_pressed = d.right;
            }
            for k in keys {
                if !k.pressed {
                    continue;
                }
                match k.key {
                    ps2_mouse::Ps2Key::Up => {
                        cursor_y -= 24;
                        if cursor_y < 0 { cursor_y = 0; }
                        if modal.is_none() {
                            if selected > 0 { selected -= 1; } else { selected = menu_items.len() - 1; }
                        }
                    }
                    ps2_mouse::Ps2Key::Down => {
                        cursor_y += 24;
                        if cursor_y >= height as i32 { cursor_y = (height - 1) as i32; }
                        if modal.is_none() {
                            if selected < menu_items.len() - 1 { selected += 1; } else { selected = 0; }
                        }
                    }
                    ps2_mouse::Ps2Key::Left => {
                        cursor_x -= 24;
                        if cursor_x < 0 { cursor_x = 0; }
                    }
                    ps2_mouse::Ps2Key::Right => {
                        cursor_x += 24;
                        if cursor_x >= width as i32 { cursor_x = (width - 1) as i32; }
                    }
                    ps2_mouse::Ps2Key::Enter => {
                        if modal.is_none() {
                            match selected {
                                0 => open_system_info_modal(&mut system_table, &mut modal, &mut modal_lines, ps2_ready, pointer_handles.len()),
                                1 => open_gop_test_modal(&mut modal, &mut modal_lines),
                                2 => open_timer_modal(&mut modal),
                                3 => system_table.runtime_services().reset(ResetType::Warm, Status::SUCCESS, None),
                                4 => system_table.runtime_services().reset(ResetType::Shutdown, Status::SUCCESS, None),
                                _ => {}
                            }
                        }
                    }
                    // Space and R drive the countdown while the Timer
                    // window is open.
                    ps2_mouse::Ps2Key::Space => {
                        if let Some(st) = modal {
                            if st.kind == ModalKind::Timer {
                                let now = TimerState::rtc_now(&system_table);
                                toggle_timer(&mut timer, now);
                            }
                        }
                    }
                    ps2_mouse::Ps2Key::R => {
                        if let Some(st) = modal {
                            if st.kind == ModalKind::Timer {
                                timer.reset();
                            }
                        }
                    }
                    // Win+W closes the open window.
                    ps2_mouse::Ps2Key::W => {
                        if modal.is_some() && ps2_mouse::win_held() {
                            modal = None;
                        }
                    }
                    ps2_mouse::Ps2Key::Escape => {
                        if modal.is_some() {
                            modal = None;
                        }
                    }
                }
            }
        }

        // Every SimplePointer instance is polled and merged: the last device
        // that reported a new state wins. A relative device (mouse / touchpad)
        // may coexist with an absolute one (usb-tablet / touchscreen), and
        // several SimplePointer instances may coexist with each other.
        for (dev_idx, &(_, ph)) in pointer_handles.iter().enumerate() {
            let ptr = unsafe { &mut *ph };
            match ptr.read_state() {
                Ok(completion) => {
                    if let Some(state) = completion.unwrap() {
                        let (dx, dy, dz) = state.relative_movement;
                        if dx != 0 || dy != 0 || dz != 0 {
                            // Relative devices report counts, not pixels — scale for usable speed.
                            const SENSITIVITY: i32 = 2;
                            cursor_x = ((cursor_x as i64 + (dx as i64) * SENSITIVITY as i64).clamp(0, (width - 1) as i64)) as i32;
                            cursor_y = ((cursor_y as i64 + (dy as i64) * SENSITIVITY as i64).clamp(0, (height - 1) as i64)) as i32;
                            _cursor_z += dz;
                            moved = true;
                        }
                        left_pressed = state.button.0;
                        right_pressed = state.button.1;
                    }
                }
                Err(err) => {
                    log::info!("SimplePointer read_state error: {:?}", err.status());
                }
            }
        }

        if let Some(ref mut ap) = abs_pointer {
            if let Ok(completion) = ap.read_state() {
                if let Some(state) = completion.unwrap() {
                    // Map absolute device coordinates onto the framebuffer
                    let (min_x, max_x) = (ap.mode().absolute_min_x, ap.mode().absolute_max_x);
                    let (min_y, max_y) = (ap.mode().absolute_min_y, ap.mode().absolute_max_y);
                    if max_x > min_x && max_y > min_y {
                        let fx = (state.current_x.saturating_sub(min_x)) as u32 as f32 / (max_x - min_x) as f32;
                        let fy = (state.current_y.saturating_sub(min_y)) as u32 as f32 / (max_y - min_y) as f32;
                        let nx = ((fx * (width - 1) as u32 as f32) as i32).max(0).min((width - 1) as i32);
                        let ny = ((fy * (height - 1) as u32 as f32) as i32).max(0).min((height - 1) as i32);
                        if nx != cursor_x || ny != cursor_y {
                            cursor_x = nx;
                            cursor_y = ny;
                            moved = true;
                        }
                    }
                    left_pressed = state.active_buttons & 0x1 != 0;
                    // Bit 1 of ActiveButtons is the right button (UEFI spec 2.9 §12.10).
                    right_pressed = state.active_buttons & 0x2 != 0;
                }
            }
        }

        if moved {
            if cursor_x < 0 { cursor_x = 0; }
            if cursor_x >= width as i32 { cursor_x = (width - 1) as i32; }
            if cursor_y < 0 { cursor_y = 0; }
            if cursor_y >= height as i32 { cursor_y = (height - 1) as i32; }
        }

        if left_pressed && !prev_left_button {
            if let Some(st) = modal {
                // A window is open: its title-bar buttons react to clicks.
                let layout = modal_layout(width, height, st);
                if layout.close.contains(cursor_x, cursor_y) {
                    modal = None;
                } else if layout.maximize.contains(cursor_x, cursor_y) {
                    modal = Some(WindowState { maximized: !st.maximized, minimized: false, ..st });
                } else if layout.minimize.contains(cursor_x, cursor_y) {
                    modal = Some(WindowState { minimized: true, maximized: false, ..st });
                } else if st.minimized && layout.window.contains(cursor_x, cursor_y) {
                    // Click on the collapsed title bar restores the window.
                    modal = Some(WindowState { minimized: false, ..st });
                } else if st.kind == ModalKind::Timer {
                    // Timer control buttons in the window body.
                    let buttons = timer_button_layout(layout.body);
                    if !st.minimized && buttons[0].contains(cursor_x, cursor_y) {
                        timer.duration_secs =
                            (timer.duration_secs.saturating_sub(10)).max(TIMER_MIN_SECS);
                    } else if !st.minimized && buttons[1].contains(cursor_x, cursor_y) {
                        timer.duration_secs =
                            (timer.duration_secs + 10).min(TIMER_MAX_SECS);
                    } else if !st.minimized && buttons[2].contains(cursor_x, cursor_y) {
                        let now = TimerState::rtc_now(&system_table);
                        toggle_timer(&mut timer, now);
                    } else if !st.minimized && buttons[3].contains(cursor_x, cursor_y) {
                        timer.reset();
                    }
                }
            } else {
                match selected {
                    0 => {
                        open_system_info_modal(&mut system_table, &mut modal, &mut modal_lines, ps2_ready, pointer_handles.len());
                    }
                    1 => {
                        open_gop_test_modal(&mut modal, &mut modal_lines);
                    }
                    2 => {
                        open_timer_modal(&mut modal);
                    }
                    3 => system_table
                        .runtime_services()
                        .reset(ResetType::Warm, Status::SUCCESS, None),
                    4 => system_table
                        .runtime_services()
                        .reset(ResetType::Shutdown, Status::SUCCESS, None),
                    _ => {}
                }
            }
        }
        // Right click (mouse or touchpad) closes the open window — the
        // pointer equivalent of Esc / Win+W. On the menu it does nothing.
        if right_pressed && !prev_right_button {
            if modal.is_some() {
                modal = None;
            }
        }
        prev_left_button = left_pressed;
        prev_right_button = right_pressed;

        // Which title-bar button is under the cursor right now (hover highlight).
        if let Some(st) = modal {
            let layout = modal_layout(width, height, st);
            hover = if layout.close.contains(cursor_x, cursor_y) {
                HoverBtn::Close
            } else if layout.maximize.contains(cursor_x, cursor_y) {
                HoverBtn::Maximize
            } else if layout.minimize.contains(cursor_x, cursor_y) {
                HoverBtn::Minimize
            } else if st.kind == ModalKind::Timer && !st.minimized {
                // Timer control buttons get the same hover highlight.
                let buttons = timer_button_layout(layout.body);
                if buttons[0].contains(cursor_x, cursor_y) {
                    HoverBtn::TimerMinus
                } else if buttons[1].contains(cursor_x, cursor_y) {
                    HoverBtn::TimerPlus
                } else if buttons[2].contains(cursor_x, cursor_y) {
                    HoverBtn::TimerStart
                } else if buttons[3].contains(cursor_x, cursor_y) {
                    HoverBtn::TimerReset
                } else {
                    HoverBtn::None
                }
            } else {
                HoverBtn::None
            };
        } else {
            hover = HoverBtn::None;
        }

        let cx = (width / 2) as u32 as f32;
        let cy = (height / 2) as u32 as f32;
        let start_y_offset = -70.0;
        let btn_w = 420.0;
        let btn_h = 44.0;
        let btn_spacing = 55.0;

        // Hover selection is suspended while an SDF window is open.
        if modal.is_none() {
            for (i, _item) in menu_items.iter().enumerate() {
                let btn_cy = cy + start_y_offset + (i as u32 as f32) * btn_spacing;
                let btn_x1 = cx - btn_w * 0.5;
                let btn_x2 = cx + btn_w * 0.5;
                let btn_y1 = btn_cy - btn_h * 0.5;
                let btn_y2 = btn_cy + btn_h * 0.5;

                if (cursor_x as f32) >= btn_x1 && (cursor_x as f32) <= btn_x2 &&
                   (cursor_y as f32) >= btn_y1 && (cursor_y as f32) <= btn_y2 {
                    if selected != i {
                        selected = i;
                    }
                }
            }
        }

        // Select working buffer using Mailbox protocol (Back A / Back B)
        let target_back = if mailbox_index == 0 {
            &mut back_buffer_a
        } else {
            &mut back_buffer_b
        };

        let moving = cursor_x != prev_cursor_x || cursor_y != prev_cursor_y;
        let mut trail_active = false;
        for &pt in &cursor_history {
            if pt != (cursor_x, cursor_y) {
                trail_active = true;
                break;
            }
        }

        // Rebuild the composited modal background (menu + window, no cursor)
        // whenever the window changes (open/close, minimize/maximize) or the
        // hovered title-bar button changes.
        // Audio feedback: pluck whenever a new window opens. Placed before
        // the render section so it fires exactly once (prev_modal is still
        // the value from the previous frame here).
        if modal.is_some() && prev_modal.is_none() {
            if let Some(h) = hda.as_ref() {
                synth.preset_click(h.played_samples());
            } else {
                pc_speaker::beep(system_table.boot_services(), 880, 60);
                pc_speaker::serial_bell(system_table.stdout());
            }
        }

        let modal_changed = modal != prev_modal;
        let hover_changed = hover != prev_hover && modal.is_some();

        // Timer tick: read the RTC once per frame while the Timer window is
        // open, detect the moment the countdown reaches zero, and force a
        // full redraw whenever the displayed second changes.
        let mut timer_tick = false;
        let mut timer_rem = 0u32;
        if let Some(st) = modal {
            if st.kind == ModalKind::Timer {
                let now = TimerState::rtc_now(&system_table);
                if timer.running && timer.remaining_secs(now) == 0 {
                    timer.running = false;
                    timer.finished = true;
                    // Countdown finished: synthesized alarm melody, with a
                    // terminal bell over serial as a fallback; PIT beeps when
                    // no HD Audio controller exists.
                    if let Some(h) = hda.as_ref() {
                        synth.preset_alarm(h.played_samples());
                        pc_speaker::serial_bell(system_table.stdout());
                    } else {
                        pc_speaker::alarm(system_table.boot_services());
                        pc_speaker::serial_bell(system_table.stdout());
                    }
                }
                timer_rem = timer.remaining_secs(now);
                if Some(timer_rem) != last_timer_rem {
                    last_timer_rem = Some(timer_rem);
                    timer_tick = true;
                }
            } else {
                last_timer_rem = None;
            }
        } else {
            last_timer_rem = None;
        }

        if (modal_changed || hover_changed || timer_tick) && modal.is_some() {
            modal_bg.copy_from_slice(&back_buffers[selected]);
            draw_modal_window(width, height, &mut modal_bg, modal.unwrap(), hover, &modal_lines, &timer, timer_rem);
        }
        // While a window is open the pristine frame lives in modal_bg;
        // otherwise it is the static menu buffer for the current selection.
        let pristine: &[u32] = if modal.is_some() {
            &modal_bg
        } else {
            &back_buffers[selected]
        };

        // If selection changed, window or hover state changed, cursor moved,
        // or trail hasn't caught up yet — render frame-by-frame
        if selected != prev_selected || modal_changed || hover_changed || timer_tick || moving || trail_active {
            if moving {
                for i in (1..TRAIL_LEN).rev() {
                    cursor_history[i] = cursor_history[i - 1];
                }
                cursor_history[0] = (cursor_x, cursor_y);
            } else if trail_active {
                // Smooth trail collapse and fade out towards cursor when mouse stops.
                // Points snap to the target once within 1px — otherwise integer
                // division stalls them forever and the loop never stops redrawing.
                for i in (1..TRAIL_LEN).rev() {
                    let (hx, hy) = cursor_history[i];
                    let (tx, ty) = cursor_history[i - 1];
                    let nx = if (tx - hx).abs() <= 1 { tx } else { hx + (tx - hx) / 2 };
                    let ny = if (ty - hy).abs() <= 1 { ty } else { hy + (ty - hy) / 2 };
                    cursor_history[i] = (nx, ny);
                }
            }

            let cur_draw = frame_draw_rect(&cursor_history, cursor_x, cursor_y);

            if selected != prev_selected || modal_changed || hover_changed || timer_tick {
                // Menu content or window state changed entirely: full-frame
                // redraw is required.
                target_back.copy_from_slice(pristine);
                draw_cursor_trail(width, height, target_back, &cursor_history);
                draw_windows_cursor_on_buffer(width, height, target_back, cursor_x, cursor_y);
                copy_to_framebuffer(gop, width, height, target_back);
            } else {
                // Dirty-rect update: restore the static background only where
                // the cursor or trail was drawn last frame and where it is
                // drawn now, then blit just that region to the framebuffer.
                // This avoids copying the whole frame (several MB) on every
                // mouse move, which is what made the cursor feel sluggish.
                let dirty = prev_drawn.union(cur_draw);
                if !dirty.is_empty() {
                    restore_rect(width, height, target_back, pristine, dirty);
                    draw_cursor_trail(width, height, target_back, &cursor_history);
                    draw_windows_cursor_on_buffer(width, height, target_back, cursor_x, cursor_y);
                    blit_rect_to_framebuffer(gop, width, height, target_back, dirty);
                }
            }

            prev_drawn = cur_draw;
            prev_selected = selected;
            prev_modal = modal;
            prev_hover = hover;
            prev_cursor_x = cursor_x;
            prev_cursor_y = cursor_y;
            mailbox_index ^= 1; // Toggle Mailbox buffer
            frame_counter += 1;
        }


        // Молниеносный неблокирующий опрос ввода с клавиатуры.
        // Fallback path: some scancodes reach the firmware keyboard driver
        // before our i8042 snoop, so the same bindings are handled here.
        if let Ok(completion) = system_table.stdin().read_key() {
            if let Some(key) = completion.unwrap() {
                match key {
                    Key::Special(ScanCode::ESCAPE) => {
                        if modal.is_some() {
                            modal = None;
                        }
                    }
                    Key::Special(ScanCode::UP) if modal.is_none() => {
                        cursor_y -= 24;
                        if cursor_y < 0 { cursor_y = 0; }
                        if selected > 0 { selected -= 1; } else { selected = menu_items.len() - 1; }
                    }
                    Key::Special(ScanCode::DOWN) if modal.is_none() => {
                        cursor_y += 24;
                        if cursor_y >= height as i32 { cursor_y = (height - 1) as i32; }
                        if selected < menu_items.len() - 1 { selected += 1; } else { selected = 0; }
                    }
                    Key::Special(ScanCode::LEFT) if modal.is_none() => {
                        cursor_x -= 24;
                        if cursor_x < 0 { cursor_x = 0; }
                    }
                    Key::Special(ScanCode::RIGHT) if modal.is_none() => {
                        cursor_x += 24;
                        if cursor_x >= width as i32 { cursor_x = (width - 1) as i32; }
                    }
                    Key::Printable(c) => {
                        let code = u16::from(c);
                        if modal.is_some() {
                            // Win+W ('w' = 119) closes the open window; plain
                            // 'w' without the Win key does nothing.
                            if (code == 119 || code == 87) && ps2_mouse::win_held() {
                                modal = None;
                            }
                            // Timer hotkeys: Space (32) start/pause,
                            // R (114/82) reset.
                            if let Some(st) = modal {
                                if st.kind == ModalKind::Timer {
                                    if code == 32 {
                                        let now = TimerState::rtc_now(&system_table);
                                        toggle_timer(&mut timer, now);
                                    } else if code == 114 || code == 82 {
                                        timer.reset();
                                    }
                                }
                            }
                        } else if code == 13 {
                            match selected {
                                0 => open_system_info_modal(&mut system_table, &mut modal, &mut modal_lines, ps2_ready, pointer_handles.len()),
                                1 => open_gop_test_modal(&mut modal, &mut modal_lines),
                                2 => open_timer_modal(&mut modal),
                                3 => system_table
                                    .runtime_services()
                                    .reset(ResetType::Warm, Status::SUCCESS, None),
                                4 => system_table
                                    .runtime_services()
                                    .reset(ResetType::Shutdown, Status::SUCCESS, None),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Heartbeat fallback (no HD Audio): a short blocking PIT beep once
        // per RTC second.
        let heartbeat_now = TimerState::rtc_now(&system_table);
        if heartbeat_now != last_heartbeat_sec {
            last_heartbeat_sec = heartbeat_now;
            if hda.is_none() {
                pc_speaker::beep(system_table.boot_services(), 880, 60);
            }
        }

        // Audio service: keep the HD Audio DMA ring ahead of the playback
        // position. Runs every frame, even when nothing else happens.
        audio_service(&mut hda, &mut synth);
    }
}

/// Renders any HD Audio DMA buffer that is next in line with the current
/// synth state. The synth schedules notes ~170 ms ahead, and the ring keeps
/// one buffer (85 ms) filled, so newly scheduled notes always land in a
/// buffer that has not been rendered yet.
fn audio_service(hda: &mut Option<hda::HdaOut>, synth: &mut synth::Synth) {
    if let Some(h) = hda {
        h.update_position();
        let hw_abs = h.hw_buffer_index();
        // Heartbeat: keep the once-per-second beep scheduled ahead.
        synth.service_heartbeat(h.played_samples());
        // If we lagged more than a full ring, resync (audio drops briefly).
        if h.filled_abs + (hda::NBUF as u64 - 1) <= hw_abs {
            h.filled_abs = hw_abs;
        }
        while h.filled_abs < hw_abs + 1 {
            h.filled_abs += 1;
            let frame_start = h.filled_abs * (hda::BUF_BYTES as u64 / 4);
            let slice = h.buffer_slice_mut(h.filled_abs);
            synth.render_stereo(slice, frame_start);
        }
    }
}

const CURSOR_SPRITE_W: i32 = 12;
const CURSOR_SPRITE_H: i32 = 16;

/// Axis-aligned rectangle with exclusive `x1` / `y1` bounds, used for
/// dirty-rect (partial) framebuffer updates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Rect {
    fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Rect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    fn clamped(mut self, width: usize, height: usize) -> Rect {
        self.x0 = self.x0.max(0);
        self.y0 = self.y0.max(0);
        self.x1 = self.x1.min(width as i32);
        self.y1 = self.y1.min(height as i32);
        self
    }

    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// Rectangle covered by the cursor sprite at (`cx`, `cy`).
fn cursor_rect(cx: i32, cy: i32) -> Rect {
    Rect {
        x0: cx,
        y0: cy,
        x1: cx + CURSOR_SPRITE_W,
        y1: cy + CURSOR_SPRITE_H,
    }
}

/// Bounding box of everything the cursor pass draws this frame:
/// the cursor sprite plus every trail sprite.
fn frame_draw_rect(history: &[(i32, i32)], cx: i32, cy: i32) -> Rect {
    let mut r = cursor_rect(cx, cy);
    for &(hx, hy) in history {
        r = r.union(cursor_rect(hx, hy));
    }
    r
}

/// Copy a rectangular region from `src` into `dst` (both full-screen slices).
fn restore_rect(width: usize, height: usize, dst: &mut [u32], src: &[u32], rect: Rect) {
    let r = rect.clamped(width, height);
    if r.is_empty() {
        return;
    }
    for y in r.y0..r.y1 {
        let row = (y as usize) * width;
        let start = row + r.x0 as usize;
        let end = row + r.x1 as usize;
        dst[start..end].copy_from_slice(&src[start..end]);
    }
}

/// Copy only a rectangular region of the back buffer to the framebuffer.
fn blit_rect_to_framebuffer(
    gop: &mut GraphicsOutput,
    width: usize,
    height: usize,
    back_buffer: &[u32],
    rect: Rect,
) {
    let r = rect.clamped(width, height);
    if r.is_empty() {
        return;
    }
    let info = gop.current_mode_info();
    let stride = info.stride();
    let mut fb = gop.frame_buffer();
    let fb_ptr = fb.as_mut_ptr() as *mut u32;

    for y in r.y0..r.y1 {
        unsafe {
            core::ptr::copy_nonoverlapping(
                back_buffer.as_ptr().add((y as usize) * width + r.x0 as usize),
                fb_ptr.add((y as usize) * stride + r.x0 as usize),
                (r.x1 - r.x0) as usize,
            );
        }
    }
}

/// Static rendering of SDF UI into backbuffer
fn render_sdf_ui_static(
    width: usize,
    height: usize,
    _selected: usize,
    _items: &[&str],
    back_buffer: &mut [u32],
) {
    let w_f = width as u32 as f32;
    let h_f = height as u32 as f32;

    let center_x = (width / 2) as isize;
    let center_y = (height / 2) as isize;
    let box_half_w = 240isize;
    let box_half_h = 150isize;

    for y in 0..height {
        let fy = y as u32 as f32;
        let norm_y = fy / h_f;
        let row_offset = y * width;
        let iy = y as isize;

        for x in 0..width {
            let fx = x as u32 as f32;
            let norm_x = fx / w_f;
            let ix = x as isize;

            let mut t = norm_x * 0.5 + norm_y * 0.5;
            if t > 1.0 { t = 1.0; }
            if t < 0.0 { t = 0.0; }

            let r = 10.0 * (1.0 - t) + 80.0 * t;
            let g = 30.0 * (1.0 - t) + 140.0 * t;
            let b = 90.0 * (1.0 - t) + 250.0 * t;

            let mut color = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);

            let dx = (ix - center_x).abs();
            let dy = (iy - center_y).abs();
            if dx <= box_half_w && dy <= box_half_h {
                if dx >= box_half_w - 2 || dy >= box_half_h - 2 {
                    color = 0x0000E0FF; // Neon border
                } else {
                    color = 0x000A0A0E; // Deep black color for center panel
                }
            }

            back_buffer[row_offset + x] = color;
        }
    }
}
fn draw_windows_cursor_on_buffer(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    cx: i32,
    cy: i32,
) {
    draw_cursor_with_alpha(width, height, buffer, cx, cy, 0.95);
}

fn draw_cursor_with_alpha(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    cx: i32,
    cy: i32,
    alpha: f32,
) {
    if alpha <= 0.01 { return; }
    const CURSOR_H: usize = 16;
    const CURSOR_W: usize = 12;
    let cursor_bitmap: [u16; CURSOR_H] = [
        0b100000000000,
        0b110000000000,
        0b111000000000,
        0b111100000000,
        0b111110000000,
        0b111111000000,
        0b111111100000,
        0b111111110000,
        0b111111111000,
        0b111111000000,
        0b111011100000,
        0b110011100000,
        0b100001110000,
        0b000001110000,
        0b000000110000,
        0b000000010000,
    ];

    for row in 0..CURSOR_H {
        let py = cy + row as i32;
        if py < 0 || py >= height as i32 { continue; }

        let bits = cursor_bitmap[row];

        for col in 0..CURSOR_W {
            let px = cx + col as i32;
            if px < 0 || px >= width as i32 { continue; }

            let bit = (bits >> (11 - col)) & 1;
            if bit == 0 {
                continue;
            }

            let mut is_edge = false;
            if row == 0 || row == CURSOR_H - 1 || col == 0 || col == CURSOR_W - 1 {
                is_edge = true;
            } else {
                let up = (cursor_bitmap[row - 1] >> (11 - col)) & 1;
                let down = (cursor_bitmap[row + 1] >> (11 - col)) & 1;
                let left = (bits >> (11 - (col - 1))) & 1;
                let right = (bits >> (11 - (col + 1))) & 1;
                if up == 0 || down == 0 || left == 0 || right == 0 {
                    is_edge = true;
                }
            }

            let fg = if is_edge {
                0x00101010
            } else {
                0x00FFFFFF
            };

            let buf_idx = (py as usize) * width + (px as usize);
            let bg = buffer[buf_idx];
            buffer[buf_idx] = blend_pixel(bg, fg, alpha);
        }
    }
}

fn draw_cursor_trail(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    history: &[(i32, i32)],
) {
    let len = history.len();
    for (i, &(hx, hy)) in history.iter().enumerate() {
        if i == 0 { continue; }
        let t = i as u32 as f32 / (len.max(1) as u32 as f32);
        let one_minus_t = 1.0 - t;
        let alpha = 0.3 * one_minus_t * one_minus_t;
        if alpha < 0.01 { continue; }

        draw_cursor_with_alpha(width, height, buffer, hx, hy, alpha);
    }
}


fn blend_pixel(bg: u32, fg: u32, alpha: f32) -> u32 {
    if alpha <= 0.0 { return bg; }
    if alpha >= 1.0 { return fg; }

    let bg_r = ((bg >> 16) & 0xFF) as f32;
    let bg_g = ((bg >> 8) & 0xFF) as f32;
    let bg_b = (bg & 0xFF) as f32;

    let fg_r = ((fg >> 16) & 0xFF) as f32;
    let fg_g = ((fg >> 8) & 0xFF) as f32;
    let fg_b = (fg & 0xFF) as f32;

    let r = (bg_r * (1.0 - alpha) + fg_r * alpha) as u32;
    let g = (bg_g * (1.0 - alpha) + fg_g * alpha) as u32;
    let b = (bg_b * (1.0 - alpha) + fg_b * alpha) as u32;

    (r << 16) | (g << 8) | b
}


fn copy_to_framebuffer(gop: &mut GraphicsOutput, width: usize, height: usize, back_buffer: &[u32]) {
    let info = gop.current_mode_info();
    let stride = info.stride();
    let mut fb = gop.frame_buffer();
    let fb_ptr = fb.as_mut_ptr() as *mut u32;

    for y in 0..height {
        unsafe {
            core::ptr::copy_nonoverlapping(
                back_buffer.as_ptr().add(y * width),
                fb_ptr.add(y * stride),
                width,
            );
        }
    }
}


/// Layout of an SDF window: body, title bar and the three title-bar buttons
/// (minimize, maximize, close). Shared between rendering and hit-testing so
/// they can never diverge.
struct ModalLayout {
    /// Full window rect (title-bar-only strip when minimized).
    window: Rect,
    title_bar: Rect,
    /// Client area below the title bar (valid when not minimized).
    body: Rect,
    close: Rect,
    maximize: Rect,
    minimize: Rect,
}

const MODAL_HALF_W: i32 = 300;
const MODAL_HALF_H: i32 = 175;
const MODAL_TITLE_H: i32 = 40;
const TITLE_BTN_SIZE: i32 = 28;
const TITLE_BTN_GAP: i32 = 4;

// Countdown timer bounds for the -10s / +10s buttons.
const TIMER_MIN_SECS: u32 = 10;
const TIMER_MAX_SECS: u32 = 7200;

fn modal_layout(width: usize, height: usize, st: WindowState) -> ModalLayout {
    let (half_w, half_h) = if st.maximized {
        (
            ((width / 2) as i32 - 12).max(MODAL_HALF_W),
            ((height / 2) as i32 - 12).max(MODAL_HALF_H),
        )
    } else {
        (MODAL_HALF_W, MODAL_HALF_H)
    };
    let cx = (width / 2) as i32;
    let cy = (height / 2) as i32;
    let window = Rect {
        x0: cx - half_w,
        y0: cy - half_h,
        x1: cx + half_w,
        y1: cy + half_h,
    };
    let title_bar = Rect {
        x0: window.x0 + 2,
        y0: window.y0 + 2,
        x1: window.x1 - 2,
        y1: window.y0 + 2 + MODAL_TITLE_H,
    };
    // When minimized the window collapses to its title bar.
    let window = if st.minimized {
        Rect { y1: title_bar.y1 + 2, ..window }
    } else {
        window
    };
    let close = Rect {
        x0: title_bar.x1 - 6 - TITLE_BTN_SIZE,
        y0: title_bar.y0 + 6,
        x1: title_bar.x1 - 6,
        y1: title_bar.y0 + 6 + TITLE_BTN_SIZE,
    };
    let maximize = Rect {
        x0: close.x0 - TITLE_BTN_GAP - TITLE_BTN_SIZE,
        x1: close.x0 - TITLE_BTN_GAP,
        ..close
    };
    let minimize = Rect {
        x0: maximize.x0 - TITLE_BTN_GAP - TITLE_BTN_SIZE,
        x1: maximize.x0 - TITLE_BTN_GAP,
        ..maximize
    };
    let body = Rect {
        x0: window.x0 + 4,
        y0: title_bar.y1 + 2,
        x1: window.x1 - 4,
        y1: window.y1 - 4,
    };
    ModalLayout { window, title_bar, body, close, maximize, minimize }
}

/// CPU brand string via CPUID leaves 0x80000002..0x80000004.
fn cpu_brand_string() -> String {
    use core::arch::x86_64::__cpuid;
    unsafe {
        let max_ext = __cpuid(0x8000_0000).eax;
        if max_ext < 0x8000_0004 {
            return String::from("X86 CPU (NO BRAND LEAF)");
        }
        let mut bytes = [0u8; 48];
        for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
            let r = __cpuid(*leaf);
            let regs = [r.eax, r.ebx, r.ecx, r.edx];
            bytes[i * 16..(i + 1) * 16].copy_from_slice(&core::mem::transmute::<[u32; 4], [u8; 16]>(regs));
        }
        let brand = core::str::from_utf8(&bytes).unwrap_or("X86 CPU");
        // Truncate to what fits one line of the info window.
        brand.trim().chars().take(34).collect()
    }
}

/// Collects system information and opens the System Info SDF window.
fn open_system_info_modal(
    st: &mut SystemTable<Boot>,
    modal: &mut Option<WindowState>,
    lines: &mut Vec<String>,
    ps2_ready: bool,
    pointer_count: usize,
) {
    let uefi_rev = st.uefi_revision();
    let fw_rev = st.firmware_revision();
    let fw_vendor: String = st
        .firmware_vendor()
        .to_u16_slice()
        .iter()
        .map(|&c| core::char::from_u32(u32::from(c)).unwrap_or('?'))
        .collect();

    // Total conventional (free) memory, from the UEFI memory map.
    let mut ram_mb = 0u64;
    {
        let map_size = st.boot_services().memory_map_size();
        let mut buf = alloc::vec![0u64; map_size / 8 + 64];
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8)
        };
        if let Ok(completion) = st.boot_services().memory_map(bytes) {
            let (_, map) = completion.unwrap();
            for d in map {
                if d.ty == MemoryType::CONVENTIONAL {
                    ram_mb += d.page_count * 4096 / (1024 * 1024);
                }
            }
        }
    }

    // ACPI / SMBIOS table presence in the UEFI config table.
    let mut acpi10 = false;
    let mut acpi20 = false;
    let mut smbios = false;
    for entry in st.config_table() {
        if entry.guid == cfg::ACPI_GUID {
            acpi10 = true;
        } else if entry.guid == cfg::ACPI2_GUID {
            acpi20 = true;
        } else if entry.guid == cfg::SMBIOS_GUID {
            smbios = true;
        }
    }

    lines.clear();
    lines.push(alloc::format!(
        "FIRMWARE: {} {}.{}",
        fw_vendor,
        uefi_rev.major(),
        uefi_rev.minor()
    ));
    lines.push(alloc::format!("BIOS REV: {}.{}", fw_rev.major(), fw_rev.minor()));
    lines.push(alloc::format!("CPU: {}", cpu_brand_string()));
    lines.push(alloc::format!("USABLE RAM: {} MB", ram_mb));
    lines.push(alloc::format!(
        "ACPI 2.0: {} / ACPI 1.0: {} / SMBIOS: {}",
        if acpi20 { "YES" } else { "NO" },
        if acpi10 { "YES" } else { "NO" },
        if smbios { "YES" } else { "NO" }
    ));
    if let Ok(completion) = st.runtime_services().get_time() {
        let time = completion.unwrap();
        lines.push(alloc::format!(
            "RTC TIME: {:02}:{:02}:{:02}",
            time.hour(),
            time.minute(),
            time.second()
        ));
    }
    lines.push(alloc::format!(
        "INPUT: PS/2 {} + {} POINTER(S)",
        if ps2_ready { "OK" } else { "NONE" },
        pointer_count
    ));
    lines.push(String::new());
    lines.push(String::from("WIN+W OR [X] TO CLOSE"));
    *modal = Some(WindowState {
        kind: ModalKind::SystemInfo,
        minimized: false,
        maximized: false,
    });
}

/// Opens the GOP test SDF window (green square drawn in its body).
fn open_gop_test_modal(modal: &mut Option<WindowState>, lines: &mut Vec<String>) {
    lines.clear();
    lines.push(String::from("GREEN SQUARE DRAWN"));
    lines.push(String::from("VIA FRAMEBUFFER"));
    lines.push(String::new());
    lines.push(String::from("WIN+W OR [X] TO CLOSE"));
    *modal = Some(WindowState {
        kind: ModalKind::GopTest,
        minimized: false,
        maximized: false,
    });
}

/// Opens the countdown timer SDF window.
fn open_timer_modal(modal: &mut Option<WindowState>) {
    *modal = Some(WindowState {
        kind: ModalKind::Timer,
        minimized: false,
        maximized: false,
    });
}

/// Start / pause toggle shared by the Space key and the START/PAUSE button.
/// `now` is the current RTC seconds-of-day.
fn toggle_timer(timer: &mut TimerState, now: u32) {
    if timer.running {
        timer.pause(now);
    } else if timer.finished {
        timer.reset();
        timer.start(now);
    } else {
        timer.start(now);
    }
}

/// Layout of the four timer control buttons in the window body.
/// Shared between rendering and hit-testing so they can never diverge.
fn timer_button_layout(body: Rect) -> [Rect; 4] {
    const BTN_W: i32 = 110;
    const BTN_H: i32 = 34;
    const GAP: i32 = 12;
    let total = BTN_W * 4 + GAP * 3;
    let cx = (body.x0 + body.x1) / 2;
    let y0 = body.y1 - BTN_H - 16;
    let mut buttons = [Rect { x0: cx - total / 2, y0, x1: cx - total / 2 + BTN_W, y1: y0 + BTN_H }; 4];
    for i in 1..4 {
        buttons[i] = Rect {
            x0: buttons[i - 1].x1 + GAP,
            x1: buttons[i - 1].x1 + GAP + BTN_W,
            ..buttons[i]
        };
    }
    buttons
}

/// Renders the countdown timer: big MM:SS readout, status line and the
/// four control buttons. `rem` is the remaining seconds snapshot taken in
/// the main loop this frame.
fn draw_timer_body(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    body: Rect,
    timer: &TimerState,
    rem: u32,
    hover: HoverBtn,
) {
    let big_scale = 4;
    let big_h = font::GLYPH_H * big_scale;
    let big_y = body.y0 + 24;

    // Big time readout, centered.
    let text = alloc::format!("{}:{:02}", rem / 60, rem % 60);
    let text_w = (text.chars().count() as i32) * (font::GLYPH_W + 1) * big_scale;
    let big_color = if timer.finished { 0x0000E0FF } else { 0x00FFFFFF };
    draw_text(
        width,
        height,
        buffer,
        (body.x0 + body.x1 - text_w) / 2,
        big_y,
        text.as_str(),
        big_color,
        big_scale,
        Some(body),
    );

    // Status line under the readout.
    let (status, status_color) = if timer.finished {
        ("TIME'S UP!", 0x00FF6B6B)
    } else if timer.running {
        ("RUNNING", 0x0064C864)
    } else {
        ("PAUSED - SPACE TO START", 0x00E8E8F0)
    };
    let st_scale = 2;
    let st_w = (status.chars().count() as i32) * (font::GLYPH_W + 1) * st_scale;
    draw_text(
        width,
        height,
        buffer,
        (body.x0 + body.x1 - st_w) / 2,
        big_y + big_h + 14,
        status,
        status_color,
        st_scale,
        Some(body),
    );

    // Control buttons.
    let buttons = timer_button_layout(body);
    let labels = [
        "-10 SEC",
        "+10 SEC",
        if timer.running { "PAUSE" } else { "START" },
        "RESET",
    ];
    let hovers = [HoverBtn::TimerMinus, HoverBtn::TimerPlus, HoverBtn::TimerStart, HoverBtn::TimerReset];
    for (btn, (label, hv)) in buttons.iter().zip(labels.iter().zip(hovers.iter())) {
        draw_timer_button(width, height, buffer, *btn, label, hover == *hv);
    }
}

/// One timer control button with centered label and hover highlight.
fn draw_timer_button(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    btn: Rect,
    label: &str,
    hovered: bool,
) {
    fill_rect(width, height, buffer, btn, if hovered { 0x003A4A5C } else { 0x00222C38 });
    let scale = 2;
    let text_w = (label.chars().count() as i32) * (font::GLYPH_W + 1) * scale;
    draw_text(
        width,
        height,
        buffer,
        (btn.x0 + btn.x1 - text_w) / 2,
        (btn.y0 + btn.y1 - font::GLYPH_H * scale) / 2,
        label,
        0x00FFFFFF,
        scale,
        Some(btn),
    );
}

/// Renders the SDF window (shadow, body, title bar, control buttons, text)
/// into a back buffer, on top of the already-present menu background.
fn draw_modal_window(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    st: WindowState,
    hover: HoverBtn,
    lines: &[String],
    timer: &TimerState,
    timer_rem: u32,
) {
    let layout = modal_layout(width, height, st);
    let win = layout.window;
    let title_bar = layout.title_bar;

    // Soft drop shadow, offset down-right (Windows 11 style). The collapsed
    // title bar gets none.
    if !st.minimized {
        fill_rect_blend(
            width,
            height,
            buffer,
            Rect { x0: win.x0 + 10, y0: win.y0 + 12, x1: win.x1 + 10, y1: win.y1 + 12 },
            0x00000000,
            0.45,
        );
    }

    // Window body + 2px neon border (same palette as the menu panel).
    fill_rect(width, height, buffer, win, 0x000A0A0E);
    fill_rect(width, height, buffer, Rect { x0: win.x0, y0: win.y0, x1: win.x1, y1: win.y0 + 2 }, 0x0000E0FF);
    fill_rect(width, height, buffer, Rect { x0: win.x0, y0: win.y1 - 2, x1: win.x1, y1: win.y1 }, 0x0000E0FF);
    fill_rect(width, height, buffer, Rect { x0: win.x0, y0: win.y0, x1: win.x0 + 2, y1: win.y1 }, 0x0000E0FF);
    fill_rect(width, height, buffer, Rect { x0: win.x1 - 2, y0: win.y0, x1: win.x1, y1: win.y1 }, 0x0000E0FF);

    // Title bar with a thin separator line.
    fill_rect(width, height, buffer, title_bar, 0x00151B24);
    fill_rect(width, height, buffer, Rect { x0: title_bar.x0, y0: title_bar.y1, x1: title_bar.x1, y1: title_bar.y1 + 2 }, 0x00222C38);

    let title = match st.kind {
        ModalKind::SystemInfo => "SYSTEM INFO",
        ModalKind::GopTest => "GOP TEST",
        ModalKind::Timer => "TIMER",
    };
    let title_scale = 2;
    draw_text(
        width,
        height,
        buffer,
        win.x0 + 16,
        title_bar.y0 + (MODAL_TITLE_H - font::GLYPH_H * title_scale) / 2,
        title,
        0x00FFFFFF,
        title_scale,
        Some(title_bar),
    );

    // Title-bar control buttons: [—] [□] [X], hover-highlighted.
    let btn_idle = 0x00222C38;
    let btn_hover = 0x003A4A5C;
    let close_idle = 0x00D92E38;
    let close_hover = 0x00FF4152;

    fill_rect(width, height, buffer, layout.minimize, if hover == HoverBtn::Minimize { btn_hover } else { btn_idle });
    draw_minimize_icon(width, height, buffer, layout.minimize);

    fill_rect(width, height, buffer, layout.maximize, if hover == HoverBtn::Maximize { btn_hover } else { btn_idle });
    draw_maximize_icon(width, height, buffer, layout.maximize, st.maximized);

    fill_rect(width, height, buffer, layout.close, if hover == HoverBtn::Close { close_hover } else { close_idle });
    draw_close_icon(width, height, buffer, layout.close);

    if st.minimized {
        return;
    }

    // Body text. The last line (the hint) is accent-colored.
    let body_clip = layout.body;
    let scale = 2;
    let line_h = (font::GLYPH_H + 1) * scale + 10;
    let mut ty = title_bar.y1 + 22;
    let last = lines.len().saturating_sub(1);
    for (i, line) in lines.iter().enumerate() {
        let color = if i == last { 0x0000E0FF } else { 0x00E8E8F0 };
        draw_text(width, height, buffer, win.x0 + 20, ty, line.as_str(), color, scale, Some(body_clip));
        ty += line_h;
    }

    // GOP test: the green test rectangle inside the window body, below the text.
    if st.kind == ModalKind::GopTest {
        fill_rect(
            width,
            height,
            buffer,
            Rect { x0: win.x1 - 180, y0: win.y1 - 180, x1: win.x1 - 50, y1: win.y1 - 60 },
            0x0064C864,
        );
    }

    // Timer app: countdown readout and control buttons instead of text lines.
    if st.kind == ModalKind::Timer && !st.minimized {
        draw_timer_body(width, height, buffer, body_clip, timer, timer_rem, hover);
    }
}

/// White X icon centered in the close button rectangle.
fn draw_close_icon(width: usize, height: usize, buffer: &mut [u32], btn: Rect) {
    let inset = 8;
    let size = (btn.x1 - btn.x0 - inset * 2).min(btn.y1 - btn.y0 - inset * 2);
    for i in 0..size {
        for t in 0..2 {
            set_px(width, height, buffer, btn.x0 + inset + i, btn.y0 + inset + i + t, 0x00FFFFFF);
            set_px(width, height, buffer, btn.x0 + inset + i, btn.y1 - inset - 1 - i - t, 0x00FFFFFF);
        }
    }
}

/// Horizontal line icon (minimize).
fn draw_minimize_icon(width: usize, height: usize, buffer: &mut [u32], btn: Rect) {
    let cy = (btn.y0 + btn.y1) / 2;
    let inset = 8;
    for x in (btn.x0 + inset)..(btn.x1 - inset) {
        for t in 0..2 {
            set_px(width, height, buffer, x, cy + t, 0x00FFFFFF);
        }
    }
}

/// Square outline icon (maximize); a double square when already maximized
/// (restore).
fn draw_maximize_icon(width: usize, height: usize, buffer: &mut [u32], btn: Rect, maximized: bool) {
    if maximized {
        // Two overlapping outlines: back square top-left, front bottom-right.
        draw_square_outline(width, height, buffer, btn, 6, 7);
        draw_square_outline(width, height, buffer, btn, 9, 10);
    } else {
        draw_square_outline(width, height, buffer, btn, 7, 8);
    }
}

/// Square outline of the given size, offset from the button's top-left corner.
fn draw_square_outline(width: usize, height: usize, buffer: &mut [u32], btn: Rect, offset: i32, size: i32) {
    let x0 = btn.x0 + offset;
    let y0 = btn.y0 + offset;
    let x1 = x0 + size;
    let y1 = y0 + size;
    for x in x0..x1 {
        set_px(width, height, buffer, x, y0, 0x00FFFFFF);
        set_px(width, height, buffer, x, y1 - 1, 0x00FFFFFF);
    }
    for y in y0..y1 {
        set_px(width, height, buffer, x0, y, 0x00FFFFFF);
        set_px(width, height, buffer, x1 - 1, y, 0x00FFFFFF);
    }
}

fn set_px(width: usize, height: usize, buffer: &mut [u32], x: i32, y: i32, color: u32) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    buffer[(y as usize) * width + (x as usize)] = color;
}

/// Solid-color rectangle fill, clipped to the buffer bounds.
fn fill_rect(width: usize, height: usize, buffer: &mut [u32], rect: Rect, color: u32) {
    let r = rect.clamped(width, height);
    if r.is_empty() {
        return;
    }
    for y in r.y0..r.y1 {
        let row = (y as usize) * width;
        for x in r.x0..r.x1 {
            buffer[row + x as usize] = color;
        }
    }
}

/// Alpha-blended rectangle fill (used for the window drop shadow).
fn fill_rect_blend(width: usize, height: usize, buffer: &mut [u32], rect: Rect, color: u32, alpha: f32) {
    let r = rect.clamped(width, height);
    if r.is_empty() {
        return;
    }
    for y in r.y0..r.y1 {
        let row = (y as usize) * width;
        for x in r.x0..r.x1 {
            let idx = row + x as usize;
            buffer[idx] = blend_pixel(buffer[idx], color, alpha);
        }
    }
}

/// Scaled 8x8 bitmap font text rendering, optionally clipped to a rect.
fn draw_text(
    width: usize,
    height: usize,
    buffer: &mut [u32],
    x: i32,
    y: i32,
    text: &str,
    color: u32,
    scale: i32,
    clip: Option<Rect>,
) {
    let mut px = x;
    for ch in text.chars() {
        let glyph = font::glyph(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..font::GLYPH_W {
                if bits & (0x80 >> col) != 0 {
                    let r = Rect {
                        x0: px + col * scale,
                        y0: y + (row as i32) * scale,
                        x1: px + (col + 1) * scale,
                        y1: y + ((row as i32) + 1) * scale,
                    };
                    match clip {
                        Some(clip) => {
                            let clipped = Rect {
                                x0: r.x0.max(clip.x0),
                                y0: r.y0.max(clip.y0),
                                x1: r.x1.min(clip.x1),
                                y1: r.y1.min(clip.y1),
                            };
                            fill_rect(width, height, buffer, clipped, color);
                        }
                        None => fill_rect(width, height, buffer, r, color),
                    }
                }
            }
        }
        px += (font::GLYPH_W + 1) * scale;
    }
}

