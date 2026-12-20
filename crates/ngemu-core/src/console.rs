//! SNK Neo Geo console machine (`MVS`, `AES`, and `Neo Geo CD / CDZ`).
//!
//! Coordinates the 12 MHz MC68000 (`ng-m68000`), 4 MHz Z80 (`forge-z80`),
//! 6 MHz LSPC2 (`ng-video`), 8 MHz YM2610 (`ng-ym2610`), NEC uPD4990A RTC,
//! cartridge/CD memory buses, audio resampling, and `forge-state` savestates.

use forge_disc::Disc;
use std::sync::Arc;

use forge_m68000::{Bus as M68kBus, Cpu as M68kCpu};
use forge_ng_bios::{build_cd_bios, build_mvs_aes_bios, build_sfix, build_sm1, cd_svc};
use forge_ng_video::palette::neo_color_to_rgba;
use forge_ng_video::{
    FIRST_VISIBLE_SCANLINE, LAST_VISIBLE_SCANLINE, Lspc2, MAX_SPRITES, MAX_SPRITES_PER_LINE,
    SCANLINES_PER_FRAME, SCREEN_HEIGHT, SCREEN_WIDTH,
};
use forge_state::{StateIo, Stateful};
use forge_ym2610::{NATIVE_SAMPLE_RATE, Ym2610};
use forge_z80::{Bus as Z80Bus, Cpu as Z80Cpu};
use ngemu_cart_prot::{BootVariant, CartProt, CartScheme};

use crate::cartridge::{Board, Cartridge, PvcState};
use crate::cd::CdHardware;
use crate::input::Pad;
use crate::rtc::Upd4990a;

/// Master crystal frequency (24 MHz).
pub const MASTER_CLOCK_HZ: u64 = 24_000_000;
/// MC68000 cycles per scanline (`384 pixels * 2`).
pub const M68K_CYCLES_PER_LINE: u64 = 768;
/// Z80 cycles per scanline (`768 / 3`).
pub const Z80_CYCLES_PER_LINE: u64 = 256;
/// MC68000 cycles per full 264-line NTSC frame (`264 * 768 = 202,752`).
pub const M68K_CYCLES_PER_FRAME: u64 = M68K_CYCLES_PER_LINE * SCANLINES_PER_FRAME as u64;
/// Exact NTSC/MVS frame rate (`12_000_000 / 202_752 ≈ 59.185606 Hz`).
pub const FRAME_RATE: f64 = 12_000_000.0 / M68K_CYCLES_PER_FRAME as f64;
/// Host stereo audio output sample rate (44,100 Hz).
pub const AUDIO_SAMPLE_RATE: u32 = 44_100;

/// Cartridge hardware mode (selected by the player via core settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SystemMode {
    /// Neo Geo MVS (arcade board: coin chutes, 64 KiB backup RAM, uPD4990A RTC).
    #[default]
    Mvs = 0,
    /// Neo Geo AES (home console: free play, no backup RAM or RTC).
    Aes = 1,
}

/// Console region setting (sets BIOS `$C00401` and soft DIP selection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Region {
    /// Japan (`0`).
    Japan = 0,
    /// USA (`1`).
    #[default]
    Usa = 1,
    /// Europe (`2`).
    Europe = 2,
}

/// Neo Geo CD drive loading speed setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum CdSpeed {
    /// Instant / fast loading (default for smooth play).
    #[default]
    Fast = 0,
    /// Authentic Neo Geo CDZ (2x) loading pace.
    Cdz2x = 1,
    /// Authentic Neo Geo CD (1x) loading pace.
    Cd1x = 2,
}

/// Neo Geo CD console hardware model selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum CdModel {
    /// Automatic CD model selection (default).
    #[default]
    Auto = 0,
    /// Original Japanese Neo Geo CD front-loading tray model (1x drive).
    FrontLoader = 1,
    /// Standard Neo Geo CD top-loading model (1x drive).
    TopLoader = 2,
    /// Neo Geo CDZ (2x drive + expanded cache).
    Cdz = 3,
}

/// Built-in BIOS soft DIP difficulty override (`$10FD8A..$10FD93`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Difficulty {
    /// Level 4 (Normal) / leave cartridge default soft DIP untouched.
    #[default]
    Default = 0,
    /// Level 1 (Easiest).
    Level1 = 1,
    /// Level 2.
    Level2 = 2,
    /// Level 3.
    Level3 = 3,
    /// Level 5.
    Level5 = 4,
    /// Level 6.
    Level6 = 5,
    /// Level 7.
    Level7 = 6,
    /// Level 8 (Hardest).
    Level8 = 7,
}

impl Difficulty {
    /// Target 0-based Neo Geo difficulty level (`0` = Level 1 .. `7` = Level 8),
    /// or `None` when set to [`Self::Default`].
    #[must_use]
    pub const fn level_index(self) -> Option<usize> {
        match self {
            Self::Default => None,
            Self::Level1 => Some(0),
            Self::Level2 => Some(1),
            Self::Level3 => Some(2),
            Self::Level5 => Some(4),
            Self::Level6 => Some(5),
            Self::Level7 => Some(6),
            Self::Level8 => Some(7),
        }
    }
}

/// Built-in BIOS soft DIP blood / violence override (`$10FD8A..$10FD93`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum BloodViolence {
    /// Keep the cartridge's region default.
    #[default]
    Default = 0,
    /// Force blood / violence On (uncensored) where the cartridge defines it.
    On = 1,
    /// Force blood / violence Off (censored) where the cartridge defines it.
    Off = 2,
}

/// User-configurable Neo Geo machine settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// MVS arcade vs AES home console mode for cartridges.
    pub system: SystemMode,
    /// Console region (Japan, USA, Europe).
    pub region: Region,
    /// CD drive speed (applies to Neo Geo CD / CDZ images).
    pub cd_speed: CdSpeed,
    /// Neo Geo CD hardware model (Auto, Front Loader, Top Loader, CDZ).
    pub cd_model: CdModel,
    /// MVS hardware DIP 7 (bit 6, active-low) Free Play mode.
    pub free_play: bool,
    /// MVS hardware DIP 1 (bit 0, active-low) Setting / Service Mode and `$300081` bit 7 test switch.
    pub service_mode: bool,
    /// Built-in BIOS soft DIP difficulty override.
    pub difficulty: Difficulty,
    /// Built-in BIOS soft DIP blood / violence override.
    pub blood_violence: BloodViolence,
    /// Whether the 2 KiB Neo Geo memory card is inserted on cartridge systems.
    pub memcard_inserted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            system: SystemMode::default(),
            region: Region::default(),
            cd_speed: CdSpeed::default(),
            cd_model: CdModel::default(),
            free_play: false,
            service_mode: false,
            difficulty: Difficulty::default(),
            blood_violence: BloodViolence::default(),
            memcard_inserted: true,
        }
    }
}

/// General hardware timing and sprite-limit overrides exposed as a plug point
/// for optional extras.
///
/// Defaults match stock Neo Geo hardware: 12 MHz MC68000 (`768` cycles per
/// scanline, `0` extra VBlank cycles) and `96` sprites per scanline on LSPC2.
/// Z80, YM2610, and display refresh always stay locked to native hardware rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareLimits {
    /// MC68000 cycles executed per active scanline (`M68K_CYCLES_PER_LINE = 768` at 1x).
    pub m68k_cycles_per_line: u64,
    /// Extra MC68000 cycles injected during VSync/VBlank (`0` on stock hardware).
    /// Keeps active-display scanline and raster timing at stock 12 MHz while
    /// giving heavy games additional CPU headroom per frame.
    pub m68k_extra_vblank_cycles: u64,
    /// Maximum sprites evaluated per scanline by LSPC2 (`96` stock, up to `381`).
    pub max_sprites_per_line: usize,
}

impl Default for HardwareLimits {
    fn default() -> Self {
        Self {
            m68k_cycles_per_line: M68K_CYCLES_PER_LINE,
            m68k_extra_vblank_cycles: 0,
            max_sprites_per_line: MAX_SPRITES_PER_LINE,
        }
    }
}

/// Active media loaded in the console.
#[derive(Clone)]
pub enum Media {
    /// No cartridge or disc loaded.
    None,
    /// Cartridge (MVS / AES).
    Cart(std::sync::Arc<Cartridge>),
    /// Neo Geo CD / CDZ disc.
    Cd(Box<CdHardware>),
}

/// Complete SNK Neo Geo console state.
#[derive(Clone)]
pub struct Console {
    /// Active settings.
    pub settings: Settings,
    /// Main 12 MHz Motorola 68000 CPU.
    pub m68k: M68kCpu,
    /// Sound 4 MHz Zilog Z80 CPU.
    pub z80: Z80Cpu,
    /// LSPC2 video processor, VRAM, palette RAM, and framebuffer.
    pub lspc: Lspc2,
    /// Yamaha YM2610 (OPNB) audio synthesizer.
    pub ym: Ym2610,
    /// NEC uPD4990A RTC (MVS).
    pub rtc: Upd4990a,
    /// Loaded cartridge or CD image.
    pub media: Media,
    /// 64 KiB 68000 work RAM (`$100000–$10FFFF`).
    pub work_ram: Box<[u8; 0x10000]>,
    /// 2 KiB Z80 work RAM (`$F800–$FFFF` on cartridge systems).
    pub z80_ram: Box<[u8; 0x0800]>,
    /// 64 KiB MVS battery-backed SRAM (`$D00000–$D0FFFF`).
    pub mvs_sram: Box<[u8; 0x10000]>,
    /// 2 KiB Neo Geo memory card SRAM (`$800000–$800FFF` odd bytes).
    pub memcard: Box<[u8; 0x0800]>,
    /// `NEO-PVC` cartridge runtime RAM/registers (used for unlisted decrypted PVC fallback sets).
    pub pvc: PvcState,
    /// Active cartridge protection device for manifest-matched MVS cartridges.
    pub cart_prot: CartProt,
    /// Cached `!matches!(self.cart_prot, CartProt::None)` for fast M68k bus dispatch.
    has_cart_prot: bool,
    /// Active fix-layer bankswitching mode (`0` = unbanked, `1` = line-based, `2` = tile-group).
    fix_bank_type: u8,
    /// Mutable copy of cartridge `S`-ROM for protection devices that patch fix tiles at runtime.
    cart_s_ram: Vec<u8>,
    /// Dedicated composited framebuffer used when fix-layer banking is active.
    banked_fb: Vec<u8>,
    /// Active 68000 System BIOS ROM (`$C00000`).
    pub bios_rom: std::sync::Arc<[u8]>,
    /// Built-in SFIX 8×8 font ROM (128 KiB).
    pub sfix_rom: std::sync::Arc<[u8]>,
    /// Built-in SM1 Z80 sound ROM (128 KiB).
    pub sm1_rom: std::sync::Arc<[u8]>,
    /// True when a developer BIOS override (`forge-firmware`) is active.
    pub custom_bios: bool,
    /// True while `$000000..$00007F` maps BIOS vectors (`REG_SWPBIOS` vs `REG_SWPROM`).
    pub bios_vectors: bool,
    /// True while MVS SRAM writes are locked (`$3A000D` / `$3A001D`).
    pub sram_locked: bool,
    /// Memory card write lock latch 1 (`$3A0005` / `$3A0015`).
    pub card_lock1: bool,
    /// Memory card write lock latch 2 (`$3A0007` / `$3A0017`).
    pub card_lock2: bool,
    /// Memory card bank (`$380011`).
    pub card_bank: u8,
    /// Active banked P-ROM byte offset for `$200000–$2FFFFF`.
    pub p_bank_offset: usize,
    /// Z80 M1 ROM bank numbers (`[2K, 4K, 8K, 16K]` windows).
    pub z80_banks: [u8; 4],
    /// 68k -> Z80 command latch (`$320000` write / Z80 port `$00` read).
    pub sound_cmd: u8,
    /// Z80 -> 68k reply latch (Z80 port `$0C` write / `$320000` read).
    pub sound_reply: u8,
    /// Z80 NMI enable (`OUT ($08)` enables, `OUT ($18)` disables).
    pub z80_nmi_enabled: bool,
    /// Pending Z80 NMI edge latch.
    pub z80_nmi_pending: bool,
    /// Cold-boot IRQ3 pending flag (cleared by `REG_IRQACK` bit 0).
    pub cold_boot_irq: bool,
    /// Watchdog frame counter (resets 68k if un-kicked for >= 8 frames on carts).
    pub watchdog_frames: u8,
    /// Watchdog enabled flag (armed after first kick or cart boot).
    pub watchdog_armed: bool,
    /// Current controller inputs `[P1, P2]`.
    pub pads: [Pad; 2],
    /// Active 68000 cycles per scanline (`M68K_CYCLES_PER_LINE` = 768 on stock hardware).
    m68k_cycles_per_line: u64,
    /// Extra 68000 cycles added during VSync (`0` on stock hardware).
    m68k_extra_vblank_cycles: u64,
    /// Accumulated 68k cycles within the current frame.
    frame_m68k_start: u64,
    /// Next scanline boundary cycle (68k clock).
    next_line_cycle: u64,
    /// Fractional YM2610 -> 44,100 Hz audio phase accumulator.
    audio_phase: f64,
    /// Fractional 68k -> YM2610 sample remainder (in 68k cycles; 216 68k cycles = 1 FM sample).
    ym_cycle_rem: u64,
    /// Stereo interleaved `i16` audio samples produced for the current frame.
    audio_out: Vec<i16>,
    /// CDDA stereo mix gain in percent (`0..=200`, `100` = stock unity gain).
    cdda_volume: u16,
    /// Optional boundary-watcher tracking of bytes read from BIOS ROM (`forge-firmware`).
    record_bios_reads: bool,
    /// Addresses read from `$C00000..` during a watched BIOS call (for `forge-firmware`).
    bios_reads: Vec<u32>,
}

impl Default for Console {
    fn default() -> Self {
        Self::new()
    }
}

impl Console {
    /// Create a powered-on Neo Geo console with no media loaded.
    #[must_use]
    pub fn new() -> Self {
        let settings = Settings::default();
        let bios_rom: std::sync::Arc<[u8]> =
            build_mvs_aes_bios(settings.system == SystemMode::Mvs, settings.region as u8).into();
        Self {
            settings,
            m68k: M68kCpu::new(),
            z80: Z80Cpu::new(),
            lspc: Lspc2::new(),
            ym: Ym2610::new(),
            rtc: Upd4990a::new(),
            media: Media::None,
            work_ram: vec![0u8; 0x10000].into_boxed_slice().try_into().expect("64 KiB"),
            z80_ram: vec![0u8; 0x0800].into_boxed_slice().try_into().expect("2 KiB"),
            mvs_sram: vec![0u8; 0x10000].into_boxed_slice().try_into().expect("64 KiB"),
            memcard: vec![0u8; 0x0800].into_boxed_slice().try_into().expect("2 KiB"),
            pvc: PvcState::new(),
            cart_prot: CartProt::None,
            has_cart_prot: false,
            fix_bank_type: 0,
            cart_s_ram: Vec::new(),
            banked_fb: Vec::new(),
            bios_rom,
            sfix_rom: build_sfix().into(),
            sm1_rom: build_sm1().into(),
            custom_bios: false,
            bios_vectors: true,
            sram_locked: true,
            card_lock1: true,
            card_lock2: true,
            card_bank: 0,
            p_bank_offset: 0x10_0000,
            z80_banks: [0x1E, 0x0E, 0x06, 0x02],
            sound_cmd: 0,
            sound_reply: 0,
            z80_nmi_enabled: false,
            z80_nmi_pending: false,
            cold_boot_irq: false,
            watchdog_frames: 0,
            watchdog_armed: false,
            pads: [Pad::default(); 2],
            m68k_cycles_per_line: M68K_CYCLES_PER_LINE,
            m68k_extra_vblank_cycles: 0,
            frame_m68k_start: 0,
            next_line_cycle: M68K_CYCLES_PER_LINE,
            audio_phase: 0.0,
            ym_cycle_rem: 0,
            audio_out: Vec::with_capacity(2048),
            cdda_volume: 100,
            record_bios_reads: false,
            bios_reads: Vec::new(),
        }
    }

    /// True if a Neo Geo CD disc is currently loaded.
    #[inline(always)]
    pub const fn is_cd(&self) -> bool {
        matches!(self.media, Media::Cd(_))
    }

    /// True if currently operating in MVS arcade mode (cartridge + `SystemMode::Mvs`).
    #[inline(always)]
    pub const fn is_mvs(&self) -> bool {
        !self.is_cd() && matches!(self.settings.system, SystemMode::Mvs)
    }

    /// Return the active title's SHA-1 identifier (empty if no media loaded).
    pub fn title_id(&self) -> &str {
        match &self.media {
            Media::Cart(c) => &c.title_id,
            Media::Cd(cd) => &cd.title_id,
            Media::None => "",
        }
    }

    /// Load a Neo Geo cartridge from `.zip` or `.neo` bytes and reset the console.
    pub fn load_cartridge(&mut self, bytes: &[u8]) -> Result<(), String> {
        let cart = Cartridge::from_bytes(bytes)?;
        self.fix_bank_type = cart.fix_bank_type;
        self.banked_fb = if cart.fix_bank_type != 0 {
            vec![0u8; SCREEN_WIDTH * SCREEN_HEIGHT * 4]
        } else {
            Vec::new()
        };
        self.cart_s_ram = if matches!(cart.scheme, CartScheme::Boot(BootVariant::Kof10th)) {
            cart.s_rom.clone()
        } else {
            Vec::new()
        };
        self.cart_prot = CartProt::from_scheme(cart.scheme, &cart.side);
        self.has_cart_prot = !matches!(self.cart_prot, CartProt::None);
        self.media = Media::Cart(std::sync::Arc::new(cart));
        if !self.custom_bios {
            self.rebuild_builtin_bios();
        }
        self.reset();
        Ok(())
    }

    /// Load a Neo Geo CD disc (`forge_disc::Disc`) and reset the console.
    pub fn load_cd(&mut self, disc: Disc) -> Result<(), String> {
        let cd = CdHardware::new(disc)?;
        self.cart_prot = CartProt::None;
        self.has_cart_prot = false;
        self.fix_bank_type = 0;
        self.cart_s_ram.clear();
        self.banked_fb.clear();
        self.media = Media::Cd(Box::new(cd));
        if !self.custom_bios {
            self.rebuild_builtin_bios();
        }
        self.reset();
        Ok(())
    }

    /// Unload the active cartridge or disc.
    pub fn unload(&mut self) {
        self.cart_prot = CartProt::None;
        self.has_cart_prot = false;
        self.fix_bank_type = 0;
        self.cart_s_ram.clear();
        self.banked_fb.clear();
        self.media = Media::None;
        self.reset();
    }

    /// Update console settings. Changing `system` (MVS/AES) or `region` rebuilds
    /// the built-in BIOS image (when no developer BIOS override is active) and
    /// applies on reset.
    pub fn set_settings(&mut self, settings: Settings) {
        let need_bios =
            self.settings.system != settings.system || self.settings.region != settings.region;
        self.settings = settings;
        if need_bios && !self.custom_bios {
            self.rebuild_builtin_bios();
        }
    }

    /// Return the active hardware timing and sprite-limit overrides.
    #[inline(always)]
    pub const fn hardware_limits(&self) -> HardwareLimits {
        HardwareLimits {
            m68k_cycles_per_line: self.m68k_cycles_per_line,
            m68k_extra_vblank_cycles: self.m68k_extra_vblank_cycles,
            max_sprites_per_line: self.lspc.max_sprites_per_line(),
        }
    }

    /// Apply hardware timing and sprite-limit overrides live (takes effect on the
    /// next frame/scanline without reset; Z80, YM2610, and display refresh remain
    /// locked at stock hardware rates).
    pub fn set_hardware_limits(&mut self, limits: HardwareLimits) {
        self.m68k_cycles_per_line =
            limits.m68k_cycles_per_line.clamp(M68K_CYCLES_PER_LINE, M68K_CYCLES_PER_LINE * 8);
        self.m68k_extra_vblank_cycles =
            limits.m68k_extra_vblank_cycles.min(M68K_CYCLES_PER_FRAME * 8);
        self.lspc.set_max_sprites_per_line(limits.max_sprites_per_line.clamp(1, MAX_SPRITES));
    }

    /// Return the active CDDA audio mix volume percentage (`0..=200`, stock `100`).
    #[inline(always)]
    #[must_use]
    pub const fn cdda_volume(&self) -> u16 {
        self.cdda_volume
    }

    /// Set the CDDA stereo mix volume percentage (`0..=200`, stock `100`).
    ///
    /// At `100`, CDDA samples are mixed with zero scaling overhead.
    pub fn set_cdda_volume(&mut self, percent: u16) {
        self.cdda_volume = percent.min(200);
    }

    /// Cycle budget for the current LSPC2 scanline (includes any extra VBlank
    /// cycles on VSync scanline 0, while active scanlines stay at `m68k_cycles_per_line`).
    #[inline(always)]
    const fn cycles_for_scanline(&self, scanline: u16) -> u64 {
        if scanline == 0 {
            self.m68k_cycles_per_line + self.m68k_extra_vblank_cycles
        } else {
            self.m68k_cycles_per_line
        }
    }

    /// Rebuild our built-in BIOS ROM for the active media, system mode, and region.
    pub fn rebuild_builtin_bios(&mut self) {
        self.custom_bios = false;
        self.bios_rom = if self.is_cd() {
            build_cd_bios(self.settings.region as u8).into()
        } else {
            build_mvs_aes_bios(self.settings.system == SystemMode::Mvs, self.settings.region as u8)
                .into()
        };
    }

    /// Install a developer-supplied BIOS dump for boundary watching (`ngemu-dev --features firmware`).
    /// Byte-swaps the dump automatically if it is stored little-endian (standard MAME dump order).
    pub fn set_bios_override(&mut self, mut bytes: Vec<u8>) {
        // Real 68k BIOS vector 0 is initial SSP ($0010F300): check bytes 0..4 for byte swap.
        if bytes.len() >= 4 && bytes[0] == 0x10 && bytes[1] == 0x00 {
            for pair in bytes.as_chunks_mut::<2>().0 {
                pair.swap(0, 1);
            }
        }
        self.bios_rom = bytes.into();
        self.custom_bios = true;
    }

    /// Remove any developer BIOS override and restore the built-in BIOS.
    pub fn clear_bios_override(&mut self) {
        self.rebuild_builtin_bios();
    }

    /// Enable or disable recording of bytes read from BIOS ROM (for `forge-firmware`).
    pub fn set_record_bios_reads(&mut self, on: bool) {
        self.record_bios_reads = on;
        self.bios_reads.clear();
    }

    /// Take the BIOS ROM addresses read as data since the last clear.
    pub fn take_bios_reads(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.bios_reads)
    }

    /// Hardware reset (re-initializes CPUs, LSPC2, YM2610, transient RAM, and CD DRAM).
    pub fn reset(&mut self) {
        self.work_ram.fill(0);
        self.z80_ram.fill(0);
        self.pvc = PvcState::new();
        self.lspc.reset();
        self.ym.reset();
        self.bios_vectors = true;
        self.sram_locked = true;
        self.card_lock1 = true;
        self.card_lock2 = true;
        self.card_bank = 0;
        self.p_bank_offset = 0x10_0000;
        self.z80_banks = [0x1E, 0x0E, 0x06, 0x02];
        self.sound_cmd = 0;
        self.sound_reply = 0;
        self.z80_nmi_enabled = false;
        self.z80_nmi_pending = false;
        self.cold_boot_irq = false;
        self.watchdog_frames = 0;
        self.watchdog_armed = false;
        self.audio_phase = 0.0;
        self.ym_cycle_rem = 0;
        self.audio_out.clear();

        match &mut self.media {
            Media::Cd(cd) => cd.reset(),
            Media::Cart(cart) => {
                self.cart_prot = CartProt::from_scheme(cart.scheme, &cart.side);
                self.has_cart_prot = !matches!(self.cart_prot, CartProt::None);
                if matches!(cart.scheme, CartScheme::Boot(BootVariant::Kof10th)) {
                    self.cart_s_ram.clone_from(&cart.s_rom);
                } else {
                    self.cart_s_ram.clear();
                }
            }
            Media::None => {
                self.cart_prot = CartProt::None;
                self.has_cart_prot = false;
                self.cart_s_ram.clear();
            }
        }

        self.z80 = Z80Cpu::new();
        self.m68k = M68kCpu::new();
        let mut cpu = std::mem::take(&mut self.m68k);
        {
            let mut bus = M68kView { console: self };
            cpu.reset(&mut bus);
        }
        self.m68k = cpu;
        self.frame_m68k_start = self.m68k.cycles();
        self.next_line_cycle = self.frame_m68k_start + self.cycles_for_scanline(self.lspc.scanline);
    }

    /// Access the rendered `320 × 224 × 4` RGBA8888 framebuffer.
    #[inline(always)]
    pub fn framebuffer(&self) -> &[u8] {
        if self.fix_bank_type != 0 && !self.banked_fb.is_empty() {
            &self.banked_fb
        } else {
            self.lspc.framebuffer()
        }
    }

    /// Copy the rendered framebuffer as `320 × 224 × 3` RGB888 bytes (for `forge-sweep`).
    #[must_use]
    pub fn picture_rgb(&self) -> Vec<u8> {
        let rgba = self.framebuffer();
        let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[0..3]);
        }
        rgb
    }

    /// Access stereo interleaved `i16` audio samples produced during the last frame.
    #[inline(always)]
    pub fn audio_samples(&self) -> &[i16] {
        &self.audio_out
    }

    /// Borrow the active battery-backed save RAM slice for front-end persistence.
    #[must_use]
    pub fn battery(&self) -> Option<&[u8]> {
        match &self.media {
            Media::Cd(cd) => Some(&cd.backup_ram),
            Media::Cart(_) if self.is_mvs() => Some(&*self.mvs_sram),
            Media::Cart(_) => Some(&*self.memcard),
            Media::None => None,
        }
    }

    /// Serialize the full machine state into a deterministic savestate blob.
    pub fn save_state(&mut self) -> Vec<u8> {
        let mut io = StateIo::save();
        self.state(&mut io);
        io.into_bytes()
    }

    /// Restore the full machine state from a previously saved blob.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut io = StateIo::load(bytes.to_vec());
        self.state(&mut io);
        if let Some(err) = io.failed() {
            return Err(format!("invalid savestate: {err:?}"));
        }
        Ok(())
    }

    /// Short human-readable summary of the active system mode, region, and media.
    #[must_use]
    pub fn system_summary(&self) -> String {
        let region = match self.settings.region {
            Region::Japan => "Japan",
            Region::Usa => "USA",
            Region::Europe => "Europe",
        };
        match &self.media {
            Media::Cd(_) => match self.settings.cd_model {
                CdModel::Auto => format!("Neo Geo CD ({region})"),
                CdModel::FrontLoader => format!("Neo Geo CD Front Loader ({region})"),
                CdModel::TopLoader => format!("Neo Geo CD Top Loader ({region})"),
                CdModel::Cdz => format!("Neo Geo CDZ ({region})"),
            },
            Media::Cart(cart) => {
                let mode = match self.settings.system {
                    SystemMode::Mvs => "MVS",
                    SystemMode::Aes => "AES",
                };
                let board = match cart.board {
                    Board::Standard => "Standard",
                    Board::Pvc => "NEO-PVC",
                };
                format!("{mode} ({region}, {board})")
            }
            Media::None => format!("No media ({region})"),
        }
    }

    /// Short media/board label for lab notes (`"cart-standard"`, `"cart-pvc"`, `"cd"`).
    #[must_use]
    pub fn media_kind(&self) -> &'static str {
        match &self.media {
            Media::Cd(_) => "cd",
            Media::Cart(c) => match c.board {
                Board::Standard => "cart-standard",
                Board::Pvc => "cart-pvc",
            },
            Media::None => "none",
        }
    }

    /// Export persistent save data (MVS 64 KiB SRAM + 2 KiB card, AES 2 KiB card, or CD 8 KiB backup RAM).
    pub fn save_ram(&self) -> Vec<u8> {
        match &self.media {
            Media::Cd(cd) => cd.backup_ram.clone(),
            Media::Cart(_) if self.is_mvs() => {
                let mut out = Vec::with_capacity(self.mvs_sram.len() + self.memcard.len());
                out.extend_from_slice(&*self.mvs_sram);
                out.extend_from_slice(&*self.memcard);
                out
            }
            Media::Cart(_) => self.memcard.to_vec(),
            Media::None => Vec::new(),
        }
    }

    /// Import persistent save data.
    pub fn load_save_ram(&mut self, data: &[u8]) {
        let is_mvs = self.is_mvs();
        match &mut self.media {
            Media::Cd(cd) => {
                let n = data.len().min(cd.backup_ram.len());
                cd.backup_ram[..n].copy_from_slice(&data[..n]);
            }
            Media::Cart(_) if is_mvs => {
                let n1 = data.len().min(self.mvs_sram.len());
                self.mvs_sram[..n1].copy_from_slice(&data[..n1]);
                if data.len() > self.mvs_sram.len() {
                    let rest = &data[self.mvs_sram.len()..];
                    let n2 = rest.len().min(self.memcard.len());
                    self.memcard[..n2].copy_from_slice(&rest[..n2]);
                }
            }
            Media::Cart(_) => {
                let n = data.len().min(self.memcard.len());
                self.memcard[..n].copy_from_slice(&data[..n]);
            }
            Media::None => {}
        }
    }

    /// Begin a new frame with controller inputs `[P1, P2]` (returns target 68k cycle at frame end).
    pub fn begin_frame(&mut self, pads: [Pad; 2]) -> u64 {
        self.pads = pads;
        self.audio_out.clear();
        self.frame_m68k_start = self.m68k.cycles();
        self.next_line_cycle = self.frame_m68k_start + self.cycles_for_scanline(self.lspc.scanline);
        self.frame_m68k_start
            + self.m68k_cycles_per_line * SCANLINES_PER_FRAME as u64
            + self.m68k_extra_vblank_cycles
    }

    /// Step the MC68000 by one instruction, catching up scanlines, Z80, and audio
    /// whenever a scanline boundary is crossed. Returns the 68k cycles elapsed.
    pub fn step_m68k(&mut self, render_video: bool, render_audio: bool) -> u64 {
        // Intercept built-in BIOS TRAP #15 service calls only when our built-in BIOS is active
        // (never when a developer's own BIOS dump is loaded via `firmware` mode).
        if !self.custom_bios && (0x00C0_0000..0x00C8_0000).contains(&self.m68k.pc) {
            let op = self.peek_word_68k(self.m68k.pc);
            if op == 0x4E4F {
                self.m68k.pc = self.m68k.pc.wrapping_add(2);
                self.handle_builtin_bios_service();
                self.m68k.set_cycles(self.m68k.cycles() + 34);
                return 34;
            }
        }

        let mut cpu = std::mem::take(&mut self.m68k);
        let elapsed = {
            let mut bus = M68kView { console: self };
            cpu.step(&mut bus)
        };
        self.m68k = cpu;

        while self.m68k.cycles() >= self.next_line_cycle {
            self.finish_scanline(render_video, render_audio);
            self.next_line_cycle += self.cycles_for_scanline(self.lspc.scanline);
        }
        elapsed
    }

    /// Complete the current frame (update RTC and watchdog).
    pub fn end_frame(&mut self) {
        self.rtc.step_frame();
        if !self.is_cd() && self.watchdog_armed {
            self.watchdog_frames = self.watchdog_frames.saturating_add(1);
            if self.watchdog_frames >= 8 {
                // Hardware watchdog timeout resets the 68000 and P-ROM bank register.
                self.watchdog_frames = 0;
                self.bios_vectors = true;
                self.p_bank_offset = 0x10_0000;
                let mut cpu = std::mem::take(&mut self.m68k);
                {
                    let mut bus = M68kView { console: self };
                    cpu.reset(&mut bus);
                }
                self.m68k = cpu;
            }
        }
    }

    /// Run one full NTSC frame (264 scanlines).
    pub fn step_frame(&mut self, pads: [Pad; 2]) {
        self.step_frame_opts(pads, true, true);
    }

    /// Run one full frame with optional video/audio synthesis (for fast headless sweeps).
    pub fn step_frame_opts(&mut self, pads: [Pad; 2], render_video: bool, render_audio: bool) {
        let frame_end = self.begin_frame(pads);
        let custom_bios = self.custom_bios;
        let cart_arc = match &self.media {
            Media::Cart(c) => Some(Arc::clone(c)),
            _ => None,
        };

        while self.m68k.cycles() < frame_end {
            let line_end = self.next_line_cycle.min(frame_end);
            let mut cpu = std::mem::take(&mut self.m68k);
            while cpu.cycles() < line_end {
                if !custom_bios && (0x00C0_0000..0x00C8_0000).contains(&cpu.pc) {
                    let op = self.peek_word_68k(cpu.pc);
                    if op == 0x4E4F {
                        cpu.pc = cpu.pc.wrapping_add(2);
                        self.m68k = cpu;
                        self.handle_builtin_bios_service();
                        self.m68k.set_cycles(self.m68k.cycles() + 34);
                        cpu = std::mem::take(&mut self.m68k);
                        if cpu.cycles() >= frame_end {
                            break;
                        }
                        continue;
                    }
                    let mut bus = M68kView { console: self };
                    cpu.step(&mut bus);
                } else if let Some(ref cart) = cart_arc {
                    let mut bus = M68kCartView { console: self, cart };
                    cpu.run_while(&mut bus, line_end, |c| {
                        custom_bios || !(0x00C0_0000..0x00C8_0000).contains(&c.pc)
                    });
                } else {
                    let mut bus = M68kView { console: self };
                    cpu.run_while(&mut bus, line_end, |c| {
                        custom_bios || !(0x00C0_0000..0x00C8_0000).contains(&c.pc)
                    });
                }
            }
            self.m68k = cpu;

            while self.m68k.cycles() >= self.next_line_cycle {
                self.finish_scanline(render_video, render_audio);
                self.next_line_cycle += self.cycles_for_scanline(self.lspc.scanline);
            }
        }
        self.end_frame();
    }

    /// Advance LSPC2 by one scanline, run Z80 for 256 cycles, and synthesize YM2610 + CDDA audio.
    fn finish_scanline(&mut self, render_video: bool, render_audio: bool) {
        // 1. Run Z80 for one scanline (256 cycles at 4 MHz) if not held in reset.
        match &self.media {
            Media::Cd(cd) if cd.z80_reset => {}
            Media::Cd(_) => {
                let mut z80 = std::mem::take(&mut self.z80);
                let target = z80.cycles() + Z80_CYCLES_PER_LINE;
                {
                    let mut zbus = Z80View { console: self };
                    z80.run(&mut zbus, target);
                }
                self.z80 = z80;
            }
            Media::Cart(cart) => {
                let mut z80 = std::mem::take(&mut self.z80);
                let target = z80.cycles() + Z80_CYCLES_PER_LINE;
                let use_sm1 = self.lspc.use_bios_fix || cart.m_rom.is_empty();
                let cart_arc = if use_sm1 { None } else { Some(Arc::clone(cart)) };
                let sm1_arc = if use_sm1 { Some(Arc::clone(&self.sm1_rom)) } else { None };
                let rom: &[u8] = if let Some(ref c) = cart_arc {
                    &c.m_rom
                } else {
                    sm1_arc.as_deref().unwrap_or(&[])
                };
                {
                    let mut zbus = Z80CartView { console: self, rom };
                    z80.run(&mut zbus, target);
                }
                self.z80 = z80;
            }
            Media::None => {
                let mut z80 = std::mem::take(&mut self.z80);
                let target = z80.cycles() + Z80_CYCLES_PER_LINE;
                {
                    let mut zbus = Z80View { console: self };
                    z80.run(&mut zbus, target);
                }
                self.z80 = z80;
            }
        }

        // 2. Render LSPC2 scanline & advance scanline counter / VBlank / timer IRQs.
        let cur_line = self.lspc.scanline;
        if render_video {
            let use_bios_fix = self.lspc.use_bios_fix;
            match &self.media {
                Media::Cart(cart) => {
                    let s_rom_active: &[u8] =
                        if !self.cart_s_ram.is_empty() { &self.cart_s_ram } else { &cart.s_rom };
                    let use_banked_fix = self.fix_bank_type != 0
                        && !use_bios_fix
                        && s_rom_active.len() > 0x2_0000
                        && !self.banked_fb.is_empty();
                    if use_banked_fix {
                        let prev_fix = self.lspc.fix_enabled;
                        self.lspc.fix_enabled = false;
                        self.lspc.step_scanline_packed(&cart.c_tiles, s_rom_active);
                        self.lspc.fix_enabled = prev_fix;
                        if (FIRST_VISIBLE_SCANLINE..LAST_VISIBLE_SCANLINE).contains(&cur_line) {
                            let y = (cur_line - FIRST_VISIBLE_SCANLINE) as usize;
                            let row_start = y * SCREEN_WIDTH * 4;
                            let row_end = row_start + SCREEN_WIDTH * 4;
                            self.banked_fb[row_start..row_end]
                                .copy_from_slice(&self.lspc.framebuffer()[row_start..row_end]);
                            if prev_fix && self.lspc.video_enabled {
                                render_banked_fix_line(
                                    y,
                                    &mut self.banked_fb[row_start..row_end],
                                    &self.lspc.vram_low,
                                    s_rom_active,
                                    self.fix_bank_type,
                                    &self.lspc.palette_ram[usize::from(self.lspc.palette_bank & 1)],
                                    self.lspc.shadow,
                                );
                            }
                        }
                    } else {
                        let s_tiles: &[u8] = if use_bios_fix || s_rom_active.is_empty() {
                            &self.sfix_rom
                        } else {
                            s_rom_active
                        };
                        self.lspc.step_scanline_packed(&cart.c_tiles, s_tiles);
                        if self.fix_bank_type != 0
                            && !self.banked_fb.is_empty()
                            && (FIRST_VISIBLE_SCANLINE..LAST_VISIBLE_SCANLINE).contains(&cur_line)
                        {
                            let y = (cur_line - FIRST_VISIBLE_SCANLINE) as usize;
                            let row_start = y * SCREEN_WIDTH * 4;
                            let row_end = row_start + SCREEN_WIDTH * 4;
                            self.banked_fb[row_start..row_end]
                                .copy_from_slice(&self.lspc.framebuffer()[row_start..row_end]);
                        }
                    }
                }
                Media::Cd(cd) => {
                    let s_tiles: &[u8] =
                        if cd.fix_ram_nonempty { &cd.fix_ram } else { &self.sfix_rom };
                    self.lspc.step_scanline_packed(&cd.spr_tiles_packed, s_tiles);
                }
                Media::None => {
                    self.lspc.step_scanline(&[], &self.sfix_rom);
                }
            }
        } else {
            self.lspc.step_scanline(&[], &[]);
        }

        // Invalidate 68k IRQ cache whenever VBlank or timer IRQ became pending.
        if self.lspc.vblank_irq_pending || self.lspc.timer_irq_pending {
            self.m68k.invalidate_irq_cache();
        }

        // 3. Advance YM2610 (216 68k cycles per FM sample at 55,555.56 Hz) and resample to 44,100 Hz.
        self.ym_cycle_rem += M68K_CYCLES_PER_LINE;
        let fm_samples = (self.ym_cycle_rem / 216) as u32;
        self.ym_cycle_rem %= 216;

        if render_audio {
            const STEP_RATIO: f64 = (AUDIO_SAMPLE_RATE as f64) / NATIVE_SAMPLE_RATE;
            let mut ssg_clocks: u32 = 0;
            match &mut self.media {
                Media::Cart(cart) => {
                    let v_rom_a = &cart.v_rom_a;
                    let v_rom_b = &cart.v_rom_b;
                    for _ in 0..fm_samples {
                        self.audio_phase += STEP_RATIO;
                        ssg_clocks += 36;
                        if self.audio_phase >= 1.0 {
                            self.audio_phase -= 1.0;
                            let (yl, yr) =
                                self.ym.step_sample_opts(v_rom_a, v_rom_b, true, ssg_clocks);
                            ssg_clocks = 0;
                            self.audio_out.push(yl);
                            self.audio_out.push(yr);
                        } else {
                            let _ = self.ym.step_sample_opts(v_rom_a, v_rom_b, false, 0);
                        }
                    }
                }
                Media::Cd(cd) => {
                    for _ in 0..fm_samples {
                        self.audio_phase += STEP_RATIO;
                        ssg_clocks += 36;
                        if self.audio_phase >= 1.0 {
                            self.audio_phase -= 1.0;
                            let (yl, yr) =
                                self.ym.step_sample_opts(&cd.pcm_ram, &[], true, ssg_clocks);
                            ssg_clocks = 0;
                            let (mut cl, mut cr) = cd.next_cdda_sample();
                            if self.cdda_volume != 100 {
                                let vol = i32::from(self.cdda_volume);
                                cl = ((i32::from(cl) * vol) / 100).clamp(-32768, 32767) as i16;
                                cr = ((i32::from(cr) * vol) / 100).clamp(-32768, 32767) as i16;
                            }
                            let ml = (i32::from(yl) + i32::from(cl)).clamp(-32768, 32767) as i16;
                            let mr = (i32::from(yr) + i32::from(cr)).clamp(-32768, 32767) as i16;
                            self.audio_out.push(ml);
                            self.audio_out.push(mr);
                        } else {
                            let _ = self.ym.step_sample_opts(&cd.pcm_ram, &[], false, 0);
                        }
                    }
                }
                Media::None => {
                    for _ in 0..fm_samples {
                        self.audio_phase += STEP_RATIO;
                        ssg_clocks += 36;
                        if self.audio_phase >= 1.0 {
                            self.audio_phase -= 1.0;
                            let (yl, yr) = self.ym.step_sample_opts(&[], &[], true, ssg_clocks);
                            ssg_clocks = 0;
                            self.audio_out.push(yl);
                            self.audio_out.push(yr);
                        } else {
                            let _ = self.ym.step_sample_opts(&[], &[], false, 0);
                        }
                    }
                }
            }
            if ssg_clocks > 0 {
                self.ym.ssg.clock_many(ssg_clocks);
            }
        } else {
            self.ym.step_timers_only(fm_samples);
        }
    }

    /// Built-in BIOS service handler (`TRAP #15` inside our MVS/AES/CD BIOSes).
    fn handle_builtin_bios_service(&mut self) {
        let code = self.m68k.d[7] as u16;
        match code {
            cd_svc::MESS_OUT => self.execute_mess_out(),
            cd_svc::READ_CALENDAR => {
                let cal = self.rtc.bcd_calendar();
                for (i, &b) in cal.iter().enumerate() {
                    self.poke_byte_68k(0x0010_FDD2 + i as u32, b);
                }
            }
            cd_svc::CARD_OP => self.execute_card_op(),
            cd_svc::APPLY_SOFT_DIPS => self.apply_soft_dip_overrides(),
            cd_svc::BOOT_IPL => {
                if let Media::Cd(cd) = &mut self.media {
                    let _ = cd.load_ipl();
                    cd.z80_reset = false;
                }
                self.z80 = Z80Cpu::new();
            }
            cd_svc::LOAD_FILE | cd_svc::LOAD_FILE_X => {
                // A0 points to a file list in 68k memory:
                // Each entry is: null-terminated filename (or 12-byte padded name),
                // or Neo Geo CD LOADFILE table: 12-byte filename, u8 bank, u8 pad, u32 offset (or 0-terminated).
                let ptr = self.m68k.a(0);
                let entries = self.read_cd_file_list(ptr);
                if let Media::Cd(cd) = &mut self.media {
                    for (name, bank, off) in entries {
                        let _ = cd.load_named_file(&name, bank, off);
                    }
                }
            }
            cd_svc::CDDA_CMD => {
                let cmd = self.m68k.d[0] as u16;
                if let Media::Cd(cd) = &mut self.media {
                    cd.cdda_command(cmd);
                }
                self.poke_byte_68k(0x0010_F6D9, 1);
            }
            cd_svc::VIDEO_EN => {
                let flags = self.m68k.d[0] as u8;
                self.lspc.video_enabled = (flags & 0x01) != 0 || flags == 0;
                self.lspc.sprites_enabled = true;
                self.lspc.fix_enabled = true;
            }
            cd_svc::UPLOAD => {
                // Neo Geo CD BIOSF_UPLOAD parameters (wiki.neogeodev.org "BIOS RAM locations"):
                //   $10FEDA BIOS_UPZONE (0=PRG, 1=FIX, 2=SPR, 3=Z80, 4=PCM, 5=PAT, 7=OBJ)
                //   $10FEDB BIOS_UPBANK (bank number)
                //   $10FEF4 BIOS_UPDEST (destination offset)
                //   $10FEF8 BIOS_UPSRC  (source 68k address)
                //   $10FEFC BIOS_UPSIZE (byte length)
                let zone = self.peek_byte_68k(0x10_FEDA);
                let bank = self.peek_byte_68k(0x10_FEDB);
                let dst = self.peek_long_68k(0x10_FEF4);
                let src = self.peek_long_68k(0x10_FEF8);
                let len = self.peek_long_68k(0x10_FEFC).min(0x40_0000);
                let mut data = vec![0u8; len as usize];
                for (i, slot) in data.iter_mut().enumerate() {
                    *slot = self.peek_byte_68k(src.wrapping_add(i as u32));
                }
                if let Media::Cd(cd) = &mut self.media {
                    let off = dst as usize;
                    // Low nibble selects DRAM zone (0=PRG, 1=FIX, 2=SPR, 3=Z80, 4=PCM,
                    // 5=PAT, 7=OBJ/SPR, 8=A** PRG); upper flag bits (e.g. $13 for Z80
                    // live upload in Windjammers) select alternate transfer flags.
                    match zone & 0x0F {
                        0 | 8 => {
                            let end = (off + data.len()).min(cd.prg_ram.len());
                            if off < end {
                                cd.prg_ram[off..end].copy_from_slice(&data[..end - off]);
                            }
                        }
                        1 => {
                            let end = (off + data.len()).min(cd.fix_ram.len());
                            if off < end {
                                let slice = &data[..end - off];
                                cd.fix_ram[off..end].copy_from_slice(slice);
                                if !cd.fix_ram_nonempty && slice.iter().any(|&b| b != 0) {
                                    cd.fix_ram_nonempty = true;
                                }
                            }
                        }
                        2 => cd.write_spr_bytes(bank, dst, &data),
                        7 => {
                            let decompressed = crate::cd::decompress_obj(&data);
                            cd.write_spr_bytes(bank, dst, &decompressed);
                        }
                        3 => {
                            let end = (off + data.len()).min(cd.z80_ram.len());
                            if off < end {
                                cd.z80_ram[off..end].copy_from_slice(&data[..end - off]);
                            }
                        }
                        4 => {
                            let base = usize::from(bank & 1) * 0x8_0000 + off;
                            let end = (base + data.len()).min(cd.pcm_ram.len());
                            if base < end {
                                cd.pcm_ram[base..end].copy_from_slice(&data[..end - base]);
                            }
                        }
                        5 => cd.apply_pat(&data, bank, dst),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// Write a 32-bit big-endian longword directly to 68k work RAM / CD PRG RAM.
    fn poke_byte_68k(&mut self, addr: u32, val: u8) {
        let dst = addr & 0x00FF_FFFF;
        match &mut self.media {
            Media::Cd(cd) if dst < 0x20_0000 => cd.prg_ram[dst as usize] = val,
            _ if (0x10_0000..0x20_0000).contains(&dst) => {
                self.work_ram[(dst as usize) & 0xFFFF] = val;
            }
            _ => {}
        }
    }

    fn poke_long_68k(&mut self, addr: u32, val: u32) {
        let a = addr & 0x00FF_FFFF;
        let bytes = val.to_be_bytes();
        for (i, b) in bytes.into_iter().enumerate() {
            self.poke_byte_68k(a.wrapping_add(i as u32), b);
        }
    }

    /// Execute Neo Geo BIOS `CARD` (`$C00468`) command in `BIOS_CARD_COMMAND`
    /// (`$10FDC4`), writing status to `BIOS_CARD_ANSWER` (`$10FDC6`).
    ///
    /// Source: `wiki.neogeodev.org/index.php/CARD` and boundary watching via
    /// `ngemu-dev --features firmware compare` on 2020bb and 3countb.
    fn execute_card_op(&mut self) {
        const BIOS_CARD_COMMAND: u32 = 0x0010_FDC4;
        const BIOS_CARD_ANSWER: u32 = 0x0010_FDC6;
        const BIOS_CARD_START: u32 = 0x0010_FDC8;
        const BIOS_CARD_SIZE: u32 = 0x0010_FDCC;
        const BIOS_CARD_FCB: u32 = 0x0010_FDCE;
        const BIOS_CARD_SUB: u32 = 0x0010_FDD0;

        let cmd = self.peek_byte_68k(BIOS_CARD_COMMAND);
        if !self.is_cd() && !self.settings.memcard_inserted {
            self.poke_byte_68k(BIOS_CARD_ANSWER, 0x80); // Card not inserted
            return;
        }
        let formatted = &self.memcard[0..7] == b"NEO-GEO";
        let answer: u8 = match cmd {
            // 0: Format memory card
            0 => {
                self.memcard.fill(0);
                self.memcard[0..7].copy_from_slice(b"NEO-GEO");
                self.memcard[7] = 0x10; // Format version
                0x00
            }
            // 1..=7 require a formatted card; return $81 (not formatted) otherwise.
            _ if !formatted => 0x81,
            // 1: Data search (check if FCB + sub exists in directory at $0040..$01FF)
            1 => {
                let fcb = self.peek_word_68k(BIOS_CARD_FCB);
                let sub = self.peek_byte_68k(BIOS_CARD_SUB);
                if self.find_memcard_slot(fcb, sub).is_some() { 0x00 } else { 0x82 }
            }
            // 2: Load data from card slot into BIOS_CARD_START
            2 => {
                let fcb = self.peek_word_68k(BIOS_CARD_FCB);
                let sub = self.peek_byte_68k(BIOS_CARD_SUB);
                let dst = self.peek_long_68k(BIOS_CARD_START) & 0x00FF_FFFF;
                let size = usize::from(self.peek_word_68k(BIOS_CARD_SIZE)).min(64);
                if let Some(slot) = self.find_memcard_slot(fcb, sub) {
                    let base = 0x0100 + slot * 64;
                    for i in 0..size {
                        let b = self.memcard[base + i];
                        self.poke_byte_68k(dst.wrapping_add(i as u32), b);
                    }
                    0x00
                } else {
                    0x82
                }
            }
            // 3: Save data from BIOS_CARD_START to card slot
            3 => {
                let fcb = self.peek_word_68k(BIOS_CARD_FCB);
                let sub = self.peek_byte_68k(BIOS_CARD_SUB);
                let src = self.peek_long_68k(BIOS_CARD_START) & 0x00FF_FFFF;
                let size = usize::from(self.peek_word_68k(BIOS_CARD_SIZE)).min(64);
                let slot =
                    self.find_memcard_slot(fcb, sub).or_else(|| self.find_free_memcard_slot());
                if let Some(slot) = slot {
                    let dir = 0x0040 + slot * 4;
                    let [hi, lo] = fcb.to_be_bytes();
                    self.memcard[dir] = hi;
                    self.memcard[dir + 1] = lo;
                    self.memcard[dir + 2] = sub;
                    self.memcard[dir + 3] = 1;
                    let base = 0x0100 + slot * 64;
                    for i in 0..size {
                        self.memcard[base + i] = self.peek_byte_68k(src.wrapping_add(i as u32));
                    }
                    0x00
                } else {
                    0x84 // Full
                }
            }
            // 4: Delete data
            4 => {
                let fcb = self.peek_word_68k(BIOS_CARD_FCB);
                let sub = self.peek_byte_68k(BIOS_CARD_SUB);
                if let Some(slot) = self.find_memcard_slot(fcb, sub) {
                    let dir = 0x0040 + slot * 4;
                    self.memcard[dir..dir + 4].fill(0);
                    0x00
                } else {
                    0x82
                }
            }
            // 5..=7: Title / user name operations
            5..=7 => 0x00,
            _ => 0x80,
        };
        self.poke_byte_68k(BIOS_CARD_ANSWER, answer);
    }

    fn find_memcard_slot(&self, fcb: u16, sub: u8) -> Option<usize> {
        for slot in 0..28usize {
            let dir = 0x0040 + slot * 4;
            if self.memcard[dir + 3] != 0
                && u16::from_be_bytes([self.memcard[dir], self.memcard[dir + 1]]) == fcb
                && self.memcard[dir + 2] == sub
            {
                return Some(slot);
            }
        }
        None
    }

    fn find_free_memcard_slot(&self) -> Option<usize> {
        (0..28usize).find(|&slot| self.memcard[0x0040 + slot * 4 + 3] == 0)
    }

    /// Apply configured built-in BIOS soft DIP overrides (`difficulty` and `blood_violence`) to
    /// `$10FD8A..$10FD93` by parsing the cartridge's documented 12-byte ASCII Soft DIP menu table.
    ///
    /// Strict zero-cost no-op when both settings are at their defaults.
    pub(crate) fn apply_soft_dip_overrides(&mut self) {
        if self.settings.difficulty == Difficulty::Default
            && self.settings.blood_violence == BloodViolence::Default
        {
            return;
        }
        let dip_ptr_addr: u32 = match self.settings.region {
            Region::Japan => 0x0000_0116,
            Region::Usa => 0x0000_011A,
            Region::Europe => 0x0000_011E,
        };
        let dip_ptr = self.peek_long_68k(dip_ptr_addr) & 0x00FF_FFFF;
        if dip_ptr == 0 || dip_ptr >= 0x0020_0000 {
            return;
        }

        let mut str_ptr = dip_ptr.wrapping_add(32);
        for slot in 0..10u32 {
            let raw = self.peek_byte_68k(dip_ptr.wrapping_add(22 + slot));
            let count = usize::from(raw & 0x0F);
            if count == 0 {
                continue;
            }
            let option_label = self.read_ascii_12(str_ptr);
            str_ptr = str_ptr.wrapping_add(12);
            let mut choices = Vec::with_capacity(count);
            for _ in 0..count {
                choices.push(self.read_ascii_12(str_ptr));
                str_ptr = str_ptr.wrapping_add(12);
            }

            if let Some(level) = self.settings.difficulty.level_index()
                && (option_label.contains("DIFFICULT") || option_label.contains("LEVEL"))
            {
                let digit = char::from(b'1' + (level as u8));
                let chosen = choices
                    .iter()
                    .position(|c| c.contains(digit))
                    .unwrap_or_else(|| level.min(count - 1));
                self.poke_byte_68k(0x0010_FD8A + slot, chosen as u8);
                continue;
            }

            if self.settings.blood_violence != BloodViolence::Default
                && (option_label.contains("BLOOD")
                    || option_label.contains("VIOLENC")
                    || option_label.contains("GORE"))
            {
                let chosen = match self.settings.blood_violence {
                    BloodViolence::On => choices
                        .iter()
                        .position(|c| {
                            let t = c.trim();
                            t == "ON"
                                || t == "YES"
                                || t == "RED"
                                || t == "HIGH"
                                || t.contains("WITH ")
                                || t == "WITH"
                        })
                        .unwrap_or(0),
                    BloodViolence::Off => choices
                        .iter()
                        .position(|c| {
                            let t = c.trim();
                            t == "OFF"
                                || t == "NO"
                                || t == "WHITE"
                                || t == "MILD"
                                || t.contains("WITHOUT")
                        })
                        .unwrap_or_else(|| (count - 1).min(1)),
                    BloodViolence::Default => continue,
                };
                self.poke_byte_68k(0x0010_FD8A + slot, chosen as u8);
            }
        }
    }

    fn read_ascii_12(&self, addr: u32) -> String {
        let mut s = String::with_capacity(12);
        for i in 0..12u32 {
            let b = self.peek_byte_68k(addr.wrapping_add(i));
            if (0x20..0x7F).contains(&b) {
                s.push((b as char).to_ascii_uppercase());
            } else {
                s.push(' ');
            }
        }
        s
    }

    /// Execute the Neo Geo BIOS `MESS_OUT` (`$C004CE`) VRAM command queue from
    /// `BIOS_MESS_BUFFER` (`$10FF00`) up to `BIOS_MESS_POINT` (`$10FDBE`).
    ///
    /// Implements Commands `$00` through `$0D` per `wiki.neogeodev.org/index.php/MESS_OUT`.
    pub(crate) fn execute_mess_out(&mut self) {
        const BIOS_MESS_POINT: u32 = 0x0010_FDBE;
        const BIOS_MESS_BUSY: u32 = 0x0010_FDC2;
        const BIOS_MESS_BUFFER: u32 = 0x0010_FF00;

        if self.peek_byte_68k(BIOS_MESS_BUSY) != 0 {
            return;
        }
        let end_ptr = self.peek_long_68k(BIOS_MESS_POINT);
        if !(BIOS_MESS_BUFFER..=0x0011_0000).contains(&end_ptr) {
            self.poke_long_68k(BIOS_MESS_POINT, BIOS_MESS_BUFFER);
            return;
        }
        if end_ptr == BIOS_MESS_BUFFER {
            return;
        }

        let mut buf_ptr = BIOS_MESS_BUFFER;
        let mut guard = 0usize;
        while buf_ptr + 4 <= end_ptr && guard < 256 {
            guard += 1;
            let entry = self.peek_long_68k(buf_ptr);
            buf_ptr = buf_ptr.wrapping_add(4);
            if entry == 0 {
                // Direct inline commands in BIOS_MESS_BUFFER starting right after the null long.
                self.run_mess_list(&mut buf_ptr, end_ptr);
            } else {
                let mut list_ptr = entry & 0x00FF_FFFF;
                self.run_mess_list(&mut list_ptr, 0x0100_0000);
            }
        }

        self.poke_long_68k(BIOS_MESS_POINT, BIOS_MESS_BUFFER);
    }

    /// Execute one `MESS_OUT` command list starting at `*pc` until Command `$0000`.
    fn run_mess_list(&mut self, pc: &mut u32, limit: u32) {
        let mut is_word = false;
        let mut has_len = false;
        let mut upper_byte: u8 = 0;
        let mut end_or_len: u16 = 0x00FF;
        let mut vram_addr: u16 = 0x7000;
        let mut data_ptr: u32 = 0;
        let mut call_stack: Vec<u32> = Vec::new();
        let mut ops = 0usize;

        while *pc + 2 <= limit && ops < 4096 {
            ops += 1;
            let cmd = self.peek_word_68k(*pc);
            *pc = pc.wrapping_add(2);
            let hi = (cmd >> 8) as u8;
            let op = (cmd & 0x0F) as u8;

            match op {
                // Command 0: End of command list
                0x0 => break,
                // Command 1: Set data format (bit 9 = words, bit 8 = defined length)
                0x1 => {
                    is_word = (cmd & 0x0200) != 0;
                    has_len = (cmd & 0x0100) != 0;
                    let param = self.peek_word_68k(*pc);
                    *pc = pc.wrapping_add(2);
                    if is_word {
                        end_or_len = param;
                    } else {
                        upper_byte = (param >> 8) as u8;
                        end_or_len = param & 0x00FF;
                    }
                }
                // Command 2: Set VRAM auto-increment (sign-extended 8-bit hi byte)
                0x2 => {
                    let inc = i16::from(hi as i8) as u16;
                    self.lspc.write_register(0x3C_0004, inc);
                }
                // Command 3: Set VRAM address
                0x3 => {
                    vram_addr = self.peek_word_68k(*pc);
                    *pc = pc.wrapping_add(2);
                    self.lspc.write_register(0x3C_0000, vram_addr);
                }
                // Command 4: Set data address and output
                0x4 => {
                    data_ptr = self.peek_long_68k(*pc) & 0x00FF_FFFF;
                    *pc = pc.wrapping_add(4);
                    self.mess_emit_stream(&mut data_ptr, is_word, has_len, upper_byte, end_or_len);
                }
                // Command 5: Add to current VRAM address
                0x5 => {
                    let delta = self.peek_word_68k(*pc);
                    *pc = pc.wrapping_add(2);
                    vram_addr = vram_addr.wrapping_add(delta);
                    self.lspc.write_register(0x3C_0000, vram_addr);
                }
                // Command 6: Resume data output from current data_ptr
                0x6 => {
                    self.mess_emit_stream(&mut data_ptr, is_word, has_len, upper_byte, end_or_len);
                }
                // Command 7: Inline output data right in the command stream
                0x7 => {
                    self.mess_emit_stream(pc, is_word, has_len, upper_byte, end_or_len);
                    if *pc & 1 != 0 {
                        *pc = pc.wrapping_add(1);
                    }
                }
                // Command 8 / 9: Write 8x16 text (top tile at vram_addr, bottom at vram_addr+1, mod=$20)
                0x8 | 0x9 => {
                    self.lspc.write_register(0x3C_0004, 0x0020);
                    let top_hi = u16::from(hi) << 8;
                    let bot_hi = u16::from((hi & 0xF0) | ((hi.wrapping_add(1)) & 0x0F)) << 8;
                    let mut col_addr = vram_addr;
                    for _ in 0..256 {
                        let b = self.peek_byte_68k(*pc);
                        *pc = pc.wrapping_add(1);
                        if b == 0xFF {
                            break;
                        }
                        self.lspc.write_register(0x3C_0000, col_addr);
                        self.lspc.write_register(0x3C_0002, top_hi | u16::from(b));
                        self.lspc.write_register(0x3C_0000, col_addr.wrapping_add(1));
                        self.lspc.write_register(0x3C_0002, bot_hi | u16::from(b));
                        col_addr = col_addr.wrapping_add(0x0020);
                    }
                    if *pc & 1 != 0 {
                        *pc = pc.wrapping_add(1);
                    }
                }
                // Command A: Call sub-list
                0xA => {
                    let sub = self.peek_long_68k(*pc) & 0x00FF_FFFF;
                    *pc = pc.wrapping_add(4);
                    if call_stack.len() < 8 {
                        call_stack.push(*pc);
                        *pc = sub;
                    }
                }
                // Command B: Return from sub-list
                0xB => {
                    if let Some(ret) = call_stack.pop() {
                        *pc = ret;
                    } else {
                        break;
                    }
                }
                // Command C: Repeat word `hi` times
                0xC => {
                    let word = self.peek_word_68k(*pc);
                    *pc = pc.wrapping_add(2);
                    for _ in 0..usize::from(hi) {
                        self.lspc.write_register(0x3C_0002, word);
                    }
                }
                // Command D: Repeat and increment word `hi` times
                0xD => {
                    let mut word = self.peek_word_68k(*pc);
                    *pc = pc.wrapping_add(2);
                    for _ in 0..usize::from(hi) {
                        self.lspc.write_register(0x3C_0002, word);
                        word = (word & 0xFF00) | (word.wrapping_add(1) & 0x00FF);
                    }
                }
                _ => break,
            }
        }
    }

    /// Emit byte or word data for `MESS_OUT` Commands 4, 6, and 7.
    fn mess_emit_stream(
        &mut self,
        src: &mut u32,
        is_word: bool,
        has_len: bool,
        upper_byte: u8,
        end_or_len: u16,
    ) {
        let max_items = if has_len { usize::from(end_or_len) } else { 1024 };
        for _ in 0..max_items {
            if is_word {
                let w = self.peek_word_68k(*src);
                *src = src.wrapping_add(2);
                if !has_len && w == end_or_len {
                    break;
                }
                self.lspc.write_register(0x3C_0002, w);
            } else {
                let b = self.peek_byte_68k(*src);
                *src = src.wrapping_add(1);
                if !has_len && u16::from(b) == end_or_len {
                    break;
                }
                let w = (u16::from(upper_byte) << 8) | u16::from(b);
                self.lspc.write_register(0x3C_0002, w);
            }
        }
    }

    /// Parse a Neo Geo CD `BIOSF_LOADFILE` entry list starting at `addr`.
    ///
    /// Each entry is: null-terminated 8.3 filename, immediately followed by a
    /// 1-byte bank number, then an optional 1-byte pad to align to an even
    /// address, then a big-endian 32-bit destination offset. Terminated by a
    /// `0x00` or `0xFF` first byte.
    fn read_cd_file_list(&self, mut addr: u32) -> Vec<(String, u8, u32)> {
        let mut out = Vec::new();
        for _ in 0..64 {
            let first = self.peek_byte_68k(addr);
            if first == 0 || first == 0xFF {
                break;
            }
            let mut name = String::new();
            let mut p = addr;
            for _ in 0..16 {
                let b = self.peek_byte_68k(p);
                p += 1;
                if b == 0 {
                    break;
                }
                if b.is_ascii_graphic() {
                    name.push(b as char);
                }
            }
            // Bank byte immediately follows the NUL terminator, THEN align to
            // an even address before reading the big-endian 32-bit offset.
            let bank = self.peek_byte_68k(p);
            p += 1;
            if p & 1 != 0 {
                p += 1;
            }
            let offset = self.peek_long_68k(p);
            if !name.is_empty() {
                out.push((name, bank, offset));
            }
            addr = p + 4;
        }
        out
    }

    fn read_cart_prot_bank_word(&mut self, a: u32) -> Option<u16> {
        let p_bank = self.p_bank_offset;
        let work_ram = &self.work_ram;
        let cart = match &self.media {
            Media::Cart(c) => Arc::clone(c),
            _ => return None,
        };
        let read_byte = |addr: u32| -> u8 {
            let addr = addr & 0x00FF_FFFF;
            if addr < 0x10_0000 {
                cart.read_p_fixed_byte(addr)
            } else if addr < 0x20_0000 {
                work_ram[(addr as usize) & 0xFFFF]
            } else {
                cart.read_p_bank_byte(p_bank, addr & 0xF_FFFF)
            }
        };
        let read_word = |addr: u32| -> u16 {
            let addr = addr & 0x00FF_FFFE;
            if addr < 0x10_0000 {
                cart.read_p_fixed_word(addr)
            } else if addr < 0x20_0000 {
                let o = (addr as usize) & 0xFFFE;
                u16::from_be_bytes([work_ram[o], work_ram[o + 1]])
            } else {
                cart.read_p_bank_word(p_bank, addr & 0xF_FFFE)
            }
        };
        self.cart_prot.read_bank_word(a, read_byte, read_word)
    }

    fn write_cart_bank_word(&mut self, a: u32, word: u16, mask: u16, fallback_byte: u8) {
        let new_bank = self.cart_prot.write_word(a, word, mask, &mut self.cart_s_ram);
        if let Some(off) = new_bank {
            self.p_bank_offset = off as usize;
        } else if !self.cart_prot.uses_custom_banking()
            && a >= 0x2FFFF0
            && let Media::Cart(cart) = &self.media
        {
            let extra_banks = cart.p_rom.len().saturating_sub(0x10_0000) / 0x10_0000;
            if extra_banks > 0 {
                let idx = usize::from(fallback_byte) % extra_banks;
                self.p_bank_offset = (idx + 1) * 0x10_0000;
            }
        }
    }

    /// Side-effect-free byte peek in 68000 address space (used by debugger / CD BIOS loader).
    pub fn peek_byte_68k(&self, addr: u32) -> u8 {
        let a = addr & 0x00FF_FFFF;
        match a {
            0x000000..=0x00007F if self.bios_vectors => self.read_bios_byte_raw(a),
            0x000000..=0x1FFFFF => match &self.media {
                Media::Cd(cd) => cd.prg_ram[a as usize],
                Media::Cart(cart) if a < 0x10_0000 => cart.read_p_fixed_byte(a),
                _ => self.work_ram[(a as usize) & 0xFFFF],
            },
            0x200000..=0x2FFFFF => match &self.media {
                Media::Cart(cart) => {
                    if cart.board == Board::Pvc && a >= 0x2FE000 {
                        self.pvc.read_byte((a & 0x1FFF) as usize)
                    } else {
                        cart.read_p_bank_byte(self.p_bank_offset, a & 0xF_FFFF)
                    }
                }
                _ => 0xFF,
            },
            0x400000..=0x7FFFFF => {
                let w = self.lspc.read_palette(((a >> 1) & 0x0FFF) as usize);
                if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
            }
            0x800000..=0xBFFFFF => match &self.media {
                Media::Cd(cd) => cd.backup_ram[((a >> 1) as usize) & 0x1FFF],
                _ => self.memcard[((a >> 1) as usize) & 0x07FF],
            },
            0xC00000..=0xCFFFFF => self.read_bios_byte_raw(a - 0xC00000),
            0xD00000..=0xDFFFFF if self.is_mvs() => self.mvs_sram[(a as usize) & 0xFFFF],
            _ => 0xFF,
        }
    }

    /// Side-effect-free big-endian word peek in 68000 address space.
    pub fn peek_word_68k(&self, addr: u32) -> u16 {
        let hi = self.peek_byte_68k(addr);
        let lo = self.peek_byte_68k(addr.wrapping_add(1));
        u16::from_be_bytes([hi, lo])
    }

    /// Side-effect-free big-endian long peek in 68000 address space.
    pub fn peek_long_68k(&self, addr: u32) -> u32 {
        let hi = self.peek_word_68k(addr);
        let lo = self.peek_word_68k(addr.wrapping_add(2));
        (u32::from(hi) << 16) | u32::from(lo)
    }

    #[inline(always)]
    fn read_bios_byte_raw(&self, off: u32) -> u8 {
        if self.bios_rom.is_empty() {
            return 0xFF;
        }
        self.bios_rom[(off as usize) % self.bios_rom.len()]
    }

    #[inline(always)]
    fn read_bios_byte(&mut self, off: u32) -> u8 {
        let b = self.read_bios_byte_raw(off);
        if self.record_bios_reads {
            self.bios_reads.push(0x00C0_0000 + off);
        }
        b
    }

    #[inline(always)]
    fn read_bios_word(&mut self, off: u32) -> u16 {
        let hi = self.read_bios_byte(off);
        let lo = self.read_bios_byte(off.wrapping_add(1));
        u16::from_be_bytes([hi, lo])
    }

    fn read_status_a(&self) -> u8 {
        let mut v = 0x3Fu8; // Active-low coins/service default high (not pressed)
        if self.is_mvs() {
            if self.pads[0].coin() {
                v &= !0x01;
            }
            if self.pads[1].coin() {
                v &= !0x02;
            }
            if self.pads[0].service() || self.pads[1].service() {
                v &= !0x04;
            }
            if self.rtc.data_out {
                v |= 0x80;
            }
            if self.rtc.tp {
                v |= 0x40;
            }
        }
        v
    }

    fn read_status_b(&self) -> u8 {
        // Bit 7: 1 = MVS, 0 = AES/CD.
        // Bits 5..4: 00 = memory card inserted (11 = removed).
        // Bits 3..0: P2 Select, P2 Start, P1 Select, P1 Start (active-low).
        let mut v: u8 = if self.is_mvs() { 0x8F } else { 0x0F };
        if !self.is_cd() && !self.settings.memcard_inserted {
            v |= 0x30;
        }
        if self.pads[0].start() {
            v &= !0x01;
        }
        if self.pads[0].select() {
            v &= !0x02;
        }
        if self.pads[1].start() {
            v &= !0x04;
        }
        if self.pads[1].select() {
            v &= !0x08;
        }
        v
    }

    fn write_system_latch(&mut self, addr: u32) {
        // 74HC259 addressable latch at $3A0000..$3A001F (bits A4..A1 select action).
        match addr & 0x1E {
            0x00 => self.lspc.shadow = false,       // $3A0001 REG_NOSHADOW
            0x10 => self.lspc.shadow = true,        // $3A0011 REG_SHADOW
            0x02 => self.bios_vectors = true,       // $3A0003 REG_SWPBIOS
            0x12 => self.bios_vectors = false,      // $3A0013 REG_SWPROM
            0x04 => self.card_lock1 = false,        // $3A0005 REG_CRDUNLOCK1
            0x14 => self.card_lock1 = true,         // $3A0015 REG_CRDLOCK1
            0x06 => self.card_lock2 = true,         // $3A0007 REG_CRDLOCK2
            0x16 => self.card_lock2 = false,        // $3A0017 REG_CRDUNLOCK2
            0x0A => self.lspc.use_bios_fix = true,  // $3A000B REG_BRDFIX
            0x1A => self.lspc.use_bios_fix = false, // $3A001B REG_CRTFIX
            0x0C => self.sram_locked = true,        // $3A000D REG_SRAMLOCK
            0x1C => self.sram_locked = false,       // $3A001D REG_SRAMUNLOCK
            0x0E => self.lspc.palette_bank = 1,     // $3A000F REG_PALBANK1
            0x1E => self.lspc.palette_bank = 0,     // $3A001F REG_PALBANK0
            _ => {}
        }
    }

    fn read_cd_reg_word(&self, addr: u32) -> u16 {
        let Media::Cd(cd) = &self.media else {
            return 0xFFFF;
        };
        match addr & 0x1FE {
            0x004 => cd.irq_mask,
            0x00E => cd.irq_pending,
            0x060 => cd.dma_mode,
            0x100 => u16::from(cd.cdc_reg),
            0x102 => u16::from(cd.cdc_regs[usize::from(cd.cdc_reg & 0xF)]),
            0x104 => u16::from(cd.upload_zone),
            0x110 => u16::from(!self.lspc.sprites_enabled),
            0x114 => u16::from(!self.lspc.fix_enabled),
            0x118 => u16::from(self.lspc.video_enabled),
            0x11C => 0x0000, // CD tray closed, disc present
            0x160 => u16::from(cd.cdd_status[usize::from(cd.cdd_idx % 10)]),
            0x182 => u16::from(!cd.z80_reset),
            0x1A0 => u16::from(cd.spr_bank),
            0x1A2 => u16::from(cd.pcm_bank),
            _ => 0x0000,
        }
    }

    fn write_cd_reg_word(&mut self, addr: u32, val: u16) {
        let reg = addr & 0x1FE;
        match reg {
            // Neo Geo CD video control registers (wiki.neogeodev.org):
            //   $FF0111 REG_DISBLSPR: 1 = disable sprites, 0 = enable sprites
            //   $FF0115 REG_DISBLFIX: 1 = disable fix, 0 = enable fix
            //   $FF0119 REG_ENVIDEO:  1 = enable video, 0 = disable video
            0x110 => self.lspc.sprites_enabled = (val & 1) == 0,
            0x114 => self.lspc.fix_enabled = (val & 1) == 0,
            0x118 => self.lspc.video_enabled = (val & 1) != 0,
            0x060 => {
                // $FF0061 REG_STARTDMA: bit 6 triggers DMA using the mode set in $FF007E.
                if (val & 0x0040) != 0
                    && let Media::Cd(cd) = &mut self.media
                {
                    let bank = usize::from(self.lspc.palette_bank & 1);
                    cd.run_dma(&mut *self.work_ram, &mut self.lspc.palette_ram[bank]);
                    self.lspc.rebuild_palette_cache_bank(bank);
                }
            }
            0x07E => {
                if let Media::Cd(cd) = &mut self.media {
                    cd.dma_mode = val;
                }
            }
            _ => {
                if let Media::Cd(cd) = &mut self.media {
                    match reg {
                        0x004 => cd.irq_mask = val,
                        0x00E => cd.irq_pending &= !val,
                        0x064 => cd.dma_src = (cd.dma_src & 0x0000_FFFF) | (u32::from(val) << 16),
                        0x066 => cd.dma_src = (cd.dma_src & 0xFFFF_0000) | u32::from(val),
                        0x068 => cd.dma_dst = (cd.dma_dst & 0x0000_FFFF) | (u32::from(val) << 16),
                        0x06A => cd.dma_dst = (cd.dma_dst & 0xFFFF_0000) | u32::from(val),
                        0x06C => cd.dma_val = (cd.dma_val & 0x0000_FFFF) | (u32::from(val) << 16),
                        0x06E => cd.dma_val = (cd.dma_val & 0xFFFF_0000) | u32::from(val),
                        0x070 => cd.dma_len = (cd.dma_len & 0x0000_FFFF) | (u32::from(val) << 16),
                        0x072 => cd.dma_len = (cd.dma_len & 0xFFFF_0000) | u32::from(val),
                        0x100 => cd.cdc_reg = (val & 0xF) as u8,
                        0x102 => {
                            let idx = usize::from(cd.cdc_reg & 0xF);
                            cd.cdc_regs[idx] = val as u8;
                            cd.cdc_reg = (cd.cdc_reg + 1) & 0xF;
                        }
                        0x104 => cd.upload_zone = val as u8,
                        0x128 => cd.z80_bus_disabled = true,
                        0x148 => cd.z80_bus_disabled = false,
                        0x162 => {
                            let idx = usize::from(cd.cdd_idx % 10);
                            cd.cdd_cmd[idx] = (val & 0x0F) as u8;
                            cd.cdd_idx = (cd.cdd_idx + 1) % 10;
                        }
                        0x182 => {
                            let prev_reset = cd.z80_reset;
                            cd.z80_reset = (val & 1) == 0;
                            if prev_reset && !cd.z80_reset {
                                self.z80 = Z80Cpu::new();
                            }
                        }
                        0x1A0 => cd.spr_bank = (val & 3) as u8,
                        0x1A2 => cd.pcm_bank = (val & 1) as u8,
                        _ => {}
                    }
                }
            }
        }
    }
}

/// MC68000 bus adapter borrowing [`Console`].
struct M68kView<'a> {
    console: &'a mut Console,
}

impl M68kView<'_> {
    #[cold]
    #[inline(never)]
    fn read_byte_slow(&mut self, a: u32) -> u8 {
        match a {
            0x000000..=0x00007F if self.console.bios_vectors => self.console.read_bios_byte(a),
            0x000000..=0x00007F => match &self.console.media {
                Media::Cd(cd) => cd.prg_ram[a as usize],
                Media::Cart(cart) => cart.read_p_fixed_byte(a),
                Media::None => 0xFF,
            },
            0x2FE000..=0x2FFFFF => {
                if self.console.has_cart_prot
                    && let Some(w) = self.console.read_cart_prot_bank_word(a)
                {
                    return if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 };
                }
                match &self.console.media {
                    Media::Cart(cart) => {
                        if !self.console.has_cart_prot && cart.board == Board::Pvc {
                            self.console.pvc.read_byte((a & 0x1FFF) as usize)
                        } else {
                            cart.read_p_bank_byte(self.console.p_bank_offset, a & 0xF_FFFF)
                        }
                    }
                    _ => 0xFF,
                }
            }
            0x300000..=0x31FFFF => {
                if a & 1 == 0 {
                    self.console.pads[0].cnt_byte()
                } else if (a & 0x80) != 0 {
                    if self.console.is_mvs() && self.console.settings.service_mode {
                        !0x80 // $300081 REG_SYSTYPE bit 7 (active-low) = Test switch ON
                    } else {
                        0xFF
                    }
                } else {
                    let mut dips = 0xFFu8;
                    if self.console.is_mvs() {
                        if self.console.settings.free_play {
                            dips &= !0x40; // Hardware DIP 7 (bit 6, active-low) = Free Play ON
                        }
                        if self.console.settings.service_mode {
                            dips &= !0x01; // Hardware DIP 1 (bit 0, active-low) = Setting Mode ON
                        }
                    }
                    dips
                }
            }
            0x320000..=0x33FFFF => {
                if a & 1 == 0 {
                    self.console.sound_reply
                } else {
                    self.console.read_status_a()
                }
            }
            0x340000..=0x35FFFF => {
                if a & 1 == 0 {
                    self.console.pads[1].cnt_byte()
                } else {
                    0xFF
                }
            }
            0x380000..=0x39FFFF => {
                if a & 1 == 0 {
                    self.console.read_status_b()
                } else {
                    0xFF
                }
            }
            0x3C0000..=0x3DFFFF => {
                let w = self.console.lspc.read_register(a);
                if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
            }
            0x400000..=0x7FFFFF => {
                let w = self.console.lspc.read_palette(((a >> 1) & 0x0FFF) as usize);
                if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
            }
            0x800000..=0xBFFFFF => match &self.console.media {
                Media::Cd(cd) => {
                    if a & 1 != 0 {
                        cd.backup_ram[((a >> 1) as usize) & 0x1FFF]
                    } else {
                        0xFF
                    }
                }
                _ if self.console.settings.memcard_inserted && (a & 1 != 0) => {
                    self.console.memcard[((a >> 1) as usize) & 0x07FF]
                }
                _ => 0xFF,
            },
            0xC00000..=0xCFFFFF => self.console.read_bios_byte(a - 0xC00000),
            0xD00000..=0xDFFFFF if self.console.is_mvs() => {
                self.console.mvs_sram[(a as usize) & 0xFFFF]
            }
            0xE00000..=0xEFFFFF => match &self.console.media {
                Media::Cd(cd) => cd.read_upload_byte(a - 0xE00000),
                _ => 0xFF,
            },
            0xFF0000..=0xFFFFFF if self.console.is_cd() => {
                let w = self.console.read_cd_reg_word(a);
                if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
            }
            _ => 0xFF,
        }
    }

    #[cold]
    #[inline(never)]
    fn read_word_slow(&mut self, a: u32, at: u64) -> u16 {
        match a {
            0x000000..=0x00007F if self.console.bios_vectors => self.console.read_bios_word(a),
            0x000000..=0x00007F => match &self.console.media {
                Media::Cd(cd) => {
                    let o = a as usize;
                    u16::from_be_bytes([cd.prg_ram[o], cd.prg_ram[o + 1]])
                }
                Media::Cart(cart) => cart.read_p_fixed_word(a),
                Media::None => 0xFFFF,
            },
            0x2FE000..=0x2FFFFF => {
                if self.console.has_cart_prot
                    && let Some(w) = self.console.read_cart_prot_bank_word(a)
                {
                    return w;
                }
                match &self.console.media {
                    Media::Cart(cart) => {
                        if !self.console.has_cart_prot && cart.board == Board::Pvc {
                            self.console.pvc.read_word((a & 0x1FFE) as usize)
                        } else {
                            cart.read_p_bank_word(self.console.p_bank_offset, a & 0xF_FFFE)
                        }
                    }
                    _ => 0xFFFF,
                }
            }
            0x3C0000..=0x3DFFFF => self.console.lspc.read_register(a),
            0x400000..=0x7FFFFF => self.console.lspc.read_palette(((a >> 1) & 0x0FFF) as usize),
            0xC00000..=0xCFFFFF => self.console.read_bios_word(a - 0xC00000),
            0xD00000..=0xDFFFFF if self.console.is_mvs() => {
                let o = (a as usize) & 0xFFFE;
                u16::from_be_bytes([self.console.mvs_sram[o], self.console.mvs_sram[o + 1]])
            }
            0xFF0000..=0xFFFFFF if self.console.is_cd() => self.console.read_cd_reg_word(a),
            _ => {
                let hi = self.read_byte(a, at);
                let lo = self.read_byte(a + 1, at);
                u16::from_be_bytes([hi, lo])
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn write_byte_slow(&mut self, a: u32, val: u8) {
        match a {
            0x000000..=0x0FFFFF => {
                if let Media::Cd(cd) = &mut self.console.media
                    && (a >= 0x80 || !self.console.bios_vectors)
                {
                    cd.prg_ram[a as usize] = val;
                }
            }
            0x200000..=0x2FFFFF => {
                if self.console.has_cart_prot {
                    let (word, mask) = if a & 1 == 0 {
                        (u16::from(val) << 8, 0xFF00)
                    } else {
                        (u16::from(val), 0x00FF)
                    };
                    self.console.write_cart_bank_word(a, word, mask, val);
                } else if let Media::Cart(cart) = &self.console.media {
                    if cart.board == Board::Pvc && a >= 0x2FE000 {
                        if let Some(off) = self.console.pvc.write_byte((a & 0x1FFF) as usize, val) {
                            self.console.p_bank_offset = off;
                        }
                    } else if a >= 0x2FFFF0 {
                        // Standard Neo Geo P-ROM bankswitch: selects 1 MiB bank after first 1 MiB.
                        let extra_banks = cart.p_rom.len().saturating_sub(0x10_0000) / 0x10_0000;
                        if extra_banks > 0 {
                            let idx = usize::from(val) % extra_banks;
                            self.console.p_bank_offset = (idx + 1) * 0x10_0000;
                        }
                    }
                }
            }
            0x300000..=0x31FFFF => {
                // Watchdog kick ($300001).
                self.console.watchdog_frames = 0;
                self.console.watchdog_armed = true;
            }
            0x320000..=0x33FFFF => {
                if a & 1 == 0 {
                    // REG_SOUND: send command to Z80 and assert NMI if enabled.
                    self.console.sound_cmd = val;
                    if self.console.z80_nmi_enabled {
                        self.console.z80_nmi_pending = true;
                    }
                }
            }
            0x380000..=0x39FFFF => match a & 0xFF {
                0x11 => self.console.card_bank = val & 7,
                0x51 => self.console.rtc.write_ctrl(val),
                _ => {}
            },
            0x3A0000..=0x3BFFFF => self.console.write_system_latch(a),
            0x3C0000..=0x3DFFFF => {
                // Byte writes to LSPC2 mirror the byte across both halves.
                let w = u16::from_be_bytes([val, val]);
                self.console.lspc.write_register(a, w);
            }
            0x400000..=0x7FFFFF => {
                let idx = ((a >> 1) & 0x0FFF) as usize;
                let mut w = self.console.lspc.read_palette(idx);
                if a & 1 == 0 {
                    w = (w & 0x00FF) | (u16::from(val) << 8);
                } else {
                    w = (w & 0xFF00) | u16::from(val);
                }
                self.console.lspc.write_palette(idx, w);
            }
            0x800000..=0xBFFFFF => {
                if a & 1 != 0 {
                    match &mut self.console.media {
                        Media::Cd(cd) => {
                            cd.backup_ram[((a >> 1) as usize) & 0x1FFF] = val;
                        }
                        _ if self.console.settings.memcard_inserted
                            && !self.console.card_lock1
                            && !self.console.card_lock2 =>
                        {
                            self.console.memcard[((a >> 1) as usize) & 0x07FF] = val;
                        }
                        _ => {}
                    }
                }
            }
            0xD00000..=0xDFFFFF if self.console.is_mvs() && !self.console.sram_locked => {
                self.console.mvs_sram[(a as usize) & 0xFFFF] = val;
            }
            0xE00000..=0xEFFFFF => {
                if let Media::Cd(cd) = &mut self.console.media {
                    cd.write_upload_byte(a - 0xE00000, val);
                }
            }
            0xFF0000..=0xFFFFFF if self.console.is_cd() => {
                self.console.write_cd_reg_word(a, u16::from(val));
            }
            _ => {}
        }
    }

    #[cold]
    #[inline(never)]
    fn write_word_slow(&mut self, a: u32, val: u16, at: u64) {
        match a {
            0x000000..=0x0FFFFF => {
                if let Media::Cd(cd) = &mut self.console.media
                    && (a >= 0x80 || !self.console.bios_vectors)
                {
                    let [hi, lo] = val.to_be_bytes();
                    cd.prg_ram[a as usize] = hi;
                    cd.prg_ram[a as usize + 1] = lo;
                }
            }
            0x200000..=0x2FFFFF => {
                if self.console.has_cart_prot {
                    self.console.write_cart_bank_word(a, val, 0xFFFF, val as u8);
                } else if let Media::Cart(cart) = &self.console.media {
                    if cart.board == Board::Pvc && a >= 0x2FE000 {
                        if let Some(off) = self.console.pvc.write_word((a & 0x1FFE) as usize, val) {
                            self.console.p_bank_offset = off;
                        }
                    } else if a >= 0x2FFFF0 {
                        let extra_banks = cart.p_rom.len().saturating_sub(0x10_0000) / 0x10_0000;
                        if extra_banks > 0 {
                            let idx = usize::from(val & 0xFF) % extra_banks;
                            self.console.p_bank_offset = (idx + 1) * 0x10_0000;
                        }
                    }
                }
            }
            0x3C0000..=0x3DFFFF => {
                if a & 0xE == 0xC && (val & 0x01) != 0 {
                    self.console.cold_boot_irq = false;
                }
                self.console.lspc.write_register(a, val);
            }
            0x400000..=0x7FFFFF => {
                self.console.lspc.write_palette(((a >> 1) & 0x0FFF) as usize, val);
            }
            0xD00000..=0xDFFFFF if self.console.is_mvs() && !self.console.sram_locked => {
                let o = (a as usize) & 0xFFFE;
                let [hi, lo] = val.to_be_bytes();
                self.console.mvs_sram[o] = hi;
                self.console.mvs_sram[o + 1] = lo;
            }
            0xFF0000..=0xFFFFFF if self.console.is_cd() => {
                self.console.write_cd_reg_word(a, val);
            }
            _ => {
                let [hi, lo] = val.to_be_bytes();
                self.write_byte(a, hi, at);
                self.write_byte(a + 1, lo, at);
            }
        }
    }
}

impl M68kBus for M68kView<'_> {
    #[inline(always)]
    fn read_byte(&mut self, addr: u32, _at: u64) -> u8 {
        let a = addr & 0x00FF_FFFF;
        if (0x000080..0x2FE000).contains(&a) {
            if a < 0x100000 {
                return match &self.console.media {
                    Media::Cart(cart) => {
                        if self.console.has_cart_prot
                            && let Some(w) = self.console.cart_prot.read_lo_rom_word(a, &cart.p_rom)
                        {
                            if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
                        } else {
                            cart.read_p_fixed_byte(a)
                        }
                    }
                    Media::Cd(cd) => cd.prg_ram[a as usize],
                    Media::None => 0xFF,
                };
            }
            if a < 0x200000 {
                return match &self.console.media {
                    Media::Cd(cd) => cd.prg_ram[a as usize],
                    _ => self.console.work_ram[(a as usize) & 0xFFFF],
                };
            }
            if self.console.has_cart_prot
                && let Some(w) = self.console.read_cart_prot_bank_word(a)
            {
                return if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 };
            }
            return match &self.console.media {
                Media::Cart(cart) => {
                    cart.read_p_bank_byte(self.console.p_bank_offset, a & 0xF_FFFF)
                }
                _ => 0xFF,
            };
        }
        self.read_byte_slow(a)
    }

    #[inline(always)]
    fn read_word(&mut self, addr: u32, at: u64) -> u16 {
        let a = addr & 0x00FF_FFFE;
        if (0x000080..0x2FE000).contains(&a) {
            if a < 0x100000 {
                return match &self.console.media {
                    Media::Cart(cart) => {
                        if self.console.has_cart_prot
                            && let Some(w) = self.console.cart_prot.read_lo_rom_word(a, &cart.p_rom)
                        {
                            w
                        } else {
                            cart.read_p_fixed_word(a)
                        }
                    }
                    Media::Cd(cd) => {
                        let o = a as usize;
                        u16::from_be_bytes([cd.prg_ram[o], cd.prg_ram[o + 1]])
                    }
                    Media::None => 0xFFFF,
                };
            }
            if a < 0x200000 {
                return match &self.console.media {
                    Media::Cd(cd) => {
                        let o = a as usize;
                        u16::from_be_bytes([cd.prg_ram[o], cd.prg_ram[o + 1]])
                    }
                    _ => {
                        let o = (a as usize) & 0xFFFE;
                        u16::from_be_bytes([self.console.work_ram[o], self.console.work_ram[o + 1]])
                    }
                };
            }
            if self.console.has_cart_prot
                && let Some(w) = self.console.read_cart_prot_bank_word(a)
            {
                return w;
            }
            return match &self.console.media {
                Media::Cart(cart) => {
                    cart.read_p_bank_word(self.console.p_bank_offset, a & 0xF_FFFE)
                }
                _ => 0xFFFF,
            };
        }
        self.read_word_slow(a, at)
    }

    #[inline(always)]
    fn fetch_word(&mut self, addr: u32, at: u64) -> u16 {
        let a = addr & 0x00FF_FFFE;
        if a < 0x30_0000 {
            self.read_word(a, at)
        } else if (0xC00000..=0xCFFFFF).contains(&a) {
            let off = a - 0xC00000;
            let hi = self.console.read_bios_byte_raw(off);
            let lo = self.console.read_bios_byte_raw(off.wrapping_add(1));
            u16::from_be_bytes([hi, lo])
        } else {
            self.read_word_slow(a, at)
        }
    }

    #[inline(always)]
    fn read_long(&mut self, addr: u32, at: u64) -> u32 {
        let a = addr & 0x00FF_FFFE;
        if (0x000080..0x1F_FFFD).contains(&a)
            && let Media::Cd(cd) = &self.console.media
        {
            let o = a as usize;
            return u32::from_be_bytes([
                cd.prg_ram[o],
                cd.prg_ram[o + 1],
                cd.prg_ram[o + 2],
                cd.prg_ram[o + 3],
            ]);
        }
        let hi = self.read_word(addr, at);
        let lo = self.read_word(addr.wrapping_add(2), at);
        (u32::from(hi) << 16) | u32::from(lo)
    }

    #[inline(always)]
    fn fetch_long(&mut self, addr: u32, at: u64) -> u32 {
        let a = addr & 0x00FF_FFFE;
        if (0x000080..0x1F_FFFD).contains(&a)
            && let Media::Cd(cd) = &self.console.media
        {
            let o = a as usize;
            return u32::from_be_bytes([
                cd.prg_ram[o],
                cd.prg_ram[o + 1],
                cd.prg_ram[o + 2],
                cd.prg_ram[o + 3],
            ]);
        }
        let hi = self.fetch_word(addr, at);
        let lo = self.fetch_word(addr.wrapping_add(2), at);
        (u32::from(hi) << 16) | u32::from(lo)
    }

    #[inline(always)]
    fn write_byte(&mut self, addr: u32, val: u8, _at: u64) {
        let a = addr & 0x00FF_FFFF;
        if (0x100000..0x200000).contains(&a) {
            match &mut self.console.media {
                Media::Cd(cd) => cd.prg_ram[a as usize] = val,
                _ => self.console.work_ram[(a as usize) & 0xFFFF] = val,
            }
            return;
        }
        self.write_byte_slow(a, val);
    }

    #[inline(always)]
    fn write_word(&mut self, addr: u32, val: u16, at: u64) {
        let a = addr & 0x00FF_FFFE;
        if (0x100000..0x200000).contains(&a) {
            let [hi, lo] = val.to_be_bytes();
            match &mut self.console.media {
                Media::Cd(cd) => {
                    cd.prg_ram[a as usize] = hi;
                    cd.prg_ram[a as usize + 1] = lo;
                }
                _ => {
                    let o = (a as usize) & 0xFFFE;
                    self.console.work_ram[o] = hi;
                    self.console.work_ram[o + 1] = lo;
                }
            }
            return;
        }
        self.write_word_slow(a, val, at);
    }

    #[inline(always)]
    fn write_long(&mut self, addr: u32, val: u32, at: u64) {
        let a = addr & 0x00FF_FFFE;
        if (0x100000..0x1F_FFFD).contains(&a)
            && let Media::Cd(cd) = &mut self.console.media
        {
            let o = a as usize;
            cd.prg_ram[o..o + 4].copy_from_slice(&val.to_be_bytes());
            return;
        }
        self.write_word(addr, (val >> 16) as u16, at);
        self.write_word(addr.wrapping_add(2), val as u16, at);
    }

    #[inline(always)]
    fn ipl(&mut self, _at: u64) -> u8 {
        if self.console.is_cd() {
            // Neo Geo CD (NEO-GRC vectored IRQ controller):
            //   IPL 3 = LSPC2 Timer (vector 25 / $000064)
            //   IPL 2 = CD Decoder / Drive IRQs (vectors 21..23 / $000054..$00005C)
            //   IPL 1 = LSPC2 VBlank (vector 26 / $000068)
            if self.console.lspc.timer_irq_pending {
                return 3;
            }
            if let Media::Cd(cd) = &self.console.media
                && (cd.irq_pending & cd.irq_mask & 0x38) != 0
            {
                return 2;
            }
            if self.console.lspc.vblank_irq_pending {
                return 1;
            }
            0
        } else {
            // MVS / AES: IPL 3 = Cold Boot, IPL 2 = LSPC2 Timer, IPL 1 = VBlank.
            if self.console.cold_boot_irq {
                3
            } else if self.console.lspc.timer_irq_pending {
                2
            } else if self.console.lspc.vblank_irq_pending {
                1
            } else {
                0
            }
        }
    }

    fn acknowledge_interrupt(&mut self, level: u8, _at: u64) -> Option<u8> {
        if self.console.is_cd() {
            match level {
                1 => Some(26), // VBlank -> $000068
                3 => Some(25), // LSPC2 Timer -> $000064
                2 => {
                    if let Media::Cd(cd) = &self.console.media {
                        let active = cd.irq_pending & cd.irq_mask;
                        if (active & 0x20) != 0 {
                            return Some(21); // CD decoder -> $000054
                        }
                        if (active & 0x10) != 0 {
                            return Some(22); // CD drive -> $000058
                        }
                    }
                    Some(23)
                }
                _ => None,
            }
        } else {
            None
        }
    }

    #[inline(always)]
    fn next_interrupt(&mut self, at: u64) -> u64 {
        if self.ipl(at) != 0 { at } else { self.console.next_line_cycle }
    }

    #[inline(always)]
    fn write_may_affect_ipl(&self, addr: u32) -> bool {
        (0x3C_0000..0x40_0000).contains(&addr) || addr >= 0xFF_0000
    }

    #[inline(always)]
    fn read_is_pure(&self, addr: u32) -> bool {
        !self.console.has_cart_prot && (0x000080..0x2FE000).contains(&addr)
    }

    #[inline(always)]
    fn write_byte_is_nop(&self, addr: u32, _val: u8) -> bool {
        (0x30_0000..=0x31_FFFF).contains(&addr)
            && self.console.watchdog_frames == 0
            && self.console.watchdog_armed
    }
}

/// Specialized MC68000 bus adapter for cartridge (MVS / AES) execution.
///
/// Holds a direct `&Cartridge` reference borrowed from an `Arc::clone` taken once
/// per frame, eliminating `Media` enum dispatch and `Arc` double-dereferencing on
/// every 68000 fetch, read, and write, and handling 32-bit Work RAM / P-ROM longs
/// in a single bus decode.
struct M68kCartView<'a> {
    console: &'a mut Console,
    cart: &'a Cartridge,
}

impl M68kBus for M68kCartView<'_> {
    #[inline(always)]
    fn read_byte(&mut self, addr: u32, _at: u64) -> u8 {
        let a = addr & 0x00FF_FFFF;
        if (0x000080..0x2FE000).contains(&a) {
            if a < 0x100000 {
                if self.console.has_cart_prot
                    && let Some(w) = self.console.cart_prot.read_lo_rom_word(a, &self.cart.p_rom)
                {
                    return if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 };
                }
                return self.cart.read_p_fixed_byte(a);
            }
            if a < 0x200000 {
                return self.console.work_ram[(a as usize) & 0xFFFF];
            }
            if self.console.has_cart_prot {
                let p_bank = self.console.p_bank_offset;
                let work_ram = &self.console.work_ram;
                let cart = self.cart;
                let rb = |x: u32| {
                    let x = x & 0x00FF_FFFF;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_byte(x)
                    } else if x < 0x20_0000 {
                        work_ram[(x as usize) & 0xFFFF]
                    } else {
                        cart.read_p_bank_byte(p_bank, x & 0xF_FFFF)
                    }
                };
                let rw = |x: u32| {
                    let x = x & 0x00FF_FFFE;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_word(x)
                    } else if x < 0x20_0000 {
                        let o = (x as usize) & 0xFFFE;
                        u16::from_be_bytes([work_ram[o], work_ram[o + 1]])
                    } else {
                        cart.read_p_bank_word(p_bank, x & 0xF_FFFE)
                    }
                };
                if let Some(w) = self.console.cart_prot.read_bank_word(a, rb, rw) {
                    return if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 };
                }
            }
            return self.cart.read_p_bank_byte(self.console.p_bank_offset, a & 0xF_FFFF);
        }
        M68kView { console: self.console }.read_byte_slow(a)
    }

    #[inline(always)]
    fn read_word(&mut self, addr: u32, at: u64) -> u16 {
        let a = addr & 0x00FF_FFFE;
        if (0x000080..0x2FE000).contains(&a) {
            if a < 0x100000 {
                if self.console.has_cart_prot
                    && let Some(w) = self.console.cart_prot.read_lo_rom_word(a, &self.cart.p_rom)
                {
                    return w;
                }
                return self.cart.read_p_fixed_word(a);
            }
            if a < 0x200000 {
                let o = (a as usize) & 0xFFFE;
                return u16::from_be_bytes([
                    self.console.work_ram[o],
                    self.console.work_ram[o + 1],
                ]);
            }
            if self.console.has_cart_prot {
                let p_bank = self.console.p_bank_offset;
                let work_ram = &self.console.work_ram;
                let cart = self.cart;
                let rb = |x: u32| {
                    let x = x & 0x00FF_FFFF;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_byte(x)
                    } else if x < 0x20_0000 {
                        work_ram[(x as usize) & 0xFFFF]
                    } else {
                        cart.read_p_bank_byte(p_bank, x & 0xF_FFFF)
                    }
                };
                let rw = |x: u32| {
                    let x = x & 0x00FF_FFFE;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_word(x)
                    } else if x < 0x20_0000 {
                        let o = (x as usize) & 0xFFFE;
                        u16::from_be_bytes([work_ram[o], work_ram[o + 1]])
                    } else {
                        cart.read_p_bank_word(p_bank, x & 0xF_FFFE)
                    }
                };
                if let Some(w) = self.console.cart_prot.read_bank_word(a, rb, rw) {
                    return w;
                }
            }
            return self.cart.read_p_bank_word(self.console.p_bank_offset, a & 0xF_FFFE);
        }
        M68kView { console: self.console }.read_word_slow(a, at)
    }

    #[inline(always)]
    fn fetch_word(&mut self, addr: u32, at: u64) -> u16 {
        let a = addr & 0x00FF_FFFE;
        if (0x000080..0x2FE000).contains(&a) {
            if a < 0x100000 {
                if self.console.has_cart_prot
                    && let Some(w) = self.console.cart_prot.read_lo_rom_word(a, &self.cart.p_rom)
                {
                    return w;
                }
                return self.cart.read_p_fixed_word(a);
            }
            if a < 0x200000 {
                let o = (a as usize) & 0xFFFE;
                return u16::from_be_bytes([
                    self.console.work_ram[o],
                    self.console.work_ram[o + 1],
                ]);
            }
            if self.console.has_cart_prot {
                let p_bank = self.console.p_bank_offset;
                let work_ram = &self.console.work_ram;
                let cart = self.cart;
                let rb = |x: u32| {
                    let x = x & 0x00FF_FFFF;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_byte(x)
                    } else if x < 0x20_0000 {
                        work_ram[(x as usize) & 0xFFFF]
                    } else {
                        cart.read_p_bank_byte(p_bank, x & 0xF_FFFF)
                    }
                };
                let rw = |x: u32| {
                    let x = x & 0x00FF_FFFE;
                    if x < 0x10_0000 {
                        cart.read_p_fixed_word(x)
                    } else if x < 0x20_0000 {
                        let o = (x as usize) & 0xFFFE;
                        u16::from_be_bytes([work_ram[o], work_ram[o + 1]])
                    } else {
                        cart.read_p_bank_word(p_bank, x & 0xF_FFFE)
                    }
                };
                if let Some(w) = self.console.cart_prot.read_bank_word(a, rb, rw) {
                    return w;
                }
            }
            return self.cart.read_p_bank_word(self.console.p_bank_offset, a & 0xF_FFFE);
        }
        if (0xC00000..=0xCFFFFF).contains(&a) {
            let off = a - 0xC00000;
            let hi = self.console.read_bios_byte_raw(off);
            let lo = self.console.read_bios_byte_raw(off.wrapping_add(1));
            return u16::from_be_bytes([hi, lo]);
        }
        M68kView { console: self.console }.read_word_slow(a, at)
    }

    #[inline(always)]
    fn read_long(&mut self, addr: u32, at: u64) -> u32 {
        let a = addr & 0x00FF_FFFE;
        if !self.console.has_cart_prot && (0x000080..0x2FDFFD).contains(&a) {
            if a < 0x0F_FFFD {
                return self.cart.read_p_fixed_long(a);
            }
            if (0x100000..0x200000).contains(&a) && (a & 0xFFFF) <= 0xFFFC {
                let o = (a as usize) & 0xFFFE;
                let w = &self.console.work_ram[o..o + 4];
                return u32::from_be_bytes([w[0], w[1], w[2], w[3]]);
            }
            if a >= 0x200000 {
                return self.cart.read_p_bank_long(self.console.p_bank_offset, a & 0xF_FFFE);
            }
        }
        let hi = self.read_word(addr, at);
        let lo = self.read_word(addr.wrapping_add(2), at);
        (u32::from(hi) << 16) | u32::from(lo)
    }

    #[inline(always)]
    fn fetch_long(&mut self, addr: u32, at: u64) -> u32 {
        let a = addr & 0x00FF_FFFE;
        if !self.console.has_cart_prot && (0x000080..0x2FDFFD).contains(&a) {
            if a < 0x0F_FFFD {
                return self.cart.read_p_fixed_long(a);
            }
            if a >= 0x200000 {
                return self.cart.read_p_bank_long(self.console.p_bank_offset, a & 0xF_FFFE);
            }
        }
        let hi = self.fetch_word(addr, at);
        let lo = self.fetch_word(addr.wrapping_add(2), at);
        (u32::from(hi) << 16) | u32::from(lo)
    }

    #[inline(always)]
    fn write_byte(&mut self, addr: u32, val: u8, _at: u64) {
        let a = addr & 0x00FF_FFFF;
        if (0x100000..0x200000).contains(&a) {
            self.console.work_ram[(a as usize) & 0xFFFF] = val;
            return;
        }
        M68kView { console: self.console }.write_byte_slow(a, val);
    }

    #[inline(always)]
    fn write_word(&mut self, addr: u32, val: u16, at: u64) {
        let a = addr & 0x00FF_FFFE;
        if (0x100000..0x200000).contains(&a) {
            let o = (a as usize) & 0xFFFE;
            let [hi, lo] = val.to_be_bytes();
            self.console.work_ram[o] = hi;
            self.console.work_ram[o + 1] = lo;
            return;
        }
        M68kView { console: self.console }.write_word_slow(a, val, at);
    }

    #[inline(always)]
    fn write_long(&mut self, addr: u32, val: u32, at: u64) {
        let a = addr & 0x00FF_FFFE;
        if (0x100000..0x200000).contains(&a) && (a & 0xFFFF) <= 0xFFFC {
            let o = (a as usize) & 0xFFFE;
            self.console.work_ram[o..o + 4].copy_from_slice(&val.to_be_bytes());
            return;
        }
        self.write_word(addr, (val >> 16) as u16, at);
        self.write_word(addr.wrapping_add(2), val as u16, at);
    }

    #[inline(always)]
    fn ipl(&mut self, _at: u64) -> u8 {
        if self.console.cold_boot_irq {
            3
        } else if self.console.lspc.timer_irq_pending {
            2
        } else if self.console.lspc.vblank_irq_pending {
            1
        } else {
            0
        }
    }

    #[inline(always)]
    fn next_interrupt(&mut self, at: u64) -> u64 {
        if self.ipl(at) != 0 { at } else { self.console.next_line_cycle }
    }

    #[inline(always)]
    fn write_may_affect_ipl(&self, addr: u32) -> bool {
        (0x3C_0000..0x40_0000).contains(&addr)
    }

    #[inline(always)]
    fn read_is_pure(&self, addr: u32) -> bool {
        !self.console.has_cart_prot && (0x000080..0x2FE000).contains(&addr)
    }

    #[inline(always)]
    fn write_byte_is_nop(&self, addr: u32, _val: u8) -> bool {
        (0x30_0000..=0x31_FFFF).contains(&addr)
            && self.console.watchdog_frames == 0
            && self.console.watchdog_armed
    }
}

/// Specialized Z80 bus adapter for cartridge (MVS / AES) execution with a
/// pre-resolved M-ROM / SM1 slice for the scanline.
struct Z80CartView<'a> {
    console: &'a mut Console,
    rom: &'a [u8],
}

impl Z80Bus for Z80CartView<'_> {
    #[inline(always)]
    fn fetch(&mut self, addr: u16, at: u64) -> u8 {
        self.read(addr, at)
    }

    #[inline(always)]
    fn read(&mut self, addr: u16, _at: u64) -> u8 {
        if addr < 0x8000 {
            let o = usize::from(addr);
            let len = self.rom.len();
            if o < len {
                return self.rom[o];
            }
            return if len == 0 { 0xFF } else { self.rom[o % len] };
        }
        if addr >= 0xF800 {
            return self.console.z80_ram[usize::from(addr - 0xF800)];
        }
        let len = self.rom.len();
        if len == 0 {
            return 0xFF;
        }
        let off = if addr < 0xC000 {
            usize::from(self.console.z80_banks[3]) * 0x4000 + usize::from(addr & 0x3FFF)
        } else if addr < 0xE000 {
            usize::from(self.console.z80_banks[2]) * 0x2000 + usize::from(addr & 0x1FFF)
        } else if addr < 0xF000 {
            usize::from(self.console.z80_banks[1]) * 0x1000 + usize::from(addr & 0x0FFF)
        } else {
            usize::from(self.console.z80_banks[0]) * 0x0800 + usize::from(addr & 0x07FF)
        };
        self.rom[if off < len { off } else { off % len }]
    }

    #[inline(always)]
    fn write(&mut self, addr: u16, value: u8, _at: u64) {
        if addr >= 0xF800 {
            self.console.z80_ram[usize::from(addr - 0xF800)] = value;
        }
    }

    fn input(&mut self, port: u16, at: u64) -> u8 {
        Z80View { console: self.console }.input(port, at)
    }

    fn output(&mut self, port: u16, value: u8, at: u64) -> u32 {
        Z80View { console: self.console }.output(port, value, at)
    }

    fn int(&mut self, _at: u64) -> bool {
        self.console.ym.irq()
    }

    #[inline(always)]
    fn next_interrupt(&mut self, at: u64) -> u64 {
        if self.console.ym.irq() { at } else { u64::MAX }
    }

    fn nmi(&mut self, _at: u64) -> bool {
        if self.console.z80_nmi_pending {
            self.console.z80_nmi_pending = false;
            true
        } else {
            false
        }
    }

    fn next_nmi(&mut self, at: u64) -> u64 {
        if self.console.z80_nmi_pending { at } else { u64::MAX }
    }
}

/// Z80 bus adapter borrowing [`Console`].
struct Z80View<'a> {
    console: &'a mut Console,
}

impl Z80Bus for Z80View<'_> {
    #[inline(always)]
    fn fetch(&mut self, addr: u16, at: u64) -> u8 {
        self.read(addr, at)
    }

    #[inline(always)]
    fn read(&mut self, addr: u16, _at: u64) -> u8 {
        if let Media::Cd(cd) = &self.console.media {
            return cd.z80_ram[usize::from(addr)];
        }
        if addr >= 0xF800 {
            return self.console.z80_ram[usize::from(addr - 0xF800)];
        }
        let rom: &[u8] = if self.console.lspc.use_bios_fix {
            &self.console.sm1_rom
        } else if let Media::Cart(cart) = &self.console.media {
            if cart.m_rom.is_empty() { &self.console.sm1_rom } else { &cart.m_rom }
        } else {
            &self.console.sm1_rom
        };
        let len = rom.len();
        if len == 0 {
            return 0xFF;
        }
        let off = if addr < 0x8000 {
            usize::from(addr)
        } else if addr < 0xC000 {
            usize::from(self.console.z80_banks[3]) * 0x4000 + usize::from(addr & 0x3FFF)
        } else if addr < 0xE000 {
            usize::from(self.console.z80_banks[2]) * 0x2000 + usize::from(addr & 0x1FFF)
        } else if addr < 0xF000 {
            usize::from(self.console.z80_banks[1]) * 0x1000 + usize::from(addr & 0x0FFF)
        } else {
            usize::from(self.console.z80_banks[0]) * 0x0800 + usize::from(addr & 0x07FF)
        };
        rom[if off < len { off } else { off % len }]
    }

    #[inline(always)]
    fn write(&mut self, addr: u16, value: u8, _at: u64) {
        if let Media::Cd(cd) = &mut self.console.media {
            cd.z80_ram[usize::from(addr)] = value;
            return;
        }
        if addr >= 0xF800 {
            self.console.z80_ram[usize::from(addr - 0xF800)] = value;
        }
    }

    fn input(&mut self, port: u16, _at: u64) -> u8 {
        match (port & 0xFF) as u8 {
            0x00 => self.console.sound_cmd,
            0x04..=0x07 => self.console.ym.read_port((port & 3) as u8),
            0x08 => {
                self.console.z80_banks[0] = (port >> 8) as u8;
                0xFF
            }
            0x09 => {
                self.console.z80_banks[1] = (port >> 8) as u8;
                0xFF
            }
            0x0A => {
                self.console.z80_banks[2] = (port >> 8) as u8;
                0xFF
            }
            0x0B => {
                self.console.z80_banks[3] = (port >> 8) as u8;
                0xFF
            }
            _ => 0xFF,
        }
    }

    fn output(&mut self, port: u16, value: u8, _at: u64) -> u32 {
        match (port & 0xFF) as u8 {
            0x00 => {
                self.console.sound_cmd = 0;
                self.console.z80_nmi_pending = false;
            }
            0x04..=0x07 => self.console.ym.write_port((port & 3) as u8, value),
            0x08 => self.console.z80_nmi_enabled = true,
            0x0C => self.console.sound_reply = value,
            0x18 => self.console.z80_nmi_enabled = false,
            _ => {}
        }
        0
    }

    fn int(&mut self, _at: u64) -> bool {
        self.console.ym.irq()
    }

    #[inline(always)]
    fn next_interrupt(&mut self, at: u64) -> u64 {
        if self.console.ym.irq() { at } else { u64::MAX }
    }

    fn nmi(&mut self, _at: u64) -> bool {
        if self.console.z80_nmi_pending {
            self.console.z80_nmi_pending = false;
            true
        } else {
            false
        }
    }

    fn next_nmi(&mut self, at: u64) -> u64 {
        if self.console.z80_nmi_pending { at } else { u64::MAX }
    }
}

impl Stateful for Console {
    /// Complete Neo Geo console savestate (version 3; loads v1 and v2).
    fn state(&mut self, io: &mut StateIo) {
        io.section(*b"NGEM", 3, |io, ver| {
            self.m68k.state(io);
            self.z80.state(io);
            self.lspc.state(io);
            self.ym.state(io);
            self.rtc.state(io);
            self.work_ram.state(io);
            self.z80_ram.state(io);
            self.mvs_sram.state(io);
            self.memcard.state(io);
            self.pvc.ram.state(io);
            self.bios_vectors.state(io);
            self.sram_locked.state(io);
            self.card_lock1.state(io);
            self.card_lock2.state(io);
            self.card_bank.state(io);
            let mut p_bank = self.p_bank_offset as u32;
            p_bank.state(io);
            if io.loading() {
                self.p_bank_offset = p_bank as usize;
            }
            self.z80_banks.state(io);
            self.sound_cmd.state(io);
            self.sound_reply.state(io);
            self.z80_nmi_enabled.state(io);
            self.z80_nmi_pending.state(io);
            self.cold_boot_irq.state(io);
            self.watchdog_frames.state(io);
            self.watchdog_armed.state(io);
            self.ym_cycle_rem.state(io);
            if let Media::Cd(cd) = &mut self.media {
                cd.state(io);
            }
            if ver >= 2 {
                let mut phase_bits = self.audio_phase.to_bits();
                phase_bits.state(io);
                if io.loading() {
                    let phase = f64::from_bits(phase_bits);
                    self.audio_phase =
                        if phase.is_finite() && (0.0..1.0).contains(&phase) { phase } else { 0.0 };
                }
            } else if io.loading() {
                self.audio_phase = 0.0;
            }
            if ver >= 3 {
                self.cart_prot.state(io);
                let mut has_sram = !self.cart_s_ram.is_empty();
                has_sram.state(io);
                if has_sram {
                    self.cart_s_ram.state(io);
                } else if io.loading() {
                    self.cart_s_ram.clear();
                }
            } else if io.loading() {
                match &self.media {
                    Media::Cart(cart) => {
                        self.cart_prot = CartProt::from_scheme(cart.scheme, &cart.side);
                        self.has_cart_prot = !matches!(self.cart_prot, CartProt::None);
                    }
                    _ => {
                        self.cart_prot = CartProt::None;
                        self.has_cart_prot = false;
                    }
                }
            }
            if io.loading() {
                self.frame_m68k_start = self.m68k.cycles();
                self.next_line_cycle =
                    self.frame_m68k_start + self.cycles_for_scanline(self.lspc.scanline);
                self.audio_out.clear();
            }
        });
    }
}

/// Render one scanline of a CMC42 (Mode 1) or CMC50 (Mode 2) banked S-ROM fix layer
/// on top of the LSPC2 sprite/backdrop framebuffer row.
///
/// Source: NeoGeo Development Wiki (`wiki.neogeodev.org`), "Fix layer bankswitching".
fn render_banked_fix_line(
    y: usize,
    row_out: &mut [u8],
    vram_low: &[u16; 0x8000],
    s_tiles: &[u8],
    bank_type: u8,
    palette_words: &[u16; 0x1000],
    shadow: bool,
) {
    let s_len = s_tiles.len();
    if s_len < 32 {
        return;
    }
    let addr_mask = s_len - 1;
    let is_pow2 = s_len.is_power_of_two();
    let tile_y = (y >> 3) + 2;
    let py = y & 7;

    let mut garou_offsets = [0usize; 34];
    if bank_type == 1 {
        let mut bank = 0usize;
        let mut k = 0usize;
        let mut gy = 0usize;
        while gy < 32 && 0x7580 + k < vram_low.len() {
            if vram_low[0x7500 + k] == 0x0200 && (vram_low[0x7580 + k] & 0xFF00) == 0xFF00 {
                bank = usize::from(vram_low[0x7580 + k] & 3);
                garou_offsets[gy] = bank;
                gy += 1;
            }
            garou_offsets[gy] = bank;
            gy += 1;
            k += 2;
        }
    }

    let mut fix_pal = [[0u8; 4]; 256];
    for (i, slot) in fix_pal.iter_mut().enumerate() {
        *slot = neo_color_to_rgba(palette_words[i], shadow);
    }

    let row_px = row_out.as_chunks_mut::<4>().0;
    for tile_x in 0..40usize {
        let entry = vram_low[0x7000 + tile_x * 32 + tile_y];
        let mut code = usize::from(entry & 0x0FFF);
        if bank_type == 1 {
            code += 0x1000 * (garou_offsets[(tile_y.wrapping_sub(2)) & 31] ^ 3);
        } else if bank_type == 2 {
            let v_idx = 0x7500 + ((tile_y.wrapping_sub(1)) & 31) + 32 * (tile_x / 6);
            let shift = (5 - (tile_x % 6)) * 2;
            let bank = (usize::from(vram_low[v_idx] >> shift) & 3) ^ 3;
            code += 0x1000 * bank;
        }

        let raw_off = (code << 5) | py;
        let base = if is_pow2 { raw_off & addr_mask } else { raw_off % s_len };
        if base + 24 >= s_len {
            continue;
        }
        let b0 = s_tiles[base + 16];
        let b1 = s_tiles[base + 24];
        let b2 = s_tiles[base];
        let b3 = s_tiles[base + 8];
        if (b0 | b1 | b2 | b3) == 0 {
            continue;
        }
        let pal_base = usize::from(entry >> 12) * 16;
        let pal_slice = &fix_pal[pal_base..pal_base + 16];
        let dst = &mut row_px[tile_x * 8..tile_x * 8 + 8];
        let pixels = [
            usize::from(b0 & 0x0F),
            usize::from(b0 >> 4),
            usize::from(b1 & 0x0F),
            usize::from(b1 >> 4),
            usize::from(b2 & 0x0F),
            usize::from(b2 >> 4),
            usize::from(b3 & 0x0F),
            usize::from(b3 >> 4),
        ];
        for (x, p) in pixels.into_iter().enumerate() {
            if p != 0 {
                dst[x] = pal_slice[p];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cd_loadfile_list_reads_bank_immediately_after_nul_then_aligns_offset() {
        let mut c = Console::new();
        // Entry 1: "DEMO.PRG\0" (9 bytes, odd) -> bank at +9 (odd), offset at +10 (even, no pad).
        // Entry 2: "DEMO1.PRG\0" (10 bytes, even) -> bank at +10 (even), pad at +11, offset at +12.
        let list: &[u8] = &[
            b'D', b'E', b'M', b'O', b'.', b'P', b'R', b'G', 0x00, 0x02, 0x00, 0x18, 0x00, 0x00,
            b'D', b'E', b'M', b'O', b'1', b'.', b'P', b'R', b'G', 0x00, 0x01, 0x00, 0x00, 0x1A,
            0x80, 0x00, 0x00, 0xFF,
        ];
        c.work_ram[0x0100..0x0100 + list.len()].copy_from_slice(list);
        let parsed = c.read_cd_file_list(0x0010_0100);
        assert_eq!(
            parsed,
            vec![
                ("DEMO.PRG".to_string(), 2, 0x0018_0000),
                ("DEMO1.PRG".to_string(), 1, 0x001A_8000),
            ]
        );
    }

    #[test]
    fn cd_video_control_registers_follow_active_low_disable_and_active_high_enable() {
        let mut c = Console::new();
        c.write_cd_reg_word(0x00FF_0110, 1); // REG_DISBLSPR = 1 -> sprites off
        assert!(!c.lspc.sprites_enabled);
        c.write_cd_reg_word(0x00FF_0110, 0); // REG_DISBLSPR = 0 -> sprites on
        assert!(c.lspc.sprites_enabled);
        c.write_cd_reg_word(0x00FF_0114, 1); // REG_DISBLFIX = 1 -> fix off
        assert!(!c.lspc.fix_enabled);
        c.write_cd_reg_word(0x00FF_0114, 0); // REG_DISBLFIX = 0 -> fix on
        assert!(c.lspc.fix_enabled);
        c.write_cd_reg_word(0x00FF_0118, 0); // REG_ENVIDEO = 0 -> video off
        assert!(!c.lspc.video_enabled);
        c.write_cd_reg_word(0x00FF_0118, 1); // REG_ENVIDEO = 1 -> video on
        assert!(c.lspc.video_enabled);
    }

    #[test]
    fn mess_out_executes_direct_and_pointer_vram_commands_and_respects_busy_flag() {
        let mut c = Console::new();
        // Put a command list at $101000:
        //   Cmd 1 ($0001, $15FF): byte mode, upper=$15, end code=$FF
        //   Cmd 2 ($2002): VRAM_MOD = $20
        //   Cmd 3 ($0003, $7104): VRAM_ADDR = $7104
        //   Cmd 7 ($0007): inline bytes "HI" + $FF + $00 pad
        //   Cmd C ($030C, $152A): repeat $152A three times
        //   Cmd 0 ($0000): end
        let list: &[u8] = &[
            0x00, 0x01, 0x15, 0xFF, 0x20, 0x02, 0x00, 0x03, 0x71, 0x04, 0x00, 0x07, b'H', b'I',
            0xFF, 0x00, 0x03, 0x0C, 0x15, 0x2A, 0x00, 0x00,
        ];
        c.work_ram[0x1000..0x1000 + list.len()].copy_from_slice(list);
        // Queue pointer $00101000 in BIOS_MESS_BUFFER ($10FF00), set BIOS_MESS_POINT ($10FDBE) = $10FF04.
        c.poke_long_68k(0x0010_FF00, 0x0010_1000);
        c.poke_long_68k(0x0010_FDBE, 0x0010_FF04);

        // When BIOS_MESS_BUSY ($10FDC2) is non-zero, MESS_OUT must leave the buffer untouched.
        c.work_ram[0xFDC2] = 1;
        c.execute_mess_out();
        assert_eq!(c.peek_long_68k(0x0010_FDBE), 0x0010_FF04);
        assert_eq!(c.lspc.vram_low[0x7104], 0);

        // Clear busy flag and execute: VRAM tiles should be written and BIOS_MESS_POINT reset to $10FF00.
        c.work_ram[0xFDC2] = 0;
        c.execute_mess_out();
        assert_eq!(c.peek_long_68k(0x0010_FDBE), 0x0010_FF00);
        assert_eq!(c.lspc.vram_low[0x7104], 0x1500 | u16::from(b'H'));
        assert_eq!(c.lspc.vram_low[0x7124], 0x1500 | u16::from(b'I'));
        assert_eq!(c.lspc.vram_low[0x7144], 0x152A);
        assert_eq!(c.lspc.vram_low[0x7164], 0x152A);
        assert_eq!(c.lspc.vram_low[0x7184], 0x152A);
    }

    #[test]
    fn mvs_bios_routines_match_observed_boundary_contract() {
        let mut c = Console::new();
        // Run BIOS boot sequence with a minimal valid Neo Geo cartridge header.
        let mut p1 = vec![0u8; 0x1000];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0099u16.to_be_bytes());
        // DIP table pointer at $116/$11A/$11E -> $0200 (zeroed 32 bytes).
        for off in [0x116usize, 0x11A, 0x11E] {
            p1[off..off + 4].copy_from_slice(&0x0000_0200u32.to_be_bytes());
        }
        // Vectors: USER ($122) -> JMP $C00444 (SYSTEM_RETURN) on Init, spin on Demo.
        // At $0300: TST.B $10FDAE; BNE $0310; JMP $C00444; $0310: MOVE.B #1,$10FE8C; BRA $0310
        p1[0x122..0x128].copy_from_slice(&[0x4E, 0xF9, 0x00, 0x00, 0x03, 0x00]);
        // VBlank (Level 1 autovector, vector 25 at $0064) -> $C00438 (SYSTEM_INT1)
        p1[0x064..0x068].copy_from_slice(&0x00C0_0438u32.to_be_bytes());
        // $0300: TST.B ($10FDAE).L; BNE.S +6; JMP $C00444; MOVE.W #$2000,SR; BRA.S -2
        let prog: &[u8] = &[
            0x4A, 0x39, 0x00, 0x10, 0xFD, 0xAE, 0x66, 0x06, 0x4E, 0xF9, 0x00, 0xC0, 0x04, 0x44,
            0x46, 0xFC, 0x20, 0x00, 0x60, 0xFE,
        ];
        p1[0x300..0x300 + prog.len()].copy_from_slice(prog);
        let mut neo = vec![0u8; 0x1000 + p1.len()];
        neo[0..3].copy_from_slice(b"NEO");
        neo[4..8].copy_from_slice(&(p1.len() as u32).to_le_bytes());
        neo[0x1000..].copy_from_slice(&p1);
        c.load_cartridge(&neo).unwrap();

        // Step 4 frames so BIOS RAM/VRAM init completes and enters cartridge USER(2).
        for _ in 0..4 {
            c.step_frame([Pad::default(); 2]);
        }
        assert_eq!(c.peek_byte_68k(0x0010_FD82), 0x80, "BIOS_MVS_FLAG must be $80 on MVS");
        assert_eq!(c.peek_byte_68k(0x0010_FCEF), 0xFF, "FIX_CLEAR must set $10FCEF = $FF");
        assert_eq!(c.lspc.vram_low[0x7000], 0x0020, "FIX_CLEAR col 0 must be $0020");
        assert_eq!(c.lspc.vram_low[0x7020], 0x00FF, "FIX_CLEAR visible cols must be $00FF");
        assert_eq!(c.lspc.vram_low[0x74E0], 0x0020, "FIX_CLEAR col 39 must be $0020");
        assert_eq!(c.lspc.vram_high[0x0400], 0xBE00, "LSP_1st SCB4 must be $BE00");

        let before_cnt = c.peek_byte_68k(0x0010_FE8B);
        c.poke_byte_68k(0x0010_FE8C, 1);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_FE8C), 0, "SYSTEM_INT1 must clear $10FE8C");
        assert_eq!(
            c.peek_byte_68k(0x0010_FE8B),
            before_cnt.wrapping_add(1),
            "SYSTEM_INT1 must increment $10FE8B"
        );

        // CARD command 1 on unformatted card must return $81; format (cmd 0) returns $00.
        c.poke_byte_68k(0x0010_FDC4, 1);
        c.execute_card_op();
        assert_eq!(c.peek_byte_68k(0x0010_FDC6), 0x81);
        c.poke_byte_68k(0x0010_FDC4, 0);
        c.execute_card_op();
        assert_eq!(c.peek_byte_68k(0x0010_FDC6), 0x00);
        c.poke_byte_68k(0x0010_FDC4, 1);
        c.execute_card_op();
        assert_eq!(c.peek_byte_68k(0x0010_FDC6), 0x82);

        // Zeroed BIOS_MESS_POINT must be restored to $10FF00 by execute_mess_out.
        c.poke_long_68k(0x0010_FDBE, 0);
        c.execute_mess_out();
        assert_eq!(c.peek_long_68k(0x0010_FDBE), 0x0010_FF00);
    }

    #[test]
    fn cd_bios_vector_26_points_to_jmp_stub_and_upload_zone_masks_flags() {
        let cd_bios = forge_ng_bios::build_cd_bios(1);
        let vec26 =
            u32::from_be_bytes([cd_bios[0x68], cd_bios[0x69], cd_bios[0x6A], cd_bios[0x6B]]);
        assert_eq!(vec26, 0x00C0_0438, "CD BIOS vector 26 must point to SYSTEM_INT1 JMP stub");
        let stub_off = (vec26 - 0x00C0_0000) as usize;
        assert_eq!(
            u16::from_be_bytes([cd_bios[stub_off], cd_bios[stub_off + 1]]),
            0x4EF9,
            "CD BIOS vector 26 target must begin with JMP abs.L ($4EF9)"
        );

        // BIOSF_UPLOAD with BIOS_UPZONE = $13 (low nibble 3 = Z80) must upload to Z80 RAM.
        let mut c = Console::new();
        let cue = "FILE \"t.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
        let disc = forge_disc::Disc::from_cue(cue, |_| {
            Ok(Box::new(std::io::Cursor::new(vec![0u8; 2352 * 20])))
        })
        .unwrap();
        c.media = Media::Cd(Box::new(CdHardware::new(disc).unwrap()));
        c.poke_byte_68k(0x0007_A000, 0xAA);
        c.poke_byte_68k(0x0007_A001, 0x55);
        c.poke_byte_68k(0x0010_FEDA, 0x13); // Z80 with upper flag bit set
        c.poke_byte_68k(0x0010_FEDB, 0x00);
        c.poke_long_68k(0x0010_FEF4, 0x0000_D200);
        c.poke_long_68k(0x0010_FEF8, 0x0007_A000);
        c.poke_long_68k(0x0010_FEFC, 2);
        c.m68k.d[7] = u32::from(forge_ng_bios::cd_svc::UPLOAD);
        c.handle_builtin_bios_service();
        let Media::Cd(cd) = &c.media else { panic!("expected CD media") };
        assert_eq!(&cd.z80_ram[0xD200..0xD202], &[0xAA, 0x55]);
    }

    #[test]
    fn mvs_and_aes_player_start_continue_p2_join_and_credit_deduction() {
        // Minimal synthetic Neo Geo cartridge:
        //   $0064: VBlank -> $C00438 (SYSTEM_INT1 -> calls SYSTEM_IO)
        //   $0122: USER -> JMP $0300 (Init returns via SYSTEM_RETURN; Demo spins with IRQs on)
        //   $0128: PLAYER_START -> JMP $0340:
        //          increments $100000, copies $10FDB4 -> $100001, sets $10FDAF = 2,
        //          sets $10FDB6 = 1 if bit 0 of $10FDB4, $10FDB7 = 1 if bit 1, RTS.
        //   $0134: COIN_SOUND -> RTS ($4E75)
        let mut p1 = vec![0u8; 0x20000];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0042u16.to_be_bytes());
        p1[0x116..0x11A].copy_from_slice(&0x0000_0200u32.to_be_bytes());
        p1[0x11A..0x11E].copy_from_slice(&0x0000_0200u32.to_be_bytes());
        p1[0x11E..0x122].copy_from_slice(&0x0000_0200u32.to_be_bytes());
        p1[0x064..0x068].copy_from_slice(&0x00C0_0438u32.to_be_bytes());
        p1[0x122..0x128].copy_from_slice(&[0x4E, 0xF9, 0x00, 0x00, 0x03, 0x00]);
        p1[0x128..0x12E].copy_from_slice(&[0x4E, 0xF9, 0x00, 0x00, 0x03, 0x40]);
        p1[0x134..0x136].copy_from_slice(&[0x4E, 0x75]); // RTS

        let user_code: &[u8] = &[
            0x4A, 0x39, 0x00, 0x10, 0xFD, 0xAE, // TST.B ($10FDAE).L
            0x66, 0x06, // BNE.S +6
            0x4E, 0xF9, 0x00, 0xC0, 0x04, 0x44, // JMP $C00444 (SYSTEM_RETURN)
            0x46, 0xFC, 0x20, 0x00, // MOVE.W #$2000, SR
            0x60, 0xFE, // BRA.S -2
        ];
        p1[0x300..0x300 + user_code.len()].copy_from_slice(user_code);

        // PLAYER_START handler at $0340:
        //   ADDQ.B #1, ($100000).L
        //   MOVE.B ($10FDB4).L, D0
        //   MOVE.B D0, ($100001).L
        //   MOVE.B #2, ($10FDAF).L
        //   BTST #0, D0; BEQ.S +8; MOVE.B #1, ($10FDB6).L
        //   BTST #1, D0; BEQ.S +8; MOVE.B #1, ($10FDB7).L
        //   RTS
        let ps_code: &[u8] = &[
            0x52, 0x39, 0x00, 0x10, 0x00, 0x00, // ADDQ.B #1, $100000
            0x10, 0x39, 0x00, 0x10, 0xFD, 0xB4, // MOVE.B $10FDB4, D0
            0x13, 0xC0, 0x00, 0x10, 0x00, 0x01, // MOVE.B D0, $100001
            0x13, 0xFC, 0x00, 0x02, 0x00, 0x10, 0xFD, 0xAF, // MOVE.B #2, $10FDAF
            0x08, 0x00, 0x00, 0x00, // BTST #0, D0
            0x67, 0x08, // BEQ.S +8
            0x13, 0xFC, 0x00, 0x01, 0x00, 0x10, 0xFD, 0xB6, // MOVE.B #1, $10FDB6
            0x08, 0x00, 0x00, 0x01, // BTST #1, D0
            0x67, 0x08, // BEQ.S +8
            0x13, 0xFC, 0x00, 0x01, 0x00, 0x10, 0xFD, 0xB7, // MOVE.B #1, $10FDB7
            0x4E, 0x75, // RTS
        ];
        p1[0x340..0x340 + ps_code.len()].copy_from_slice(ps_code);

        let mut neo = vec![0u8; 0x1000 + p1.len()];
        neo[0..3].copy_from_slice(b"NEO");
        neo[4..8].copy_from_slice(&(p1.len() as u32).to_le_bytes());
        neo[0x1000..].copy_from_slice(&p1);

        // --- MVS (USA) ---
        let mut c = Console::new();
        c.set_settings(Settings {
            system: SystemMode::Mvs,
            region: Region::Usa,
            ..Default::default()
        });
        c.load_cartridge(&neo).unwrap();
        for _ in 0..4 {
            c.step_frame([Pad::default(); 2]);
        }

        // 1. P1 Start with 0 credits must NOT call PLAYER_START.
        c.step_frame([Pad(Pad::START), Pad::default()]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_0000), 0, "0 credits must not start on MVS");
        assert_eq!(c.peek_byte_68k(0x0010_FDAF), 1);

        // 2. Insert 2 P1 coins, then press P1 Start -> calls PLAYER_START and deducts 1 credit.
        for _ in 0..2 {
            c.step_frame([Pad(Pad::COIN), Pad::default()]);
            c.step_frame([Pad::default(); 2]);
        }
        assert_eq!(c.mvs_sram[0x0034], 0x02);
        c.step_frame([Pad(Pad::START), Pad::default()]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_0000), 1);
        assert_eq!(c.peek_byte_68k(0x0010_0001), 0x01);
        assert_eq!(c.peek_byte_68k(0x0010_FDAF), 2);
        assert_eq!(c.peek_byte_68k(0x0010_FDB6), 1);
        assert_eq!(c.mvs_sram[0x0034], 0x01, "1 credit must be deducted on P1 start");
        assert_eq!(c.peek_byte_68k(0x0010_FE00), 0x01);

        // 3. Pressing P1 Start while P1 is alive (BIOS_PLAYER_MOD1 == 1) must be ignored.
        c.step_frame([Pad(Pad::START), Pad::default()]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_0000), 1, "P1 Start while alive must not re-start");
        assert_eq!(c.mvs_sram[0x0034], 0x01);

        // 4. P1 dies -> Continue (BIOS_USER_MODE == 2, BIOS_PLAYER_MOD1 == 2) -> P1 Start continues!
        c.poke_byte_68k(0x0010_FDB6, 2);
        c.step_frame([Pad(Pad::START), Pad::default()]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_0000), 2, "P1 Start on Continue must call PLAYER_START");
        assert_eq!(c.peek_byte_68k(0x0010_0001), 0x01);
        assert_eq!(c.peek_byte_68k(0x0010_FDB6), 1);
        assert_eq!(c.mvs_sram[0x0034], 0x00, "Continue must deduct 1 credit");

        // 5. P2 inserts a coin and presses P2 Start mid-game -> P2 joins and deducts P2 credit.
        c.step_frame([Pad::default(), Pad(Pad::COIN)]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.mvs_sram[0x0035], 0x01);
        c.step_frame([Pad::default(), Pad(Pad::START)]);
        c.step_frame([Pad::default(); 2]);
        assert_eq!(c.peek_byte_68k(0x0010_0000), 3, "P2 mid-game join must call PLAYER_START");
        assert_eq!(c.peek_byte_68k(0x0010_0001), 0x02);
        assert_eq!(c.peek_byte_68k(0x0010_FDB7), 1);
        assert_eq!(c.mvs_sram[0x0035], 0x00);

        // --- AES (free play) ---
        let mut aes = Console::new();
        aes.set_settings(Settings {
            system: SystemMode::Aes,
            region: Region::Usa,
            ..Default::default()
        });
        aes.load_cartridge(&neo).unwrap();
        for _ in 0..4 {
            aes.step_frame([Pad::default(); 2]);
        }
        aes.step_frame([Pad(Pad::START), Pad::default()]);
        aes.step_frame([Pad::default(); 2]);
        assert_eq!(aes.peek_byte_68k(0x0010_0000), 1, "AES free play must start with 0 credits");
        // Alive P1 Start must not call PLAYER_START (games read BIOS_STATCHANGE to pause).
        aes.step_frame([Pad(Pad::START), Pad::default()]);
        aes.step_frame([Pad::default(); 2]);
        assert_eq!(aes.peek_byte_68k(0x0010_0000), 1);
        // Continue on AES must call PLAYER_START.
        aes.poke_byte_68k(0x0010_FDB6, 2);
        aes.step_frame([Pad(Pad::START), Pad::default()]);
        aes.step_frame([Pad::default(); 2]);
        assert_eq!(aes.peek_byte_68k(0x0010_0000), 2);
    }

    #[test]
    fn hardware_limits_live_toggle_scales_68k_cycles_while_keeping_audio_and_state_intact() {
        let mut c = Console::new();
        assert_eq!(c.hardware_limits(), HardwareLimits::default());

        // Step one frame at stock 1x speed.
        let cyc0 = c.m68k.cycles();
        c.step_frame([Pad::default(); 2]);
        let stock_cycles = c.m68k.cycles() - cyc0;
        let stock_audio_len = c.audio_samples().len();
        assert!(stock_cycles >= M68K_CYCLES_PER_FRAME);
        assert!(stock_cycles < M68K_CYCLES_PER_FRAME + 200);

        // Live-toggle to 4x effective 68k (stock active lines + 3x extra VBlank cycles) + uncapped sprites.
        let turbo = HardwareLimits {
            m68k_cycles_per_line: M68K_CYCLES_PER_LINE,
            m68k_extra_vblank_cycles: M68K_CYCLES_PER_FRAME * 3,
            max_sprites_per_line: MAX_SPRITES,
        };
        c.set_hardware_limits(turbo);
        let cyc1 = c.m68k.cycles();
        c.step_frame([Pad::default(); 2]);
        let turbo_cycles = c.m68k.cycles() - cyc1;
        let turbo_audio_len = c.audio_samples().len();
        assert!(turbo_cycles >= M68K_CYCLES_PER_FRAME * 4);
        assert!(turbo_cycles < M68K_CYCLES_PER_FRAME * 4 + 200);
        // Audio sample rate stays locked at 1x native speed (~44,100 / 59.1856 stereo pairs).
        assert!(
            turbo_audio_len.abs_diff(stock_audio_len) <= 4,
            "audio sample count must stay 1x under 68k overclock ({turbo_audio_len} vs {stock_audio_len})"
        );

        // Loading a savestate preserves the active HardwareLimits override.
        let saved = c.save_state();
        c.set_hardware_limits(HardwareLimits::default());
        assert!(c.load_state(&saved).is_ok());
        assert_eq!(c.hardware_limits(), HardwareLimits::default());
        c.set_hardware_limits(turbo);
        assert!(c.load_state(&saved).is_ok());
        assert_eq!(c.hardware_limits(), turbo);
    }

    #[test]
    fn free_play_dip_and_memcard_insertion_reflect_on_hardware_registers() {
        let mut c = Console::new();
        assert!(!c.settings.free_play);
        assert!(!c.settings.service_mode);
        assert!(c.settings.memcard_inserted);

        // Stock MVS hardware DIP register ($300001) and REG_SYSTYPE ($300081) read 0xFF.
        // Free Play clears DIP bit 6; Service / Test Mode clears DIP bit 0 and $300081 bit 7.
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0001, 0), 0xFF);
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0081, 0), 0xFF);
        assert_eq!(c.read_status_b() & 0x30, 0x00);

        c.settings.free_play = true;
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0001, 0), 0xBF);
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0081, 0), 0xFF);

        c.settings.service_mode = true;
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0001, 0), 0xBE);
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0081, 0), 0x7F);

        // AES mode does not expose MVS DIP switches or test switch.
        c.settings.system = SystemMode::Aes;
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0001, 0), 0xFF);
        assert_eq!(M68kView { console: &mut c }.read_byte(0x0030_0081, 0), 0xFF);
        c.settings.system = SystemMode::Mvs;

        // Removing the memory card sets status bits 5..4 to 11 and returns $80 from CARD op.
        c.settings.memcard_inserted = false;
        assert_eq!(c.read_status_b() & 0x30, 0x30);
        c.poke_byte_68k(0x0010_FDC4, 0); // CARD format
        c.execute_card_op();
        assert_eq!(c.peek_byte_68k(0x0010_FDC6), 0x80);
    }

    #[test]
    fn soft_dip_overrides_patch_difficulty_and_blood_from_cartridge_table() {
        let mut c = Console::new();
        // Build a synthetic soft DIP table in work RAM at $102000 and point USA header ($00011A)
        // via CD/RAM-backed peek. Use a tiny cartridge P-ROM image mapped at $000000.
        let mut p_rom = vec![0u8; 0x1000];
        let table_off = 0x0400usize;
        p_rom[0x011A..0x011E].copy_from_slice(&(table_off as u32).to_be_bytes());
        // 16-byte title + 6 special bytes
        p_rom[table_off..table_off + 16].copy_from_slice(b"TEST GAME       ");
        // Standard DIP 0: default=3 (Level 4), count=8 -> 0x38
        // Standard DIP 1: default=0 (ON), count=2 -> 0x02
        p_rom[table_off + 22] = 0x38;
        p_rom[table_off + 23] = 0x02;
        let mut cur = table_off + 32;
        let mut push12 = |s: &[u8; 12]| {
            p_rom[cur..cur + 12].copy_from_slice(s);
            cur += 12;
        };
        push12(b"DIFFICULTY  ");
        push12(b"LEVEL-1     ");
        push12(b"LEVEL-2     ");
        push12(b"LEVEL-3     ");
        push12(b"LEVEL-4     ");
        push12(b"LEVEL-5     ");
        push12(b"LEVEL-6     ");
        push12(b"LEVEL-7     ");
        push12(b"LEVEL-8     ");
        push12(b"BLOOD       ");
        push12(b"ON          ");
        push12(b"OFF         ");

        let cart = Cartridge {
            title_id: "test".into(),
            board: Board::Standard,
            scheme: CartScheme::Standard,
            side: ngemu_cart_prot::DecryptSideData::default(),
            fix_bank_type: 0,
            shortname: None,
            ngh_id: 0x0001,
            p_rom,
            s_rom: Vec::new(),
            m_rom: Vec::new(),
            c_tiles: Vec::new(),
            v_rom_a: Vec::new(),
            v_rom_b: Vec::new(),
        };
        c.media = Media::Cart(Arc::new(cart));
        c.bios_vectors = false;
        c.work_ram[0xFD8A] = 3; // Level 4
        c.work_ram[0xFD8B] = 0; // Blood ON

        // Defaults leave soft DIP RAM untouched.
        c.apply_soft_dip_overrides();
        assert_eq!(c.work_ram[0xFD8A], 3);
        assert_eq!(c.work_ram[0xFD8B], 0);

        // Override to Level 8 + Blood Off.
        c.settings.difficulty = Difficulty::Level8;
        c.settings.blood_violence = BloodViolence::Off;
        c.apply_soft_dip_overrides();
        assert_eq!(c.work_ram[0xFD8A], 7);
        assert_eq!(c.work_ram[0xFD8B], 1);
    }

    #[test]
    fn banked_fix_mode_2_selects_tile_group_bank_from_vram_7500() {
        let mut s_tiles = vec![0u8; 0x8_0000]; // 512 KiB (4 banks of 4,096 tiles)
        // Put solid color index 1 pixels in row 0 of tile 0 in bank 2 (code 0x2000).
        let tile_off = 0x2000usize * 32;
        s_tiles[tile_off + 16] = 0x11; // pixels 0..1 = index 1
        let mut vram = [0u16; 0x8000];
        // Screen tile (0, 0) corresponds to tile_y = 2, VRAM col-major $7000 + 2.
        vram[0x7002] = 0x0000; // palette 0, tile code 0
        // Mode 2 index for (tile_x=0, tile_y=2): $7500 + ((2 - 1) & 31) + 0 = $7501.
        // Column 0 uses bits 11..10 (shift 10). Desired bank 2 is XOR'd with 3 => raw bits 1.
        vram[0x7501] = 1 << 10;
        let mut pal = [0u16; 0x1000];
        pal[1] = 0x4F00; // bright red (R=31, G=0, B=0, dark=0)
        let mut row = [0u8; SCREEN_WIDTH * 4];
        render_banked_fix_line(0, &mut row, &vram, &s_tiles, 2, &pal, false);
        assert_eq!(&row[0..4], &neo_color_to_rgba(0x4F00, false));
    }

    #[test]
    fn cart_prot_savestate_roundtrips_under_ngem_v3() {
        let mut c = Console::new();
        let side = ngemu_cart_prot::DecryptSideData::default();
        c.cart_prot =
            CartProt::from_scheme(CartScheme::Sma(ngemu_cart_prot::SmaVariant::Kof2000), &side);
        c.has_cart_prot = true;
        // Advance KOF 2000 SMA LFSR RNG once by reading $2FFFD8.
        let r0 = c.cart_prot.read_bank_word(0x2F_FFD8, |_| 0, |_| 0);
        assert_eq!(r0, Some(0x2345));

        let saved = c.save_state();
        let mut restored = Console::new();
        restored.cart_prot =
            CartProt::from_scheme(CartScheme::Sma(ngemu_cart_prot::SmaVariant::Kof2000), &side);
        restored.has_cart_prot = true;
        restored.load_state(&saved).expect("v3 load");

        let next_orig = c.cart_prot.read_bank_word(0x2F_FFD8, |_| 0, |_| 0);
        let next_restored = restored.cart_prot.read_bank_word(0x2F_FFD8, |_| 0, |_| 0);
        assert_eq!(next_orig, next_restored);
        assert_ne!(next_orig, r0);
    }
}
