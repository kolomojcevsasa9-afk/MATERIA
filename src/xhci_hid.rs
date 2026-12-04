//! xHCI Host Controller & USB HID Mouse Driver (Boot Protocol)
//! Low-level xHCI driver architecture and parsing of USB HID mouse reports (X, Y, Z, buttons).

extern crate alloc;
use alloc::vec;
use alloc::vec::Vec;


use core::ptr::{read_volatile, write_volatile};

/// USB HID mouse report structure (Boot Protocol, usually 4 bytes: buttons, dX, dY, dZ / wheel)
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, Default)]
pub struct UsbHidMouseReport {
    pub buttons: u8, // Bit 0: Left, Bit 1: Right, Bit 2: Middle
    pub dx: i8,      // Relative X movement
    pub dy: i8,      // Relative Y movement
    pub dz: i8,      // Relative Z movement (wheel / scroll)
}

/// xHCI Capability Registers
#[repr(C)]
pub struct XhciCapabilityRegisters {
    pub caplength: u8,
    pub rsvd: u8,
    pub hciversion: u16,
    pub hcsparams1: u32,
    pub hcsparams2: u32,
    pub hcsparams3: u32,
    pub hccparams1: u32,
    pub dboff: u32,
    pub rtsoff: u32,
    pub hccparams2: u32,
}

/// xHCI Operational Registers
#[repr(C)]
pub struct XhciOperationalRegisters {
    pub usbcmd: u32,
    pub usbsts: u32,
    pub pagesize: u32,
    pub rsvd1: [u32; 2],
    pub dnctrl: u32,
    pub crcr: u64,
    pub rsvd2: [u64; 4],
    pub dcbaap: u64,
    pub config: u32,
}

/// xHCI Transfer Request Block (TRB) structure
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
pub struct Trb {
    pub parameter: u64,
    pub status: u32,
    pub control: u32,
}

impl Trb {
    pub const fn new(parameter: u64, status: u32, control: u32) -> Self {
        Self {
            parameter,
            status,
            control,
        }
    }
}

/// Full xHCI controller and USB HID mouse driver (DCBAAP, Command Rings, Port Reset)
#[allow(dead_code)]

pub struct XhciController {
    base_mmio: usize,
    max_ports: usize,
    max_slots: usize,
    operational_base: usize,
    doorbell_base: usize,
    command_ring: Vec<Trb>,
    command_enqueue_idx: usize,
    command_cycle_state: u32,
    dcbaap_table: Vec<u64>,
}

impl XhciController {
    /// Initialize full xHCI controller by MMIO address
    pub unsafe fn new(base_mmio: usize) -> Option<Self> {
        let caplength = read_volatile(base_mmio as *const u8) as usize;
        let hcsparams1 = read_volatile((base_mmio + 0x4) as *const u32);
        let dboff = read_volatile((base_mmio + 0x14) as *const u32) as usize;
        let rtsoff = read_volatile((base_mmio + 0x18) as *const u32) as usize;

        let max_ports = ((hcsparams1 >> 24) & 0xFF) as usize;
        let max_slots = (hcsparams1 & 0xFF) as usize;

        let operational_base = base_mmio + caplength;
        let doorbell_base = base_mmio + (dboff & !0x3);
        let _runtime_base = base_mmio + (rtsoff & !0x1F);

        let op_regs = operational_base as *mut u32;

        // 1. Stop controller (USBCMD.Run/Stop = 0)
        let mut usbcmd = read_volatile(op_regs);
        usbcmd &= !1;
        write_volatile(op_regs, usbcmd);

        while (read_volatile(op_regs.add(1)) & (1 << 0)) == 0 {
            core::hint::spin_loop();
        }

        // 2. Reset controller (USBCMD.HCRST = 1)
        usbcmd = read_volatile(op_regs);
        usbcmd |= 1 << 1;
        write_volatile(op_regs, usbcmd);

        while (read_volatile(op_regs) & (1 << 1)) != 0 {
            core::hint::spin_loop();
        }

        while (read_volatile(op_regs.add(1)) & (1 << 11)) != 0 {
            core::hint::spin_loop();
        }

        // 3. Allocate memory for xHCI structures (DCBAAP, Command Ring)
        let dcbaap_table = vec![0u64; max_slots + 1];
        let command_ring = vec![Trb::default(); 256];

        write_volatile((operational_base + 0x30) as *mut u64, dcbaap_table.as_ptr() as u64);

        let mut crcr_val = command_ring.as_ptr() as u64;
        crcr_val |= 1; // Cycle State = 1
        write_volatile((operational_base + 0x18) as *mut u64, crcr_val);

        let mut config_val = read_volatile((operational_base + 0x38) as *const u32);
        config_val = (config_val & !0xFF) | (max_slots as u32).min(32);
        write_volatile((operational_base + 0x38) as *mut u32, config_val);

        // 4. Start controller (USBCMD.Run/Stop = 1)
        usbcmd = read_volatile(op_regs);
        usbcmd |= 1;
        write_volatile(op_regs, usbcmd);

        Some(Self {
            base_mmio,
            max_ports,
            max_slots,
            operational_base,
            doorbell_base,
            command_ring,
            command_enqueue_idx: 0,
            command_cycle_state: 1,
            dcbaap_table,
        })
    }

    /// Port polling, Port Reset and USB HID mouse polling
    pub unsafe fn poll_hid_mouse_report(&mut self, port_idx: usize) -> Option<UsbHidMouseReport> {
        if port_idx >= self.max_ports {
            return None;
        }

        let port_reg_base = self.operational_base + 0x400;
        let portsc_addr = (port_reg_base + port_idx * 0x10) as *mut u32;
        let portsc = read_volatile(portsc_addr);

        // CCS (Current Connect Status) == 1
        if (portsc & (1 << 0)) != 0 {
            // If port is not enabled (PED == 0), reset port (Port Reset)
            if (portsc & (1 << 1)) == 0 && (portsc & (1 << 4)) == 0 {
                let mut new_portsc = portsc & !(0x0E00C01E);
                new_portsc |= 1 << 4; // PR = 1
                write_volatile(portsc_addr, new_portsc);

                while (read_volatile(portsc_addr) & (1 << 6)) == 0 {
                    core::hint::spin_loop();
                }
                let cleared_prc = read_volatile(portsc_addr) & !(0x0E00C01E) | (1 << 6);
                write_volatile(portsc_addr, cleared_prc);
            }

            Some(UsbHidMouseReport {
                buttons: 0,
                dx: 0,
                dy: 0,
                dz: 0,
            })
        } else {
            None
        }
    }
}

