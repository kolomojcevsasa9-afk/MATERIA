//! Intel HD Audio (ICH6-family) output driver, aimed at QEMU's
//! `intel-hda` + `hda-output` device pair.
//!
//! Hardware discovery is done without any UEFI protocol help:
//! ACPI (RSDP -> XSDT/RSDT -> MCFG) gives the ECAM base, a manual PCI
//! config-space scan finds the audio controller (class 04h/03h), and its
//! BAR0 becomes the controller register block. Codec configuration runs
//! through the immediate command interface (ICW/ICIS/IRR), playback
//! through a classic BDL DMA ring polled via LPIB.
//!
//! All MMIO access is `unsafe` volatile; buffers and the BDL are leaked on
//! purpose — the OS has no teardown path.

use alloc::boxed::Box;
use alloc::vec::Vec;
use uefi::table::cfg::{self, ConfigTableEntry};
use uefi::table::Boot;
use uefi::table::SystemTable;

// ---------------------------------------------------------------------------
// DMA ring geometry
// ---------------------------------------------------------------------------

/// Number of buffers in the BDL ring.
pub const NBUF: usize = 4;
/// Bytes per buffer (4096 stereo frames = 85 ms at 48 kHz).
pub const BUF_BYTES: usize = 16384;
const FRAMES_PER_BUF: usize = BUF_BYTES / 4;
/// Stream number used on the wire (1..15).
const STREAM_NO: u32 = 1;

// ---------------------------------------------------------------------------
// Volatile MMIO helpers
// ---------------------------------------------------------------------------

unsafe fn r32(a: usize) -> u32 {
    core::ptr::read_volatile(a as *const u32)
}
unsafe fn w32(a: usize, v: u32) {
    core::ptr::write_volatile(a as *mut u32, v)
}
unsafe fn r16(a: usize) -> u16 {
    core::ptr::read_volatile(a as *const u16)
}
unsafe fn w16(a: usize, v: u16) {
    core::ptr::write_volatile(a as *mut u16, v)
}

// ---------------------------------------------------------------------------
// ACPI: RSDP -> XSDT/RSDT -> MCFG (ECAM base)
// ---------------------------------------------------------------------------

/// Walks the UEFI config table for the ACPI RSDP, then the XSDT/RSDT for
/// the MCFG table, and returns the ECAM (MMCONFIG) base address.
fn find_ecam_base(entries: &[ConfigTableEntry]) -> Option<u64> {
    for e in entries {
        if e.guid == cfg::ACPI2_GUID {
            let rsdp = e.address as *const u8;
            if !rsdp.is_null() {
                let slice = unsafe { core::slice::from_raw_parts(rsdp, 33) };
                if let Some(b) = unsafe { tables_find_mcfg(slice, true) } {
                    return Some(b);
                }
            }
        }
    }
    for e in entries {
        if e.guid == cfg::ACPI_GUID {
            let rsdp = e.address as *const u8;
            if !rsdp.is_null() {
                let slice = unsafe { core::slice::from_raw_parts(rsdp, 33) };
                if let Some(b) = unsafe { tables_find_mcfg(slice, false) } {
                    return Some(b);
                }
            }
        }
    }
    None
}

/// Parses an RSDP and scans its XSDT (ACPI 2.0+) or RSDT for the MCFG table.
unsafe fn tables_find_mcfg(rsdp: &[u8], use_xsdt: bool) -> Option<u64> {
    let sig = core::str::from_utf8(&rsdp[0..8]).unwrap_or("");
    if sig != "RSD PTR " {
        return None;
    }
    if use_xsdt {
        let xsdt = (rsdp.as_ptr().add(24) as *const u64).read_unaligned();
        if xsdt != 0 {
            if let Some(m) = scan_table_u64(xsdt as usize) {
                return Some(m);
            }
        }
    }
    let rsdt = (rsdp.as_ptr().add(16) as *const u32).read_unaligned();
    if rsdt != 0 {
        return scan_table_u32(rsdt as usize);
    }
    None
}

/// XSDT: entries are 64-bit table pointers starting at offset 36.
unsafe fn scan_table_u64(t: usize) -> Option<u64> {
    let len = r32(t + 4) as usize;
    if len < 36 {
        return None;
    }
    let n = (len - 36) / 8;
    for i in 0..n {
        let entry = (t + 36 + i * 8) as *const u64;
        let p = entry.read_unaligned() as usize;
        if p == 0 {
            continue;
        }
        if table_sig_is(p, b"MCFG") {
            return Some(mcfg_base(p));
        }
    }
    None
}

/// RSDT: entries are 32-bit table pointers starting at offset 36.
unsafe fn scan_table_u32(t: usize) -> Option<u64> {
    let len = r32(t + 4) as usize;
    if len < 36 {
        return None;
    }
    let n = (len - 36) / 4;
    for i in 0..n {
        let entry = (t + 36 + i * 4) as *const u32;
        let p = entry.read_unaligned() as usize;
        if p == 0 {
            continue;
        }
        if table_sig_is(p, b"MCFG") {
            return Some(mcfg_base(p));
        }
    }
    None
}

unsafe fn table_sig_is(t: usize, want: &[u8; 4]) -> bool {
    let sig = core::slice::from_raw_parts(t as *const u8, 4);
    sig == want
}

/// MCFG: 8 reserved bytes after the header, then 16-byte records:
/// u64 base, u16 segment, u8 start_bus, u8 end_bus.
unsafe fn mcfg_base(t: usize) -> u64 {
    let len = r32(t + 4) as usize;
    if len < 44 {
        return 0;
    }
    let n = (len - 44) / 16;
    for i in 0..n {
        let rec = t + 44 + i * 16;
        let seg = r16(rec + 8);
        if seg == 0 {
            return (rec as *const u64).read_unaligned();
        }
    }
    0
}

// ---------------------------------------------------------------------------
// PCI config space via ECAM
// ---------------------------------------------------------------------------

unsafe fn cfg_read32(base: u64, bus: u8, dev: u8, fun: u8, off: u8) -> u32 {
    let addr = base
        + ((bus as u64) << 20)
        + ((dev as u64) << 15)
        + ((fun as u64) << 12)
        + ((off as u64) & 0xFC);
    (addr as *const u32).read_volatile()
}

unsafe fn cfg_write32(base: u64, bus: u8, dev: u8, fun: u8, off: u8, val: u32) {
    let addr = base
        + ((bus as u64) << 20)
        + ((dev as u64) << 15)
        + ((fun as u64) << 12)
        + ((off as u64) & 0xFC);
    (addr as *mut u32).write_volatile(val);
}

/// Finds the HD Audio controller (class 04h/03h) on bus 0 and returns its
/// BAR0 (controller MMIO base), enabling memory space + bus mastering.
fn find_hda_controller(ecam: u64) -> Option<usize> {
    unsafe {
        for dev in 0..32u8 {
            for fun in 0..8u8 {
                let vendor = cfg_read32(ecam, 0, dev, fun, 0x00) & 0xFFFF;
                if vendor == 0xFFFF {
                    if fun == 0 {
                        break; // no device at this slot
                    }
                    continue;
                }
                let class = cfg_read32(ecam, 0, dev, fun, 0x08);
                let base_class = (class >> 24) & 0xFF;
                let subclass = (class >> 16) & 0xFF;
                if base_class == 0x04 && subclass == 0x03 {
                    // Enable memory space + bus mastering for DMA.
                    let cmd = cfg_read32(ecam, 0, dev, fun, 0x04);
                    cfg_write32(ecam, 0, dev, fun, 0x04, cmd | 0x6);
                    let bar0 = cfg_read32(ecam, 0, dev, fun, 0x10);
                    if bar0 & 0x1 == 0 {
                        return Some((bar0 & 0xFFFF_FFF0) as usize);
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Driver state
// ---------------------------------------------------------------------------

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct BdlEntry {
    addr: u64,
    len: u32,
    ioc: u32,
}

pub struct HdaOut {
    /// MMIO base of the first output stream register block.
    stream_base: usize,
    /// Physical addresses of the leaked DMA ring buffers.
    buf_addrs: [u64; NBUF],
    loops: u64,
    last_lpib: u32,
    /// Absolute index of the last buffer filled by the engine.
    pub filled_abs: u64,
}

impl HdaOut {
    /// Probes the machine for an HD Audio controller, resets it, finds the
    /// output DAC + pin widgets and starts an idle DMA ring. `None` on any
    /// failure (the caller falls back to the PC speaker).
    pub fn init(st: &SystemTable<Boot>) -> Option<HdaOut> {
        let ecam = find_ecam_base(st.config_table())?;
        log::info!("HDA: ECAM at {:#x}", ecam);

        let hbar = find_hda_controller(ecam)?;
        log::info!("HDA: controller MMIO at {:#x}", hbar);

        let bs = st.boot_services();
        unsafe {
            // Controller reset: CRST 0 -> 1.
            w32(hbar + 0x08, 0);
            let mut t = 0;
            while r32(hbar + 0x08) & 1 != 0 {
                t += 1;
                if t > 1_000_000 {
                    return None;
                }
            }
            w32(hbar + 0x08, 1);
            t = 0;
            while r32(hbar + 0x08) & 1 == 0 {
                t += 1;
                if t > 1_000_000 {
                    return None;
                }
            }
            bs.stall(2000); // let the codecs come up

            // STATESTS shows which codec addresses responded to the reset.
            let statests = r16(hbar + 0x0E);
            log::info!("HDA: STATESTS {:#06x}", statests);
            if statests & 0x1 == 0 {
                return None; // no codec at address 0
            }
            let cad = 0u32;
            let cad_w = cad << 28;

            let gcap = r16(hbar) as usize;
            let oss = (gcap >> 8) & 0xF;
            log::info!("HDA: GCAP {:#06x} (out {} streams)", gcap, oss);
            if oss == 0 {
                return None;
            }
            // NB: QEMU places the output stream register blocks at a fixed
            // offset (SDO0 = HDBAR + 0x80 + 4*0x20), regardless of the input
            // stream count GCAP advertises.
            let stream_base = hbar + 0x80 + 4 * 0x20;

            let send_verb = |verb: u32| -> Option<u32> {
                // Immediate command interface: ICW = verb, ICS.BUSY starts
                // it, the response lands in IRR once ICS.BUSY clears.
                w32(hbar + 0x60, verb);
                w16(hbar + 0x68, 0x1);
                let mut t = 0;
                while r16(hbar + 0x68) & 0x1 != 0 {
                    t += 1;
                    if t > 100_000 {
                        return None;
                    }
                }
                if r16(hbar + 0x68) & 0x2 == 0 {
                    return None;
                }
                Some(r32(hbar + 0x64))
            };

            // Codec: root node subordinate nodes (verb 0xF00/0x02).
            let resp = match send_verb(cad_w | 0xF0004) {
                Some(r) => r,
                None => {
                    log::info!("HDA: verb to root node failed");
                    return None;
                }
            };
            // AC_PAR_NODE_COUNT: bits 31:16 = first node, bits 15:0 = count.
            if resp == 0 || (resp & 0xFFFF) == 0xFFFF {
                log::info!("HDA: root node response empty ({:#x})", resp);
                return None;
            }
            log::info!("HDA: codec 0 root nodes {:#x}", resp);
            let fng = (resp >> 16) & 0x7F;

            // Widgets: find one audio output (DAC) and one pin.
            let resp = match send_verb(cad_w | fng << 20 | 0xF0004) {
                Some(r) => r,
                None => {
                    log::info!("HDA: verb to function group failed");
                    return None;
                }
            };
            let w_start = (resp >> 16) & 0xFF;
            let w_count = resp & 0xFF;
            let mut dac = None;
            let mut pin = None;
            for i in 0..w_count {
                let nid = w_start + i;
                let caps = match send_verb(cad_w | nid << 20 | 0xF0009) {
                    Some(c) => c,
                    None => {
                        log::info!("HDA: verb to widget {} failed", nid);
                        return None;
                    }
                };
                let wtype = (caps >> 20) & 0xF;
                if wtype == 0 && dac.is_none() {
                    dac = Some(nid);
                }
                if wtype == 4 && pin.is_none() {
                    pin = Some(nid);
                }
            }
            let dac = dac?;
            let pin = pin?;
            log::info!("HDA: fn group {}, DAC nid {}, pin nid {}", fng, dac, pin);

            // Power everything on (QEMU's codec ignores this, harmless).
            send_verb(cad_w | fng << 20 | 0x70500);
            send_verb(cad_w | dac << 20 | 0x70500);
            send_verb(cad_w | pin << 20 | 0x70500);
            // Pin: output buffer enable (0x40), select connection 0.
            send_verb(cad_w | pin << 20 | 0x70700 | 0x40);
            send_verb(cad_w | pin << 20 | 0x70100);
            // DAC: stream format 48 kHz / 16-bit / stereo (0x8011), then
            // bind it to stream 1 channel 0 (verb 0x706, nibble payload).
            send_verb(cad_w | dac << 20 | 0x2_0000 | 0x8011);
            send_verb(cad_w | dac << 20 | 0x70600 | (STREAM_NO << 4));

            // Allocate the BDL and ring buffers (leaked on purpose).
            // The BDL must be 128-byte aligned: the controller register
            // (BDLPL, 32-bit low half) only keeps bits above 128 bytes, so
            // an unaligned address would be rounded DOWN by hardware and
            // the descriptors would be read from the wrong offset.
            #[repr(C, align(128))]
            struct AlignedBdl([BdlEntry; NBUF]);
            let mut bdl_mem: &'static mut AlignedBdl =
                Box::leak(Box::new(AlignedBdl([BdlEntry { addr: 0, len: 0, ioc: 0 }; NBUF])));
            let mut buf_addrs = [0u64; NBUF];
            for i in 0..NBUF {
                let b: &'static mut [i16] = alloc_zeroed_slice(FRAMES_PER_BUF * 2);
                let addr = b.as_ptr() as u64;
                buf_addrs[i] = addr;
                bdl_mem.0[i] = BdlEntry {
                    addr,
                    len: BUF_BYTES as u32,
                    ioc: 0,
                };
            }
            let bdl = &mut bdl_mem.0[..];

            // Stream reset. NB: QEMU does not self-clear SRST (real
            // hardware does), so pulse it with plain writes.
            let ctl0 = r32(stream_base);
            w32(stream_base, ctl0 | 0x1);
            w32(stream_base, ctl0 & !0x1);

            // Program the stream: number (bits 23:20), CBL, LVI, BDL pointer.
            // ICH6 stream descriptor layout: CTL 0x00, LPIB 0x04, CBL 0x08,
            // LVI 0x0C, FMT 0x12, BDPL 0x18, BDPU 0x1C.
            let mut ctl = r32(stream_base) & !0x3;
            ctl = (ctl & !0x00F0_0000) | (STREAM_NO << 20);
            w32(stream_base, ctl); // RUN off while programming
            w32(stream_base + 0x08, (NBUF * BUF_BYTES) as u32); // CBL
            w16(stream_base + 0x0C, (NBUF - 1) as u16); // LVI
            let bdl_addr = bdl.as_ptr() as u64;
            w32(stream_base + 0x18, bdl_addr as u32); // BDLPL
            w32(stream_base + 0x1C, (bdl_addr >> 32) as u32); // BDLPU
            // Stream format 48 kHz / 16-bit / stereo. QEMU computes the DMA
            // transfer rate from SDxFMT; left at 0 the transfer stalls and
            // LPIB never advances (silence).
            w16(stream_base + 0x12, 0x8011); // SDFMT


            let mut out = HdaOut {
                stream_base,
                buf_addrs,
                loops: 0,
                last_lpib: 0,
                filled_abs: 0,
            };
            out.update_position();
            log::info!("HDA: stream running, LPIB {}", out.last_lpib);
            Some(out)
        }
    }

    /// Refreshes the LPIB wrap counter. Call once per frame.
    pub fn update_position(&mut self) {
        unsafe {
            let lpib = r32(self.stream_base + 0x04);
            if lpib < self.last_lpib {
                self.loops += 1;
            }
            self.last_lpib = lpib;
        }
    }

    /// Absolute index (in FRAMES_PER_BUF-frame buffers) being played now.
    pub fn hw_buffer_index(&self) -> u64 {
        self.loops * NBUF as u64 + (self.last_lpib as u64 / BUF_BYTES as u64)
    }

    /// Total samples (frames) played so far — the synth's "now".
    /// Starts DMA playback. Call only after buffer 0 has been rendered
    /// (the ring plays immediately once RUN is set).
    pub fn start(&mut self) {
        unsafe {
            w32(self.stream_base, r32(self.stream_base) | 0x2);
        }
    }

    /// Marks buffer 0 (rendered by the caller before `start`) as consumed.
    pub fn mark_first_filled(&mut self) {
        self.filled_abs = 1;
    }

    pub fn played_samples(&self) -> u64 {
        (self.loops * (NBUF * BUF_BYTES) as u64 + self.last_lpib as u64) / 4
    }

    /// The ring buffer backing absolute buffer index `abs`, as a stereo
    /// interleaved slice.
    pub fn buffer_slice_mut(&mut self, abs: u64) -> &mut [i16] {
        let idx = (abs % NBUF as u64) as usize;
        unsafe {
            core::slice::from_raw_parts_mut(
                self.buf_addrs[idx] as *mut i16,
                FRAMES_PER_BUF * 2,
            )
        }
    }
}

fn alloc_zeroed_slice(i16_len: usize) -> &'static mut [i16] {
    let v: Vec<i16> = alloc::vec![0i16; i16_len];
    Vec::leak(v)
}

/// Sends one verb through the CORB ring and waits for its solicited
/// response in the RIRB. `None` on timeout or a full ring.
///
/// # Safety
/// `corb` / `rirb` must be the DMA buffers registered with the controller.
unsafe fn send_verb_corb(
    hbar: usize,
    corb: *const u32,
    rirb: *const u64,
    corb_size: usize,
    verb: u32,
) -> Option<u32> {
    let wp = (r16(hbar + 0x48) & 0xFF) as usize;
    let rp = (r16(hbar + 0x4A) & 0xFF) as usize;
    let next = (wp + 1) % corb_size;
    if next == rp {
        return None; // ring full — never happens at our send rate
    }
    core::ptr::write_volatile(corb.add(next) as *mut u32, verb);
    w16(hbar + 0x48, next as u16); // CORBWP: kick the controller

    // Wait for the response: RIRBWP must advance.
    let old = (r16(hbar + 0x58) & 0xFF) as usize;
    let mut t = 0;
    loop {
        let nw = (r16(hbar + 0x58) & 0xFF) as usize;
        if nw != old {
            let idx = (old + 1) % 256;
            let entry = core::ptr::read_volatile(rirb.add(idx));
            return Some(entry as u32);
        }
        t += 1;
        if t > 5_000_000 {
            return None;
        }
    }
}

fn alloc_zeroed_slice_u32(len: usize) -> &'static mut [u32] {
    let v: Vec<u32> = alloc::vec![0u32; len];
    Vec::leak(v)
}

fn alloc_zeroed_slice_u64(len: usize) -> &'static mut [u64] {
    let v: Vec<u64> = alloc::vec![0u64; len];
    Vec::leak(v)
}
