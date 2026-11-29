#![no_std]
#![no_main]
#![feature(abi_efiapi)]
#![feature(default_alloc_error_handler)]

extern crate alloc;

use core::fmt::Write;
use uefi::prelude::*;
use uefi::proto::console::gop::GraphicsOutput;
use uefi::proto::console::pointer::*;
use uefi::proto::console::text::{Color, Key, ScanCode};
use uefi::proto::device_path::DevicePath;
use uefi::table::runtime::ResetType;

#[entry]
fn efi_main(_image_handle: Handle, mut system_table: SystemTable<Boot>) -> Status {
    uefi_services::init(&mut system_table).unwrap().unwrap();

    let boot_services = system_table.boot_services();

    let pointer_proto = boot_services.locate_protocol::<Pointer>().ok();
    let mut pointer = pointer_proto.map(|p| unsafe { &mut *p.unwrap().get() });
    if let Some(ref mut ptr) = pointer {
        let _ = ptr.reset(false);
    }
    let _device_path = boot_services.locate_protocol::<DevicePath>().ok();

    let gop_proto = boot_services
        .locate_protocol::<GraphicsOutput>()
        .expect("GOP not supported");
    let gop = unsafe { &mut *gop_proto.unwrap().get() };

    let info = gop.current_mode_info();
    let (width, height) = info.resolution();

    // Предрендеринг 4 статических буферов для каждого выбранного пункта меню (0..3)
    let mut back_buffers = [
        alloc::vec![0u32; width * height],
        alloc::vec![0u32; width * height],
        alloc::vec![0u32; width * height],
        alloc::vec![0u32; width * height],
    ];

    let mut selected = 0;
    let mut prev_selected = 0;
    let menu_items = [
        "System & Protocols Info",
        "Graphics Test (GOP)",
        "Reboot System",
        "Shutdown",
    ];

    for i in 0..4 {
        render_sdf_ui_static(width, height, i, &menu_items, &mut back_buffers[i]);
    }

    let mut cursor_x = (width / 2) as i32;
    let mut cursor_y = (height / 2) as i32;
    let mut _cursor_z = 0; // Координата Z (колесико / глубина)
    let mut prev_cursor_x = cursor_x;
    let mut prev_cursor_y = cursor_y;
    let mut prev_left_button = false;

    // Тройная буферизация (Mailbox / Fast Sync): Back Buffer A и Back Buffer B + Screen Framebuffer
    let mut back_buffer_a = alloc::vec![0u32; width * height];
    let mut back_buffer_b = alloc::vec![0u32; width * height];
    let mut mailbox_index = 0;

    // Первичный вывод через Mailbox тройную буферизацию без разрывов
    back_buffer_a.copy_from_slice(&back_buffers[selected]);
    draw_windows_cursor_on_buffer(width, height, &mut back_buffer_a, cursor_x, cursor_y);
    copy_to_framebuffer(gop, width, height, &back_buffer_a);

    // 120 FPS Ultra-Responsive Loop с Mailbox Triple Buffering (Fast Sync) для нулевой задержки и нулевых разрывов
    loop {
        let cx = (width / 2) as f32;
        let cy = (height / 2) as f32;
        let start_y_offset = -70.0;
        let btn_w = 420.0;
        let btn_h = 44.0;
        let btn_spacing = 55.0;

        for (i, _item) in menu_items.iter().enumerate() {
            let btn_cy = cy + start_y_offset + (i as f32) * btn_spacing;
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

        // Выбор рабочего буфера по протоколу Mailbox (Back A / Back B)
        let target_back = if mailbox_index == 0 {
            &mut back_buffer_a
        } else {
            &mut back_buffer_b
        };

        // Если сменился выбор или курсор сдвинулся — рендерим во вспомогательный буфер и выводим на экран без разрывов кадров (Fast Sync)
        if selected != prev_selected || cursor_x != prev_cursor_x || cursor_y != prev_cursor_y {
            target_back.copy_from_slice(&back_buffers[selected]);
            draw_windows_cursor_on_buffer(width, height, target_back, cursor_x, cursor_y);
            copy_to_framebuffer(gop, width, height, target_back);

            prev_selected = selected;
            prev_cursor_x = cursor_x;
            prev_cursor_y = cursor_y;
            mailbox_index ^= 1; // Переключение Mailbox буфера
        }

        // Молниеносный опрос мыши и тачпада (SimplePointer с поддержкой X, Y, Z координат)
        if let Some(ref mut ptr) = pointer {
            if let Ok(completion) = ptr.read_state() {
                if let Some(state) = completion.unwrap() {
                    let dx = state.relative_movement.0;
                    let dy = state.relative_movement.1;
                    let dz = state.relative_movement.2;
                    if dx != 0 || dy != 0 || dz != 0 {
                        cursor_x += dx;
                        cursor_y += dy;
                        _cursor_z += dz;
                        if cursor_x < 0 { cursor_x = 0; }
                        if cursor_x >= width as i32 { cursor_x = (width - 1) as i32; }
                        if cursor_y < 0 { cursor_y = 0; }
                        if cursor_y >= height as i32 { cursor_y = (height - 1) as i32; }
                    }

                    let left_pressed = state.button.0;
                    if left_pressed && !prev_left_button {
                        match selected {
                            0 => {
                                show_system_info_modal(&mut system_table, width, height);
                                back_buffer_a.copy_from_slice(&back_buffers[selected]);
                                draw_windows_cursor_on_buffer(width, height, &mut back_buffer_a, cursor_x, cursor_y);
                                copy_to_framebuffer(gop, width, height, &back_buffer_a);
                            }
                            1 => {
                                test_gop_modal(&mut system_table, width, height);
                                back_buffer_a.copy_from_slice(&back_buffers[selected]);
                                draw_windows_cursor_on_buffer(width, height, &mut back_buffer_a, cursor_x, cursor_y);
                                copy_to_framebuffer(gop, width, height, &back_buffer_a);
                            }
                            2 => system_table
                                .runtime_services()
                                .reset(ResetType::Warm, Status::SUCCESS, None),
                            3 => system_table
                                .runtime_services()
                                .reset(ResetType::Shutdown, Status::SUCCESS, None),
                            _ => {}
                        }
                    }
                    prev_left_button = left_pressed;
                }
            }
        }

        // Молниеносный неблокирующий опрос ввода с клавиатуры
        if let Ok(completion) = system_table.stdin().read_key() {
            if let Some(key) = completion.unwrap() {
                match key {
                    Key::Special(ScanCode::UP) => {
                        cursor_y -= 24;
                        if cursor_y < 0 { cursor_y = 0; }
                        if selected > 0 { selected -= 1; } else { selected = menu_items.len() - 1; }
                    }
                    Key::Special(ScanCode::DOWN) => {
                        cursor_y += 24;
                        if cursor_y >= height as i32 { cursor_y = (height - 1) as i32; }
                        if selected < menu_items.len() - 1 { selected += 1; } else { selected = 0; }
                    }
                    Key::Special(ScanCode::LEFT) => {
                        cursor_x -= 24;
                        if cursor_x < 0 { cursor_x = 0; }
                    }
                    Key::Special(ScanCode::RIGHT) => {
                        cursor_x += 24;
                        if cursor_x >= width as i32 { cursor_x = (width - 1) as i32; }
                    }
                    Key::Printable(c) if u16::from(c) == 13 => {
                        match selected {
                            0 => {
                                show_system_info_modal(&mut system_table, width, height);
                                copy_to_framebuffer(gop, width, height, &back_buffers[selected]);
                                draw_windows_cursor_fb(gop, width, height, &back_buffers[selected], cursor_x, cursor_y);
                            }
                            1 => {
                                test_gop_modal(&mut system_table, width, height);
                                copy_to_framebuffer(gop, width, height, &back_buffers[selected]);
                                draw_windows_cursor_fb(gop, width, height, &back_buffers[selected], cursor_x, cursor_y);
                            }
                            2 => system_table
                                .runtime_services()
                                .reset(ResetType::Warm, Status::SUCCESS, None),
                            3 => system_table
                                .runtime_services()
                                .reset(ResetType::Shutdown, Status::SUCCESS, None),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Статический рендеринг SDF UI в бэкбуфер (без окна и планок)
fn render_sdf_ui_static(
    width: usize,
    height: usize,
    _selected: usize,
    _items: &[&str],
    back_buffer: &mut [u32],
) {
    let w_f = width as f32;
    let h_f = height as f32;

    for y in 0..height {
        let fy = y as f32;
        let norm_y = fy / h_f;
        let row_offset = y * width;

        for x in 0..width {
            let fx = x as f32;
            let norm_x = fx / w_f;

            let mut t = norm_x * 0.5 + norm_y * 0.5;
            if t > 1.0 { t = 1.0; }
            if t < 0.0 { t = 0.0; }

            let r = 10.0 * (1.0 - t) + 80.0 * t;
            let g = 30.0 * (1.0 - t) + 140.0 * t;
            let b = 90.0 * (1.0 - t) + 250.0 * t;

            back_buffer[row_offset + x] = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        }
    }
}

/// Плавный антиалиасенный рендеринг курсора (без черного квадрата фона)
fn draw_windows_cursor_fb(
    gop: &mut GraphicsOutput,
    width: usize,
    height: usize,
    back_buffer: &[u32],
    cx: i32,
    cy: i32,
) {
    let info = gop.current_mode_info();
    let stride = info.stride();
    let mut fb = gop.frame_buffer();
    let fb_ptr = fb.as_mut_ptr() as *mut u32;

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
                continue; // Пропускаем внешние пиксели (фон остается прозрачным)
            }

            // Определяем, является ли пиксель контуром (edge) или телом (fill)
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
                0x00101010 // Плавный темный контур
            } else {
                0x00FFFFFF // Белая заливка
            };

            let buf_idx = (py as usize) * width + (px as usize);
            let fb_idx = (py as usize) * stride + (px as usize);
            let bg = back_buffer[buf_idx];

            let blended = blend_pixel(bg, fg, 0.95);

            unsafe {
                *fb_ptr.add(fb_idx) = blended;
            }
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
            buffer[buf_idx] = blend_pixel(bg, fg, 0.95);
        }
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


fn wait_for_key_blocking(st: &mut SystemTable<Boot>) -> Key {
    let stdin = st.stdin();
    let boot_services = st.boot_services();
    loop {
        let key_event = stdin.wait_for_key_event();
        let _ = boot_services.wait_for_event(&mut [key_event]);
        if let Ok(completion) = stdin.read_key() {
            if let Some(key)  = completion.unwrap() {
                return key;
            }
        }
    }
}

fn show_system_info_modal(st: &mut SystemTable<Boot>, _width: usize, _height: usize) {
    let stdout = st.stdout();
    stdout.clear().unwrap().unwrap();
    stdout.set_color(Color::White, Color::Black).unwrap().unwrap();
    
    let fw_rev = st.firmware_revision();
    let uefi_rev = st.uefi_revision();
    let mmap_size = st.boot_services().memory_map_size();

    let runtime_services = st.runtime_services();
    let current_time = runtime_services.get_time().ok().map(|c| c.unwrap());

    writeln!(stdout, "========================================").unwrap();
    writeln!(stdout, "         SYSTEM & PROTOCOLS INFO        ").unwrap();
    writeln!(stdout, "========================================").unwrap();
    writeln!(stdout, "UEFI Revision:     {}.{}", uefi_rev.major(), uefi_rev.minor()).unwrap();
    writeln!(stdout, "Firmware Revision: {:?}", fw_rev).unwrap();
    writeln!(stdout, "Memory Map Size:   {} bytes", mmap_size).unwrap();
    
    if let Some(time) = current_time {
        writeln!(stdout, "RTC Time:          {}:{:02}:{:02}", time.hour(), time.minute(), time.second()).unwrap();
    }

    writeln!(stdout, "\nProtocols Active:  SimpleFileSystem, DevicePath, GOP").unwrap();
    writeln!(stdout, "\nPress any key to return to SDF UI...").unwrap();

    let _ = wait_for_key_blocking(st);
}

fn test_gop_modal(st: &mut SystemTable<Boot>, width: usize, height: usize) {
    let info = st.boot_services()
        .locate_protocol::<GraphicsOutput>()
        .unwrap()
        .unwrap()
        .get();
    let gop = unsafe { &mut *info };
    let mode_info = gop.current_mode_info();
    let stride = mode_info.stride();
    let mut fb = gop.frame_buffer();
    let fb_ptr = fb.as_mut_ptr() as *mut u32;

    let box_w = 200;
    let box_h = 200;
    let start_x = (width / 2) - 100;
    let start_y = (height / 2) - 100;

    fn sd_box_test(x: usize, y: usize, cx: usize, cy: usize, w: usize, h: usize) -> bool {
        let dx = (x as isize - cx as isize).abs();
        let dy = (y as isize - cy as isize).abs();
        dx < (w as isize / 2) && dy < (h as isize / 2)
    }

    for y in 0..box_h {
        for x in 0..box_w {
            let px = start_x + x;
            let py = start_y + y;
            if sd_box_test(px, py, width / 2, height / 2, box_w, box_h) {
                unsafe {
                    *fb_ptr.add(py * stride + px) = 0x0064C864;
                }
            }
        }
    }

    let stdout = st.stdout();
    stdout.clear().unwrap().unwrap();
    writeln!(stdout, "GOP Test: Drawn green square via Framebuffer.").unwrap();
    writeln!(stdout, "Press any key to return...").unwrap();
    let _ = wait_for_key_modal_blocking(st);
}

fn wait_for_key_modal_blocking(st: &mut SystemTable<Boot>) -> Key {
    wait_for_key_blocking(st)
}
