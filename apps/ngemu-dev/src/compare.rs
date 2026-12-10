//! Boundary-only BIOS comparison (`--features firmware`), built on
//! `forge-firmware` per the harness's `guides/firmware.md`.
//!
//! Runs a dump of a developer's own Neo Geo console BIOS beside our built-in
//! replacement, call by call, watching only what crosses the boundary between
//! game code and `$C00000..`. Never disassembles or prints BIOS bytes.

use std::borrow::Cow;

use forge_firmware::{Call, Memory, Register, Watched};
use ngemu_core::{Console, M68K_CYCLES_PER_FRAME, Pad};

/// Wrapped Neo Geo console implementing [`Watched`] for `forge-firmware`.
#[derive(Clone)]
pub struct NeoGeoWatched {
    /// Console running with the developer's own BIOS dump installed.
    pub console: Console,
    /// Built-in replacement BIOS image to swap in for each tested call.
    pub ours: std::sync::Arc<[u8]>,
}

impl Watched for NeoGeoWatched {
    fn begin_frame(&mut self, input: u32) -> u64 {
        self.console.begin_frame([Pad(input as u16), Pad::default()])
    }

    fn end_frame(&mut self) {
        self.console.end_frame();
    }

    fn step(&mut self) -> bool {
        let prev_sr = self.console.m68k.sr;
        let prev_pc = self.console.m68k.pc;
        self.console.step_m68k(false, false);
        // Heuristic: an interrupt was taken if SR IPL mask increased and PC jumped into vector/BIOS.
        let new_ipl = (self.console.m68k.sr >> 8) & 7;
        let old_ipl = (prev_sr >> 8) & 7;
        new_ipl > old_ipl && self.console.m68k.pc != prev_pc.wrapping_add(2)
    }

    fn cycles(&self) -> u64 {
        self.console.m68k.cycles()
    }

    fn frame_cycles(&self) -> u64 {
        M68K_CYCLES_PER_FRAME
    }

    fn pc(&self) -> u32 {
        self.console.m68k.pc
    }

    fn sp(&self) -> u32 {
        self.console.m68k.sp()
    }

    fn in_firmware(&self, address: u32) -> bool {
        (0x00C0_0000..0x00D0_0000).contains(&address)
    }

    fn entered(&self, from: u32) -> Option<Call> {
        let pc = self.console.m68k.pc;
        if self.in_firmware(from) || !self.in_firmware(pc) {
            return None;
        }
        // Check if caller executed JSR or BSR (which pushed a 4-byte return address).
        let op = self.console.peek_word_68k(from);
        let is_jsr = (op & 0xFFC0) == 0x4E80 || (op & 0xFF00) == 0x6100;
        Some(Call {
            entry: pc,
            from,
            back: self.console.m68k.sp().wrapping_add(if is_jsr { 4 } else { 0 }),
        })
    }

    fn registers(&self) -> Vec<Register> {
        let c = &self.console.m68k;
        let mut out = Vec::with_capacity(16);
        const DN: [&str; 8] = ["D0", "D1", "D2", "D3", "D4", "D5", "D6", "D7"];
        const AN: [&str; 7] = ["A0", "A1", "A2", "A3", "A4", "A5", "A6"];
        for (i, &name) in DN.iter().enumerate() {
            out.push(Register { name, value: u64::from(c.d[i]), bytes: 4, compared: 0xFFFF_FFFF });
        }
        for (i, &name) in AN.iter().enumerate() {
            out.push(Register { name, value: u64::from(c.a[i]), bytes: 4, compared: 0xFFFF_FFFF });
        }
        out.push(Register { name: "SR", value: u64::from(c.sr), bytes: 2, compared: 0x271F });
        out
    }

    fn take_registers(&mut self, from: &Self) {
        self.console.m68k.d = from.console.m68k.d;
        self.console.m68k.a = from.console.m68k.a;
        self.console.m68k.sr = from.console.m68k.sr;
    }

    fn memories(&self) -> Vec<Memory<'_>> {
        let mut fix = Vec::with_capacity(0x800 * 2);
        for &w in &self.console.lspc.vram_low[0x7000..0x7800] {
            fix.extend_from_slice(&w.to_be_bytes());
        }
        let mut scb = Vec::with_capacity(0x800 * 2);
        for &w in self.console.lspc.vram_high.iter() {
            scb.extend_from_slice(&w.to_be_bytes());
        }
        vec![
            Memory {
                name: "wram",
                base: 0x0010_0000,
                bytes: Cow::Borrowed(self.console.work_ram.as_slice()),
                stack: true,
                followed: true,
            },
            Memory {
                name: "sram",
                base: 0x00D0_0000,
                bytes: Cow::Borrowed(self.console.mvs_sram.as_slice()),
                stack: false,
                followed: true,
            },
            Memory {
                name: "fix",
                base: 0x0000_7000,
                bytes: Cow::Owned(fix),
                stack: false,
                followed: true,
            },
            Memory {
                name: "scb",
                base: 0x0000_8000,
                bytes: Cow::Owned(scb),
                stack: false,
                followed: true,
            },
        ]
    }

    fn take_memory(&mut self, name: &str, from: &Self) {
        match name {
            "wram" => self.console.work_ram.copy_from_slice(from.console.work_ram.as_slice()),
            "sram" => self.console.mvs_sram.copy_from_slice(from.console.mvs_sram.as_slice()),
            "fix" => {
                self.console.lspc.vram_low[0x7000..0x7800]
                    .copy_from_slice(&from.console.lspc.vram_low[0x7000..0x7800]);
            }
            "scb" => {
                self.console.lspc.vram_high.copy_from_slice(from.console.lspc.vram_high.as_slice());
            }
            _ => {}
        }
    }

    fn note_reads(&mut self) {
        self.console.set_record_bios_reads(true);
    }

    fn take_reads(&mut self) -> Vec<u32> {
        let reads = self.console.take_bios_reads();
        self.console.set_record_bios_reads(false);
        reads
    }

    fn firmware_byte(&self, address: u32) -> u8 {
        self.console.peek_byte_68k(address)
    }

    fn use_ours(&mut self) {
        self.console.bios_rom = self.ours.clone();
        self.console.custom_bios = false;
    }
}
