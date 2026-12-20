//! Runtime Neo Geo MVS cartridge protection devices and banking controllers.
//!
//! Ported from audited MAME `mame0289` (`BSD-3-Clause`) sources:
//! - `src/devices/machine/alpha_8921.cpp` (Alpha Denshi ALPHA-8921 / SNK PRO-CT0)
//! - `src/devices/bus/neogeo/prot_fatfury2.cpp`
//! - `src/devices/bus/neogeo/prot_kof98.cpp`
//! - `src/devices/bus/neogeo/prot_mslugx.cpp`
//! - `src/devices/bus/neogeo/prot_sma.cpp`
//! - `src/devices/bus/neogeo/prot_pvc.cpp`
//! - `src/devices/bus/neogeo/sbp.cpp`
//! - `src/devices/bus/neogeo/prot_misc.cpp`
//! - `src/devices/bus/neogeo/prot_cthd.cpp`
//! - `src/devices/bus/neogeo/prot_kof2k3bl.cpp`
//! - `src/devices/bus/neogeo/boot_kof10th.cpp`

use forge_state::{StateIo, Stateful};

use crate::cmc::bitswap;
use crate::crypto::DecryptSideData;
use crate::manifest::{BootVariant, CartScheme, SmaVariant};

/// Alpha Denshi ALPHA-8921 / SNK PRO-CT0 security serializer (`fatfury2`, `ssideki`).
#[derive(Clone, Debug, Default)]
pub struct Alpha8921 {
    clk: bool,
    load: bool,
    even: bool,
    h: bool,
    c: u32,
    gad: u8,
    gbd: u8,
    sr: u32,
    old_sr: u32,
    old_even: bool,
    old_h: bool,
}

impl Alpha8921 {
    pub fn reset(&mut self) {
        self.old_sr = !self.sr;
        self.old_even = !self.even;
        self.old_h = !self.h;
        self.update_output();
    }

    fn clk_w(&mut self, state: bool) {
        if self.clk != state {
            self.clk = state;
            if !self.clk {
                if self.load {
                    self.sr = self.c;
                } else if self.h {
                    self.sr = (((self.sr >> 24) & 0x3F) << 26)
                        | (((self.sr >> 16) & 0x3F) << 18)
                        | (((self.sr >> 8) & 0x3F) << 10)
                        | ((self.sr & 0x3F) << 2);
                } else {
                    self.sr = (((self.sr >> 26) & 0x3F) << 24)
                        | (((self.sr >> 18) & 0x3F) << 16)
                        | (((self.sr >> 10) & 0x3F) << 8)
                        | ((self.sr >> 2) & 0x3F);
                }
            }
        }
    }

    fn update_output(&mut self) {
        if self.old_sr != self.sr || self.old_even != self.even || self.old_h != self.h {
            if self.h {
                self.gbd = bitswap(self.sr, &[30, 22, 14, 6]) as u8;
                self.gad = bitswap(self.sr, &[31, 23, 15, 7]) as u8;
            } else {
                self.gbd = bitswap(self.sr, &[25, 17, 9, 1]) as u8;
                self.gad = bitswap(self.sr, &[24, 16, 8, 0]) as u8;
            }
            if self.even {
                std::mem::swap(&mut self.gad, &mut self.gbd);
            }
            self.old_sr = self.sr;
            self.old_even = self.even;
            self.old_h = self.h;
        }
    }

    /// Fatal Fury 2 / Super Sidekicks PRO-CT0 read (`$200000..=$2FFFFF`, word offset).
    pub fn fatfury2_read(&mut self, word_offset: u32) -> u16 {
        self.even = ((word_offset >> 1) & 1) != 0;
        self.h = ((word_offset >> 2) & 1) != 0;
        self.update_output();
        let gad = u16::from(self.gad & 0x0F);
        let gbd = u16::from(self.gbd & 0x0F);
        ((gbd & 3) << 6) | (((gbd >> 2) & 3) << 4) | ((gad & 3) << 2) | ((gad >> 2) & 3)
    }

    /// Fatal Fury 2 / Super Sidekicks PRO-CT0 write (`$200000..=$2FFFFF`, word offset).
    pub fn fatfury2_write(&mut self, word_offset: u32, data: u16) {
        const PIN_MAP: [u8; 16] = [15, 11, 14, 10, 13, 9, 12, 8, 7, 3, 6, 2, 5, 1, 4, 0];
        self.clk_w(true);
        self.load = (word_offset & 1) != 0;
        self.even = ((word_offset >> 1) & 1) != 0;
        self.h = ((word_offset >> 2) & 1) != 0;
        let addr_bits = (word_offset >> 3) & 0xFFFF;
        self.c = (bitswap(addr_bits, &PIN_MAP) << 16) | bitswap(u32::from(data), &PIN_MAP);
        self.clk_w(false);
    }
}

impl Stateful for Alpha8921 {
    fn state(&mut self, io: &mut StateIo) {
        io.section(*b"A892", 1, |io, _| {
            self.clk.state(io);
            self.load.state(io);
            self.even.state(io);
            self.h.state(io);
            self.c.state(io);
            self.gad.state(io);
            self.gbd.state(io);
            self.sr.state(io);
            self.old_sr.state(io);
            self.old_even.state(io);
            self.old_h.state(io);
        });
    }
}

/// Active runtime protection device attached to a Neo Geo MVS cartridge.
#[derive(Clone, Debug)]
pub enum CartProt {
    None,
    FatFury2(Alpha8921),
    Kof98 {
        state: u8,
        default_rom: [u16; 2],
    },
    MslugX {
        command: u16,
        counter: u32,
    },
    Sma {
        variant: SmaVariant,
        rng: u16,
    },
    Pvc {
        ram: Box<[u16; 0x1000]>,
    },
    Sbp,
    Kog,
    CartSram8k {
        ram: Box<[u8; 0x2000]>,
        is_vliner: bool,
    },
    Cthd2k3,
    Ms5plus,
    Kf2k3bl {
        ram: Box<[u16; 0x1000]>,
        overlay: u16,
        initial_overlay: u16,
        is_pl: bool,
    },
    Kof10th {
        ram: Box<[u16; 0x1000]>,
        ram2: Box<[u16; 0x1_0000]>,
        initial_ram2: Vec<u8>,
        special_bank: u32,
    },
}

impl CartProt {
    /// Construct the runtime protection device for a cartridge scheme and decrypted side data.
    pub fn from_scheme(scheme: CartScheme, side: &DecryptSideData) -> Self {
        let mut prot = match scheme {
            CartScheme::FatFury2 => Self::FatFury2(Alpha8921::default()),
            CartScheme::Kof98 => Self::Kof98 { state: 0, default_rom: side.kof98_default },
            CartScheme::MslugX => Self::MslugX { command: 0, counter: 0 },
            CartScheme::Sma(variant) => Self::Sma { variant, rng: 0x2345 },
            CartScheme::Pvc(_)
            | CartScheme::NeoPcbMs5
            | CartScheme::NeoPcbSvc
            | CartScheme::NeoPcbKf2k3
            | CartScheme::Boot(BootVariant::Svcboot | BootVariant::Svcsplus) => {
                Self::Pvc { ram: Box::new([0u16; 0x1000]) }
            }
            CartScheme::Sbp => Self::Sbp,
            CartScheme::Kog => Self::Kog,
            CartScheme::Vliner => {
                Self::CartSram8k { ram: Box::new([0u8; 0x2000]), is_vliner: true }
            }
            CartScheme::Cmc50 { sram_8k: true, .. } => {
                Self::CartSram8k { ram: Box::new([0u8; 0x2000]), is_vliner: false }
            }
            CartScheme::Boot(BootVariant::Cthd2k3 | BootVariant::Ct2k3sp) => Self::Cthd2k3,
            CartScheme::Boot(BootVariant::Ms5plus) => Self::Ms5plus,
            CartScheme::Boot(BootVariant::Kf2k3bl | BootVariant::Kf2k3upl) => Self::Kf2k3bl {
                ram: Box::new([0u16; 0x1000]),
                overlay: side.kf2k3bl_overlay,
                initial_overlay: side.kf2k3bl_overlay,
                is_pl: false,
            },
            CartScheme::Boot(BootVariant::Kf2k3pl) => Self::Kf2k3bl {
                ram: Box::new([0u16; 0x1000]),
                overlay: side.kf2k3bl_overlay,
                initial_overlay: side.kf2k3bl_overlay,
                is_pl: true,
            },
            CartScheme::Boot(BootVariant::Kof10th) => Self::Kof10th {
                ram: Box::new([0u16; 0x1000]),
                ram2: Box::new([0u16; 0x1_0000]),
                initial_ram2: side.kof10th_ram2.clone(),
                special_bank: 0,
            },
            _ => Self::None,
        };
        prot.reset();
        prot
    }

    /// Reset transient protection state on machine reset (preserving battery-backed 8 KiB SRAM).
    pub fn reset(&mut self) {
        match self {
            Self::FatFury2(a) => a.reset(),
            Self::Kof98 { state, .. } => *state = 0,
            Self::MslugX { command, counter } => {
                *command = 0;
                *counter = 0;
            }
            Self::Sma { rng, .. } => *rng = 0x2345,
            Self::Pvc { ram } => ram.fill(0),
            Self::Kf2k3bl { ram, overlay, initial_overlay, .. } => {
                ram.fill(0);
                *overlay = *initial_overlay;
            }
            Self::Kof10th { ram, ram2, initial_ram2, special_bank } => {
                ram.fill(0);
                ram2.fill(0);
                for (i, pair) in initial_ram2.as_chunks::<2>().0.iter().take(ram2.len()).enumerate()
                {
                    ram2[i] = u16::from_be_bytes([pair[0], pair[1]]);
                }
                *special_bank = 0;
            }
            Self::None
            | Self::Sbp
            | Self::Kog
            | Self::CartSram8k { .. }
            | Self::Cthd2k3
            | Self::Ms5plus => {}
        }
    }

    /// Check if this cartridge overrides standard `$2FFFF0` banking writes.
    #[must_use]
    pub fn uses_custom_banking(&self) -> bool {
        matches!(
            self,
            Self::Sma { .. }
                | Self::Pvc { .. }
                | Self::Cthd2k3
                | Self::Ms5plus
                | Self::Kf2k3bl { .. }
                | Self::Kof10th { .. }
        )
    }

    /// Intercept 68000 reads in low P-ROM (`$000080..=$0FFFFF`).
    /// Returns `Some(word)` when the protection chip overlays the read.
    pub fn read_lo_rom_word(&mut self, addr: u32, p_rom: &[u8]) -> Option<u16> {
        let addr = addr & !1;
        match self {
            Self::Kof98 { state, default_rom } if (0x00_0100..=0x00_0102).contains(&addr) => {
                let idx = ((addr - 0x100) >> 1) as usize;
                let val = match *state {
                    1 => [0x00C2, 0x00FD][idx],
                    2 => [0x4E45, 0x4F2D][idx],
                    _ => default_rom[idx],
                };
                Some(val)
            }
            Self::Sbp if (0x00_0200..=0x00_1FFE).contains(&addr) => {
                let off = addr as usize;
                let orig = if off + 1 < p_rom.len() {
                    u16::from_be_bytes([p_rom[off], p_rom[off + 1]])
                } else {
                    0xFFFF
                };
                if addr == 0x00_0D5E {
                    Some(orig)
                } else {
                    Some(bitswap(
                        u32::from(orig),
                        &[11, 10, 9, 8, 15, 14, 13, 12, 3, 2, 1, 0, 7, 6, 5, 4],
                    ) as u16)
                }
            }
            Self::Kog if addr == 0x0F_FFFE => Some(0xFF01),
            Self::Kf2k3bl { overlay, is_pl: false, .. } if addr == 0x05_8196 => Some(*overlay),
            Self::Kof10th { ram2, special_bank, .. } => {
                if (0x0E_0000..=0x0F_FFFE).contains(&addr) {
                    let idx = ((addr - 0x0E_0000) >> 1) as usize;
                    Some(ram2[idx])
                } else if *special_bank != 0 && (0x00_0080..=0x0D_FFFE).contains(&addr) {
                    let off = (*special_bank as usize) + (addr as usize);
                    if off + 1 < p_rom.len() {
                        Some(u16::from_be_bytes([p_rom[off], p_rom[off + 1]]))
                    } else {
                        Some(0xFFFF)
                    }
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Intercept 68000 word reads in banked P-ROM space (`$200000..=$2FFFFF`).
    ///
    /// `read_main_byte` and `read_main_word` are used by `MslugX` protection to sample
    /// `$DEDD2` (P-ROM) and `$10F00A` (68k work RAM).
    pub fn read_bank_word<FB, FW>(
        &mut self,
        addr: u32,
        read_main_byte: FB,
        read_main_word: FW,
    ) -> Option<u16>
    where
        FB: Fn(u32) -> u8,
        FW: Fn(u32) -> u16,
    {
        let addr = addr & !1;
        match self {
            Self::FatFury2(a) => Some(a.fatfury2_read((addr - 0x20_0000) >> 1)),
            Self::MslugX { command, counter } if (0x2F_FFE0..=0x2F_FFEE).contains(&addr) => {
                let res = match *command {
                    0x0001 => {
                        let byte = read_main_byte(0x0D_EDD2 + ((*counter >> 3) & 0xFFF));
                        let bit = (byte >> ((!*counter) & 7)) & 1;
                        *counter = counter.wrapping_add(1);
                        u16::from(bit)
                    }
                    0x0FFF => {
                        let select = i32::from(read_main_word(0x10_F00A)).wrapping_sub(1);
                        let byte = read_main_byte(0x0D_EDD2 + (((select >> 3) as u32) & 0xFFF));
                        let bit = (byte >> (((!select) as u32) & 7)) & 1;
                        u16::from(bit)
                    }
                    _ => 0,
                };
                Some(res)
            }
            Self::Sma { variant, rng } => {
                if addr == 0x2F_E446 {
                    return Some(0x9A37);
                }
                let is_rng = match variant {
                    SmaVariant::Kof99 => addr == 0x2F_FFF8 || addr == 0x2F_FFFA,
                    SmaVariant::Garou | SmaVariant::GarouH => {
                        addr == 0x2F_FFCC || addr == 0x2F_FFF0
                    }
                    SmaVariant::Kof2000 => addr == 0x2F_FFD8 || addr == 0x2F_FFDA,
                    SmaVariant::Mslug3 | SmaVariant::Mslug3a => false,
                };
                if is_rng { Some(sma_random_step(rng)) } else { None }
            }
            Self::Pvc { ram } if (0x2F_E000..=0x2F_FFFE).contains(&addr) => {
                Some(ram[((addr - 0x2F_E000) >> 1) as usize])
            }
            Self::Kf2k3bl { ram, .. } if (0x2F_E000..=0x2F_FFFE).contains(&addr) => {
                Some(ram[((addr - 0x2F_E000) >> 1) as usize])
            }
            Self::Kof10th { ram, .. } if (0x2F_E000..=0x2F_FFFE).contains(&addr) => {
                Some(ram[((addr - 0x2F_E000) >> 1) as usize])
            }
            Self::Ms5plus if (0x2F_FFF0..=0x2F_FFFE).contains(&addr) => Some(0x00A0),
            Self::CartSram8k { ram, is_vliner } => {
                if (0x20_0000..=0x20_1FFE).contains(&addr) {
                    let off = (addr - 0x20_0000) as usize;
                    Some(u16::from_be_bytes([ram[off], ram[off + 1]]))
                } else if *is_vliner && (addr == 0x28_0000 || addr == 0x2C_0000) {
                    Some(0xFFFF)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Intercept 68000 writes in `$200000..=$2FFFFF` (and `$000200..=$001FFF` for `sbp`).
    ///
    /// `mask` is `0xFFFF` for word writes, `0xFF00` for even-byte writes, `0x00FF` for odd-byte writes.
    /// Returns `Some(new_bank_byte_offset)` when a protection write updates the banked P-ROM base.
    pub fn write_word(&mut self, addr: u32, data: u16, mask: u16, s_rom: &mut [u8]) -> Option<u32> {
        let addr = addr & !1;
        if addr < 0x20_0000 {
            return None;
        }
        match self {
            Self::FatFury2(a) => {
                a.fatfury2_write((addr - 0x20_0000) >> 1, data);
                None
            }
            Self::Kof98 { state, .. } if addr == 0x20_AAAA => {
                match data {
                    0x0090 => *state = 1,
                    0x00F0 => *state = 2,
                    _ => {}
                }
                None
            }
            Self::MslugX { command, counter } if (0x2F_FFE0..=0x2F_FFEE).contains(&addr) => {
                match (addr - 0x2F_FFE0) >> 1 {
                    0 => *command = 0,
                    1 | 2 => *command |= data,
                    5 => {
                        *counter = 0;
                        *command = 0;
                    }
                    _ => {}
                }
                None
            }
            Self::Sma { variant, .. } => {
                let bank_addr = match variant {
                    SmaVariant::Kof99 => 0x2F_FFF0,
                    SmaVariant::Garou | SmaVariant::GarouH => 0x2F_FFC0,
                    SmaVariant::Mslug3 | SmaVariant::Mslug3a => 0x2F_FFE4,
                    SmaVariant::Kof2000 => 0x2F_FFEC,
                };
                if addr == bank_addr { Some(sma_bank_base(*variant, data)) } else { None }
            }
            Self::Pvc { ram } if (0x2F_E000..=0x2F_FFFE).contains(&addr) => {
                let off = ((addr - 0x2F_E000) >> 1) as usize;
                ram[off] = (ram[off] & !mask) | (data & mask);
                if off == 0xFF0 {
                    pvc_unpack_color(ram);
                } else if off == 0xFF4 || off == 0xFF5 {
                    pvc_pack_color(ram);
                } else if off >= 0xFF8 {
                    let bank = (u32::from(ram[0xFF8]) >> 8) | (u32::from(ram[0xFF9]) << 8);
                    ram[0xFF8] = (ram[0xFF8] & 0xFE00) | 0x00A0;
                    ram[0xFF9] &= 0x7FFF;
                    return Some(bank.wrapping_add(0x10_0000));
                }
                None
            }
            Self::Cthd2k3 if addr == 0x2F_FFF0 => {
                const BANKS: [u32; 8] = [1, 0, 1, 0, 1, 0, 3, 2];
                Some((BANKS[(data & 7) as usize] + 1) * 0x10_0000)
            }
            Self::Ms5plus if (0x2F_FFF0..=0x2F_FFFE).contains(&addr) => {
                let off = (addr - 0x2F_FFF0) >> 1;
                if off == 0 && data == 0x00A0 {
                    Some(0x00A0)
                } else if off == 2 {
                    Some(u32::from(data >> 4) * 0x10_0000)
                } else {
                    None
                }
            }
            Self::Kf2k3bl { ram, overlay, is_pl, .. }
                if (0x2F_E000..=0x2F_FFFE).contains(&addr) =>
            {
                let off = ((addr - 0x2F_E000) >> 1) as usize;
                ram[off] = (ram[off] & !mask) | (data & mask);
                if off == 0xFF8 || off == 0xFF9 {
                    let w8 = ram[0xFF8];
                    let w9 = ram[0xFF9];
                    let prt = w9 & 0x00FF;
                    let bank = if *is_pl {
                        // kof2003p_w: uses low byte of ram[0xFF8]
                        0x10_0000 + ((u32::from(w9) << 8) | u32::from(w8 & 0x00FF))
                    } else {
                        // kof2003_w: uses high byte of ram[0xFF8]
                        0x10_0000 + ((u32::from(w9) << 8) | u32::from(w8 >> 8))
                    };
                    if *is_pl {
                        ram[0xFF8] &= 0xFFFE;
                        ram[0xFF9] &= 0x7FFF;
                    } else {
                        ram[0xFF8] = (ram[0xFF8] & 0xFE00) | 0x00A0;
                        ram[0xFF9] &= 0x7FFF;
                    }
                    *overlay = (*overlay & 0xFF00) | prt;
                    return Some(bank);
                }
                None
            }
            Self::Kof10th { ram, ram2, special_bank, .. } => {
                let word_off = ((addr - 0x20_0000) >> 1) as usize;
                if word_off < 0x2_0000 {
                    if ram[0xFFE] == 0 {
                        let idx = word_off & 0xFFFF;
                        ram2[idx] = (ram2[idx] & !mask) | (data & mask);
                    } else if word_off < s_rom.len() {
                        s_rom[word_off] =
                            bitswap(u32::from(data & 0xFF), &[7, 6, 0, 4, 3, 2, 1, 5]) as u8;
                    }
                    None
                } else if word_off >= 0x7_F000 {
                    let r_off = word_off & 0x0FFF;
                    let mut new_bank = None;
                    if word_off == 0x7_FFF8 {
                        let mut bank = 0x10_0000 + (u32::from(data & 7) << 20);
                        if bank >= 0x70_0000 {
                            bank = 0x10_0000;
                        }
                        new_bank = Some(bank);
                    } else if word_off == 0x7_FFFC && ram[0xFFC] != data {
                        *special_bank = if (data & 1) != 0 { 0x80_0000 } else { 0x70_0000 };
                    }
                    ram[r_off] = (ram[r_off] & !mask) | (data & mask);
                    new_bank
                } else {
                    None
                }
            }
            Self::CartSram8k { ram, .. } if (0x20_0000..=0x20_1FFE).contains(&addr) => {
                let off = (addr - 0x20_0000) as usize;
                if (mask & 0xFF00) != 0 {
                    ram[off] = (data >> 8) as u8;
                }
                if (mask & 0x00FF) != 0 {
                    ram[off + 1] = data as u8;
                }
                None
            }
            _ => None,
        }
    }
}

fn sma_random_step(rng: &mut u16) -> u16 {
    let old = *rng;
    let newbit = ((old >> 2)
        ^ (old >> 3)
        ^ (old >> 5)
        ^ (old >> 6)
        ^ (old >> 7)
        ^ (old >> 11)
        ^ (old >> 12)
        ^ (old >> 15))
        & 1;
    *rng = (old << 1) | newbit;
    old
}

pub fn sma_bank_base(variant: SmaVariant, sel: u16) -> u32 {
    const KOF99_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x100000, 0x200000, 0x300000, 0x3CC000, 0x4CC000, 0x3F2000, 0x4F2000,
            0x407800, 0x507800, 0x40D000, 0x50D000, 0x417800, 0x517800, 0x420800, 0x520800,
            0x424800, 0x524800, 0x429000, 0x529000, 0x42E800, 0x52E800, 0x431800, 0x531800,
            0x54D000, 0x551000, 0x567000, 0x592800, 0x588800, 0x581800, 0x599800, 0x594800,
            0x598000,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };
    const GAROU_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x100000, 0x200000, 0x300000, 0x280000, 0x380000, 0x2D0000, 0x3D0000,
            0x2F0000, 0x3F0000, 0x400000, 0x500000, 0x420000, 0x520000, 0x440000, 0x540000,
            0x498000, 0x598000, 0x4A0000, 0x5A0000, 0x4A8000, 0x5A8000, 0x4B0000, 0x5B0000,
            0x4B8000, 0x5B8000, 0x4C0000, 0x5C0000, 0x4C8000, 0x5C8000, 0x4D0000, 0x5D0000,
            0x458000, 0x558000, 0x460000, 0x560000, 0x468000, 0x568000, 0x470000, 0x570000,
            0x478000, 0x578000, 0x480000, 0x580000, 0x488000, 0x588000, 0x490000, 0x590000,
            0x5D0000, 0x5D8000, 0x5E0000, 0x5E8000, 0x5F0000, 0x5F8000, 0x600000,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };
    const GAROUH_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x100000, 0x200000, 0x300000, 0x280000, 0x380000, 0x2D0000, 0x3D0000,
            0x2C8000, 0x3C8000, 0x400000, 0x500000, 0x420000, 0x520000, 0x440000, 0x540000,
            0x598000, 0x698000, 0x5A0000, 0x6A0000, 0x5A8000, 0x6A8000, 0x5B0000, 0x6B0000,
            0x5B8000, 0x6B8000, 0x5C0000, 0x6C0000, 0x5C8000, 0x6C8000, 0x5D0000, 0x6D0000,
            0x458000, 0x558000, 0x460000, 0x560000, 0x468000, 0x568000, 0x470000, 0x570000,
            0x478000, 0x578000, 0x480000, 0x580000, 0x488000, 0x588000, 0x490000, 0x590000,
            0x5D8000, 0x6D8000, 0x5E0000, 0x6E0000, 0x5E8000, 0x6E8000, 0x6E8000,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };
    const MSLUG3_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x020000, 0x040000, 0x060000, 0x070000, 0x090000, 0x0B0000, 0x0D0000,
            0x0E0000, 0x0F0000, 0x120000, 0x130000, 0x140000, 0x150000, 0x180000, 0x190000,
            0x1A0000, 0x1B0000, 0x1E0000, 0x1F0000, 0x200000, 0x210000, 0x240000, 0x250000,
            0x260000, 0x270000, 0x2A0000, 0x2B0000, 0x2C0000, 0x2D0000, 0x300000, 0x310000,
            0x320000, 0x330000, 0x360000, 0x370000, 0x380000, 0x390000, 0x3C0000, 0x3D0000,
            0x400000, 0x410000, 0x440000, 0x450000, 0x460000, 0x470000, 0x4A0000, 0x4B0000,
            0x4C0000,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };
    const MSLUG3A_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x030000, 0x040000, 0x070000, 0x080000, 0x0A0000, 0x0C0000, 0x0E0000,
            0x0F0000, 0x100000, 0x130000, 0x140000, 0x150000, 0x160000, 0x190000, 0x1A0000,
            0x1B0000, 0x1C0000, 0x1F0000, 0x200000, 0x210000, 0x220000, 0x250000, 0x260000,
            0x270000, 0x280000, 0x2B0000, 0x2C0000, 0x2D0000, 0x2E0000, 0x310000, 0x320000,
            0x330000, 0x340000, 0x370000, 0x380000, 0x390000, 0x3A0000, 0x3D0000, 0x3E0000,
            0x400000, 0x410000, 0x440000, 0x450000, 0x460000, 0x470000, 0x4A0000, 0x4B0000,
            0x4C0000,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };
    const KOF2000_OFF: [u32; 64] = {
        let mut t = [0u32; 64];
        let vals = [
            0x000000, 0x100000, 0x200000, 0x300000, 0x3F7800, 0x4F7800, 0x3FF800, 0x4FF800,
            0x407800, 0x507800, 0x40F800, 0x50F800, 0x416800, 0x516800, 0x41D800, 0x51D800,
            0x424000, 0x524000, 0x523800, 0x623800, 0x526000, 0x626000, 0x528000, 0x628000,
            0x52A000, 0x62A000, 0x52B800, 0x62B800, 0x52D000, 0x62D000, 0x52E800, 0x62E800,
            0x618000, 0x619000, 0x61A000, 0x61A800,
        ];
        let mut i = 0;
        while i < vals.len() {
            t[i] = vals[i];
            i += 1;
        }
        t
    };

    let (idx, table) = match variant {
        SmaVariant::Kof99 => (bitswap(u32::from(sel), &[5, 12, 10, 8, 6, 14]) as usize, &KOF99_OFF),
        SmaVariant::Garou => (bitswap(u32::from(sel), &[12, 14, 6, 7, 9, 5]) as usize, &GAROU_OFF),
        SmaVariant::GarouH => {
            (bitswap(u32::from(sel), &[13, 11, 2, 14, 8, 4]) as usize, &GAROUH_OFF)
        }
        SmaVariant::Mslug3 => {
            (bitswap(u32::from(sel), &[9, 3, 6, 15, 12, 14]) as usize, &MSLUG3_OFF)
        }
        SmaVariant::Mslug3a => {
            (bitswap(u32::from(sel), &[11, 12, 6, 1, 3, 15]) as usize, &MSLUG3A_OFF)
        }
        SmaVariant::Kof2000 => {
            (bitswap(u32::from(sel), &[5, 10, 3, 7, 14, 15]) as usize, &KOF2000_OFF)
        }
    };
    0x10_0000 + table[idx]
}

fn pvc_unpack_color(ram: &mut [u16; 0x1000]) {
    let pen = ram[0xFF0];
    let b = ((pen & 0x000F) << 1) | ((pen & 0x1000) >> 12);
    let g = ((pen & 0x00F0) >> 3) | ((pen & 0x2000) >> 13);
    let r = ((pen & 0x0F00) >> 7) | ((pen & 0x4000) >> 14);
    let s = (pen & 0x8000) >> 15;
    ram[0xFF1] = (g << 8) | b;
    ram[0xFF2] = (s << 8) | r;
}

fn pvc_pack_color(ram: &mut [u16; 0x1000]) {
    let gb = ram[0xFF4];
    let sr = ram[0xFF5];
    ram[0xFF6] = ((gb & 0x001E) >> 1)
        | ((gb & 0x1E00) >> 5)
        | ((sr & 0x001E) << 7)
        | ((gb & 0x0001) << 12)
        | ((gb & 0x0100) << 5)
        | ((sr & 0x0001) << 14)
        | ((sr & 0x0100) << 7);
}

impl Stateful for CartProt {
    fn state(&mut self, io: &mut StateIo) {
        io.section(*b"CPRT", 1, |io, _| match self {
            Self::None | Self::Sbp | Self::Kog | Self::Cthd2k3 | Self::Ms5plus => {}
            Self::FatFury2(a) => a.state(io),
            Self::Kof98 { state, .. } => state.state(io),
            Self::MslugX { command, counter } => {
                command.state(io);
                counter.state(io);
            }
            Self::Sma { rng, .. } => rng.state(io),
            Self::Pvc { ram } => ram.state(io),
            Self::CartSram8k { ram, .. } => ram.state(io),
            Self::Kf2k3bl { ram, overlay, .. } => {
                overlay.state(io);
                ram.state(io);
            }
            Self::Kof10th { ram, ram2, special_bank, .. } => {
                special_bank.state(io);
                ram.state(io);
                ram2.state(io);
            }
        });
    }
}
