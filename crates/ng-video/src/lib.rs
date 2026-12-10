//! SNK Neo Geo LSPC / LSPC2 video processor.
//!
//! # Sources
//!
//! - NeoGeo Development Wiki (`wiki.neogeodev.org`): "LSPC2", "Display timing",
//!   "Sprites", "Sprite shrinking", "Sprite graphics format", "Fix layer",
//!   "Fix graphics format", "Palettes", "L0 ROM", and "Memory mapped registers".
//!
//! # Display geometry & timing
//!
//! - Pixel clock: 6 MHz (`24 MHz / 4`), 384 pixels (768 68000 cycles) per scanline.
//! - 264 scanlines per NTSC frame:
//!   - Scanlines `0..8` (hardware counter `$0F8..=$0FF`): VSync
//!   - Scanlines `8..24` (hardware counter `$100..=$10F`): Top border (16 lines)
//!   - Scanlines `24..248` (hardware counter `$110..=$1EF`): Active display (224 lines)
//!   - Scanlines `248..264` (hardware counter `$1F0..=$1FF`): Bottom border (16 lines)
//! - Active framebuffer output: `320 × 224` RGBA8888 (the full 40×28 visible fix
//!   columns / 320 sprite pixels; most CRT games keep critical HUD inside the
//!   center 304×224 safe area).

#![forbid(unsafe_code)]

pub mod palette;
pub mod shrink;
mod state;

use palette::build_color_lut;
use shrink::{H_SHRINK_COLS, generate_l0_table};

/// Output framebuffer width in pixels (40 fix columns × 8 px).
pub const SCREEN_WIDTH: usize = 320;
/// Output framebuffer height in pixels (28 visible fix rows × 8 px).
pub const SCREEN_HEIGHT: usize = 224;
/// Total scanlines per NTSC frame.
pub const SCANLINES_PER_FRAME: u16 = 264;
/// First active visible scanline index (`0..264` space; hardware `$110`).
pub const FIRST_VISIBLE_SCANLINE: u16 = 24;
/// Exclusive end of active visible scanlines (`0..264` space; hardware `$1F0`).
pub const LAST_VISIBLE_SCANLINE: u16 = FIRST_VISIBLE_SCANLINE + SCREEN_HEIGHT as u16;
/// Hardware 9-bit raster counter base at scanline 0 (`$0F8`).
pub const RASTER_COUNTER_BASE: u16 = 0x0F8;
/// Maximum sprites evaluated per scanline by LSPC2 hardware.
pub const MAX_SPRITES_PER_LINE: usize = 96;
/// Total sprite slots in VRAM (`0..381`, with sprite 0 normally unused/sticky anchor).
pub const MAX_SPRITES: usize = 381;

/// LSPC2 video processor state, VRAM, palette RAM, and framebuffer.
#[derive(Clone)]
pub struct Lspc2 {
    /// Lower 64 KiB VRAM (`$0000..=$7FFF`, 32,768 words): SCB1 (`$0000..$6FFF`),
    /// Fix map (`$7000..$74FF`), and spare area (`$7500..$7FFF`).
    pub vram_low: Box<[u16; 0x8000]>,
    /// Upper 4 KiB fast VRAM (`$8000..=$87FF`, 2,048 words): SCB2 (`$8000..$81FF`),
    /// SCB3 (`$8200..$83FF`), SCB4 (`$8400..$85FF`).
    pub vram_high: Box<[u16; 0x0800]>,
    /// Two 8 KiB palette banks (4,096 16-bit colors each: 256 palettes × 16 entries).
    pub palette_ram: Box<[[u16; 0x1000]; 2]>,
    /// VRAM address register (`$3C0000`).
    pub vram_addr: u16,
    /// VRAM auto-increment modulo (`$3C0004`, signed 16-bit).
    pub vram_mod: i16,
    /// Buffered word fetched from VRAM at `vram_addr` (`$3C0002` read).
    pub vram_read_buf: u16,
    /// Active palette bank (`0` or `1`, toggled via `$3A000F` / `$3A001F`).
    pub palette_bank: u8,
    /// Global shadow mode (`$3A0001` / `$3A0011`).
    pub shadow: bool,
    /// Auto-animation speed (frames per step minus 1, `REG_LSPCMODE` bits 15..8).
    pub auto_anim_speed: u8,
    /// Auto-animation disabled (`REG_LSPCMODE` bit 3).
    pub auto_anim_disable: bool,
    /// Current 3-bit auto-animation counter (`0..=7`).
    pub auto_anim_counter: u8,
    /// Frame countdown for auto-animation.
    pub auto_anim_frame: u8,
    /// 32-bit raster/pixel timer reload value (`$3C0008` high, `$3C000A` low).
    pub timer_reload: u32,
    /// 32-bit active raster/pixel timer countdown (clocked at 6 MHz pixel clock).
    pub timer_counter: u32,
    /// Timer control bits from `REG_LSPCMODE` bits 7..4:
    /// - bit 7 (`0x80`): reload timer when `REG_TIMERLOW` (`$3C000A`) is written
    /// - bit 6 (`0x40`): reload timer automatically when it hits 0
    /// - bit 5 (`0x20`): reload timer at start of first visible line (`$110`)
    /// - bit 4 (`0x10`): enable timer IRQ
    pub timer_control: u8,
    /// Pending raster timer IRQ (MVS/AES: IPL 2).
    pub timer_irq_pending: bool,
    /// Pending VBlank IRQ (MVS/AES: IPL 1; Neo Geo CD: IPL 2).
    pub vblank_irq_pending: bool,
    /// Current scanline within the 264-line frame (`0..264`).
    pub scanline: u16,
    /// Neo Geo CD video layer enables (always true on MVS/AES).
    pub fix_enabled: bool,
    /// Neo Geo CD sprite layer enable (always true on MVS/AES).
    pub sprites_enabled: bool,
    /// Neo Geo CD master video output enable (always true on MVS/AES).
    pub video_enabled: bool,
    /// True when system SFIX ROM is mapped instead of cartridge S-ROM (`$3A000A`/`$3A001A`).
    pub use_bios_fix: bool,
    /// Generated 64 KiB L0 vertical shrink table.
    l0_table: Box<[u8; 65536]>,
    /// Precomputed normal RGBA color lookup table.
    color_lut: Box<[[u8; 4]; 65536]>,
    /// Precomputed shadow RGBA color lookup table.
    shadow_lut: Box<[[u8; 4]; 65536]>,
    /// Rendered `320 × 224` RGBA8888 framebuffer (`320 * 224 * 4` bytes).
    framebuffer: Box<[u8; SCREEN_WIDTH * SCREEN_HEIGHT * 4]>,
}

impl Default for Lspc2 {
    fn default() -> Self {
        Self::new()
    }
}

impl Lspc2 {
    /// Create a newly powered-on LSPC2 video processor.
    #[must_use]
    pub fn new() -> Self {
        Self {
            vram_low: vec![0u16; 0x8000].into_boxed_slice().try_into().expect("32K words"),
            vram_high: vec![0u16; 0x0800].into_boxed_slice().try_into().expect("2K words"),
            palette_ram: Box::new([[0u16; 0x1000]; 2]),
            vram_addr: 0,
            vram_mod: 1,
            vram_read_buf: 0,
            palette_bank: 0,
            shadow: false,
            auto_anim_speed: 0,
            auto_anim_disable: false,
            auto_anim_counter: 0,
            auto_anim_frame: 0,
            timer_reload: 0,
            timer_counter: 0,
            timer_control: 0,
            timer_irq_pending: false,
            vblank_irq_pending: false,
            scanline: 0,
            fix_enabled: true,
            sprites_enabled: true,
            video_enabled: true,
            use_bios_fix: true,
            l0_table: generate_l0_table(),
            color_lut: build_color_lut(false),
            shadow_lut: build_color_lut(true),
            framebuffer: vec![0u8; SCREEN_WIDTH * SCREEN_HEIGHT * 4]
                .into_boxed_slice()
                .try_into()
                .expect("framebuffer"),
        }
    }

    /// Reset LSPC2 registers and IRQs (leaves VRAM/palette contents intact as on warm reset).
    pub fn reset(&mut self) {
        self.vram_addr = 0;
        self.vram_mod = 1;
        self.vram_read_buf = 0;
        self.palette_bank = 0;
        self.shadow = false;
        self.auto_anim_speed = 0;
        self.auto_anim_disable = false;
        self.auto_anim_counter = 0;
        self.auto_anim_frame = 0;
        self.timer_reload = 0;
        self.timer_counter = 0;
        self.timer_control = 0;
        self.timer_irq_pending = false;
        self.vblank_irq_pending = false;
        self.scanline = 0;
        self.fix_enabled = true;
        self.sprites_enabled = true;
        self.video_enabled = true;
        self.use_bios_fix = true;
    }

    /// Return the rendered `320 × 224 × 4` RGBA8888 framebuffer.
    #[inline(always)]
    pub fn framebuffer(&self) -> &[u8] {
        self.framebuffer.as_slice()
    }

    /// Read a word directly from VRAM (`0x0000..=0x7FFF` lower, `0x8000..=0x87FF` upper).
    #[inline(always)]
    pub fn read_vram(&self, addr: u16) -> u16 {
        if addr < 0x8000 {
            self.vram_low[usize::from(addr)]
        } else {
            self.vram_high[usize::from(addr & 0x07FF)]
        }
    }

    /// Write a word directly to VRAM (`0x0000..=0x7FFF` lower, `0x8000..=0x87FF` upper).
    #[inline(always)]
    pub fn write_vram(&mut self, addr: u16, val: u16) {
        if addr < 0x8000 {
            self.vram_low[usize::from(addr)] = val;
        } else {
            self.vram_high[usize::from(addr & 0x07FF)] = val;
        }
    }

    /// Read a word from the active palette RAM bank (`offset` in `0..4096`).
    #[inline(always)]
    pub fn read_palette(&self, index: usize) -> u16 {
        self.palette_ram[usize::from(self.palette_bank & 1)][index & 0x0FFF]
    }

    /// Write a word to the active palette RAM bank (`offset` in `0..4096`).
    #[inline(always)]
    pub fn write_palette(&mut self, index: usize, val: u16) {
        self.palette_ram[usize::from(self.palette_bank & 1)][index & 0x0FFF] = val;
    }

    /// Read an LSPC2 memory-mapped register (`$3C0000..=$3C000F`, masked by `addr & 0xE`).
    pub fn read_register(&self, addr: u32) -> u16 {
        match addr & 0xE {
            0x0 | 0x2 => self.vram_read_buf,
            0x4 => self.vram_mod as u16,
            0x6 => {
                // REG_LSPCMODE: bits 15..7 = 9-bit raster counter ($0F8..$1FF),
                // bit 3 = 0 (NTSC), bits 2..0 = auto-animation counter.
                let raster = RASTER_COUNTER_BASE + self.scanline;
                (raster << 7) | u16::from(self.auto_anim_counter & 7)
            }
            _ => 0xFFFF,
        }
    }

    /// Write an LSPC2 memory-mapped register (`$3C0000..=$3C000F`, masked by `addr & 0xE`).
    pub fn write_register(&mut self, addr: u32, val: u16) {
        match addr & 0xE {
            0x0 => {
                // REG_VRAMADDR: set address and prefetch read buffer.
                self.vram_addr = val;
                self.vram_read_buf = self.read_vram(self.vram_addr);
            }
            0x2 => {
                // REG_VRAMRW: write at current address, advance by modulo, refresh read buffer.
                self.write_vram(self.vram_addr, val);
                self.vram_addr = self.vram_addr.wrapping_add(self.vram_mod as u16);
                self.vram_read_buf = self.read_vram(self.vram_addr);
            }
            0x4 => {
                // REG_VRAMMOD
                self.vram_mod = val as i16;
            }
            0x6 => {
                // REG_LSPCMODE:
                // bits 15..8 = auto-anim speed
                // bits 7..4 = timer control (reload on write, reload on 0, reload on line, enable)
                // bit 3 = auto-anim disable
                self.auto_anim_speed = (val >> 8) as u8;
                self.timer_control = (val & 0xF0) as u8;
                self.auto_anim_disable = (val & 0x08) != 0;
            }
            0x8 => {
                // REG_TIMERHIGH
                self.timer_reload = (self.timer_reload & 0x0000_FFFF) | (u32::from(val) << 16);
            }
            0xA => {
                // REG_TIMERLOW
                self.timer_reload = (self.timer_reload & 0xFFFF_0000) | u32::from(val);
                if self.timer_control & 0x80 != 0 {
                    self.timer_counter = self.timer_reload;
                }
            }
            0xC => {
                // REG_IRQACK:
                // bit 2 = acknowledge VBlank IRQ (IPL 1 on cart / IPL 2 on CD)
                // bit 1 = acknowledge Timer / HBlank IRQ (IPL 2 on cart)
                // bit 0 = acknowledge Cold Boot IRQ (handled by bus)
                if val & 0x04 != 0 {
                    self.vblank_irq_pending = false;
                }
                if val & 0x02 != 0 {
                    self.timer_irq_pending = false;
                }
            }
            0xE => {
                // REG_TIMERSTOP (PAL only; ignored in NTSC mode)
            }
            _ => unreachable!(),
        }
    }

    /// Advance the 6 MHz pixel timer by `pixels` cycles (384 pixels per scanline).
    /// Returns true if the timer IRQ became pending during this span.
    pub fn tick_timer(&mut self, pixels: u32) -> bool {
        if self.timer_control & 0x10 == 0 {
            return false;
        }
        if self.timer_counter == 0 {
            return false;
        }
        if pixels >= self.timer_counter {
            self.timer_irq_pending = true;
            if self.timer_control & 0x40 != 0 {
                // Auto-reload mode.
                let over = pixels - self.timer_counter;
                let period = self.timer_reload.saturating_add(1);
                if period > 0 {
                    self.timer_counter = period - (over % period);
                } else {
                    self.timer_counter = 0;
                }
            } else {
                self.timer_counter = 0;
            }
            true
        } else {
            self.timer_counter -= pixels;
            false
        }
    }

    /// Advance LSPC2 by one scanline, rendering it if visible, updating the
    /// raster timer reload, auto-animation counter, and VBlank IRQ.
    ///
    /// - `c_tiles`: decoded sprite ROM/RAM bytes (128 bytes per 16×16 tile,
    ///   quadrant order TR/BR/TL/BL, 4 planar bytes `[bp0, bp1, bp2, bp3]` per 8-pixel row).
    /// - `s_tiles`: active fix layer ROM/RAM bytes (32 bytes per 8×8 tile).
    pub fn step_scanline(&mut self, c_tiles: &[u8], s_tiles: &[u8]) {
        // Reload timer at start of active display if bit 5 is set.
        if self.scanline == FIRST_VISIBLE_SCANLINE && (self.timer_control & 0x20 != 0) {
            self.timer_counter = self.timer_reload;
        }

        if self.scanline >= FIRST_VISIBLE_SCANLINE && self.scanline < LAST_VISIBLE_SCANLINE {
            let y = usize::from(self.scanline - FIRST_VISIBLE_SCANLINE);
            self.render_scanline(y, c_tiles, s_tiles);
        }

        // Advance timer across this scanline (384 pixel clocks at 6 MHz).
        self.tick_timer(384);

        self.scanline += 1;
        if self.scanline == LAST_VISIBLE_SCANLINE {
            // End of active display -> trigger VBlank IRQ.
            self.vblank_irq_pending = true;
            // Advance auto-animation counter once per frame.
            if self.auto_anim_frame == 0 {
                self.auto_anim_frame = self.auto_anim_speed;
                self.auto_anim_counter = self.auto_anim_counter.wrapping_add(1) & 7;
            } else {
                self.auto_anim_frame -= 1;
            }
        }
        if self.scanline >= SCANLINES_PER_FRAME {
            self.scanline = 0;
        }
    }

    /// Render a single active scanline `y` (`0..224`) into the RGBA framebuffer.
    pub fn render_scanline(&mut self, y: usize, c_tiles: &[u8], s_tiles: &[u8]) {
        let lut = if self.shadow { &self.shadow_lut } else { &self.color_lut };
        let pal = &self.palette_ram[usize::from(self.palette_bank & 1)];
        let row_out = &mut self.framebuffer[y * SCREEN_WIDTH * 4..(y + 1) * SCREEN_WIDTH * 4];

        if !self.video_enabled {
            for px in row_out.as_chunks_mut::<4>().0 {
                *px = [0, 0, 0, 0xFF];
            }
            return;
        }

        // Fill scanline with backdrop color at palette address $401FFE (word index 0x0FFF).
        let bg = lut[usize::from(pal[0x0FFF])];
        for px in row_out.as_chunks_mut::<4>().0 {
            *px = bg;
        }

        // 1. Sprite layer (up to 96 active sprites per scanline).
        if self.sprites_enabled && !c_tiles.is_empty() {
            render_sprites_on_line(
                y,
                row_out,
                &self.vram_low,
                &self.vram_high,
                &self.l0_table,
                self.auto_anim_disable,
                self.auto_anim_counter,
                c_tiles,
                pal,
                lut,
            );
        }

        // 2. Fix layer (drawn on top of sprites; 40×28 visible tiles, rows 2..30 of 40×32 map).
        if self.fix_enabled && !s_tiles.is_empty() {
            render_fix_on_line(y, row_out, &self.vram_low, s_tiles, pal, lut);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_sprites_on_line(
    y: usize,
    row_out: &mut [u8],
    vram_low: &[u16; 0x8000],
    vram_high: &[u16; 0x0800],
    l0_table: &[u8; 65536],
    auto_anim_disable: bool,
    auto_anim_counter: u8,
    c_tiles: &[u8],
    pal: &[u16; 0x1000],
    lut: &[[u8; 4]; 65536],
) {
    let total_tiles = c_tiles.len() / 128;
    if total_tiles == 0 {
        return;
    }
    // Scanline in the 256-line coordinate space starting at $100: visible y=0 is line 16.
    let y_in_256 = (y + 16) as u16;

    let mut prev_x: i32 = 0;
    let mut prev_y_pos: u16 = 0;
    let mut prev_v_shrink: u8 = 0xFF;
    let mut prev_h_shrink: u8 = 0x0F;
    let mut prev_height: u8 = 0;
    let mut active_count: usize = 0;

    for s in 0..MAX_SPRITES {
        let scb2 = vram_high[s];
        let scb3 = vram_high[0x200 + s];
        let scb4 = vram_high[0x400 + s];

        let sticky = (scb3 & 0x0040) != 0;
        let h_shrink = ((scb2 >> 8) & 0x0F) as u8;
        let (x_pos, y_pos, v_shrink, height) = if sticky {
            // Sticky sprite chains horizontally to the right of the previous sprite.
            let x = (prev_x + i32::from(prev_h_shrink) + 1) & 0x1FF;
            (x, prev_y_pos, prev_v_shrink, prev_height)
        } else {
            let x = i32::from((scb4 >> 7) & 0x1FF);
            let yp = (scb3 >> 7) & 0x1FF;
            let vs = (scb2 & 0xFF) as u8;
            let h = (scb3 & 0x3F) as u8;
            (x, yp, vs, h)
        };

        prev_x = x_pos;
        prev_y_pos = y_pos;
        prev_v_shrink = v_shrink;
        prev_h_shrink = h_shrink;
        prev_height = height;

        if height == 0 {
            continue;
        }

        // Sprite-relative scanline (0..511): (y_in_256 + (496 - Y)) & 0x1FF.
        let sprite_line = y_in_256.wrapping_add(y_pos) & 0x1FF;

        // Resolve tile index (0..31) and row within tile (0..15) via generated L0 table.
        let (tile_slot, tile_row) = if height >= 33 {
            // Full-height wrapping mode (512-line continuous sprite).
            if sprite_line < 256 {
                let b = l0_table[usize::from(v_shrink) * 256 + usize::from(sprite_line)];
                (usize::from(b >> 4), usize::from(b & 0xF))
            } else {
                let inv = 511 - usize::from(sprite_line);
                let b = l0_table[usize::from(v_shrink) * 256 + inv];
                (usize::from((b >> 4) ^ 31), usize::from((b & 0xF) ^ 15))
            }
        } else {
            // Clipped height mode (1..=32 tiles).
            let (slot, row) = if sprite_line < 256 {
                if usize::from(sprite_line) > usize::from(v_shrink) {
                    continue;
                }
                let b = l0_table[usize::from(v_shrink) * 256 + usize::from(sprite_line)];
                (usize::from(b >> 4), usize::from(b & 0xF))
            } else {
                let inv = 511 - usize::from(sprite_line);
                if inv > usize::from(v_shrink) {
                    continue;
                }
                let b = l0_table[usize::from(v_shrink) * 256 + inv];
                (usize::from((b >> 4) ^ 31), usize::from((b & 0xF) ^ 15))
            };
            if slot >= usize::from(height) {
                continue;
            }
            (slot, row)
        };

        // Hardware limit: 96 active sprites per scanline.
        active_count += 1;
        if active_count > MAX_SPRITES_PER_LINE {
            break;
        }

        // Wrap X into signed range (-16..=495) so sprites partially off the left edge draw.
        let sx = if x_pos >= 0x1F0 { x_pos - 0x200 } else { x_pos };
        let width = usize::from(h_shrink) + 1;
        if sx + width as i32 <= 0 || sx >= SCREEN_WIDTH as i32 {
            continue;
        }

        // Fetch tile entry from SCB1 (`s * 64 + tile_slot * 2`).
        let scb1_off = s * 64 + tile_slot * 2;
        let word0 = vram_low[scb1_off];
        let word1 = vram_low[scb1_off + 1];

        let mut tile_num = usize::from(word0) | (usize::from((word1 >> 4) & 0x0F) << 16);
        if !auto_anim_disable {
            if word1 & 0x0008 != 0 {
                tile_num = (tile_num & !7) | usize::from(auto_anim_counter & 7);
            } else if word1 & 0x0004 != 0 {
                tile_num = (tile_num & !3) | usize::from(auto_anim_counter & 3);
            }
        }
        tile_num %= total_tiles;

        let palette_base = usize::from(word1 >> 8) * 16;
        let h_flip = (word1 & 0x0001) != 0;
        let v_flip = (word1 & 0x0002) != 0;
        let row = if v_flip { 15 - tile_row } else { tile_row };

        // Decode the 16-pixel row from C-ROM/RAM (left half at +64, right half at +0).
        let tile_base = tile_num * 128;
        let left_off = tile_base + 64 + row * 4;
        let right_off = tile_base + row * 4;

        let lp0 = c_tiles[left_off];
        let lp1 = c_tiles[left_off + 1];
        let lp2 = c_tiles[left_off + 2];
        let lp3 = c_tiles[left_off + 3];
        let rp0 = c_tiles[right_off];
        let rp1 = c_tiles[right_off + 1];
        let rp2 = c_tiles[right_off + 2];
        let rp3 = c_tiles[right_off + 3];

        let cols = &H_SHRINK_COLS[usize::from(h_shrink)];
        for (dx, &raw_col) in cols.iter().take(width).enumerate() {
            let px_x = sx + dx as i32;
            if px_x < 0 || px_x >= SCREEN_WIDTH as i32 {
                continue;
            }
            let col = if h_flip { 15 - usize::from(raw_col) } else { usize::from(raw_col) };
            let color_idx = if col < 8 {
                let bit = col;
                ((lp0 >> bit) & 1)
                    | (((lp1 >> bit) & 1) << 1)
                    | (((lp2 >> bit) & 1) << 2)
                    | (((lp3 >> bit) & 1) << 3)
            } else {
                let bit = col - 8;
                ((rp0 >> bit) & 1)
                    | (((rp1 >> bit) & 1) << 1)
                    | (((rp2 >> bit) & 1) << 2)
                    | (((rp3 >> bit) & 1) << 3)
            };
            if color_idx == 0 {
                continue;
            }
            let rgba = lut[usize::from(pal[palette_base + usize::from(color_idx)])];
            let out_off = (px_x as usize) * 4;
            row_out[out_off..out_off + 4].copy_from_slice(&rgba);
        }
    }
}

fn render_fix_on_line(
    y: usize,
    row_out: &mut [u8],
    vram_low: &[u16; 0x8000],
    s_tiles: &[u8],
    pal: &[u16; 0x1000],
    lut: &[[u8; 4]; 65536],
) {
    let total_tiles = s_tiles.len() / 32;
    if total_tiles == 0 {
        return;
    }
    // Visible fix rows are rows 2..30 (top 2 rows = 16px top border).
    let tile_y = (y >> 3) + 2;
    let py = y & 7;

    // Column-pair byte offsets in a 32-byte Neo Geo fix tile:
    // bytes 16..24 = cols 0..1, 24..32 = cols 2..3, 0..8 = cols 4..5, 8..16 = cols 6..7.
    const COL_OFFSETS: [usize; 4] = [16, 24, 0, 8];

    for tile_x in 0..40usize {
        // Fix map at $7000 is stored column-major: 40 columns × 32 rows.
        let entry = vram_low[0x7000 + tile_x * 32 + tile_y];
        let tile_num = usize::from(entry & 0x0FFF) % total_tiles;
        let palette_base = usize::from(entry >> 12) * 16;
        let base = tile_num * 32;

        let out_x0 = tile_x * 8;
        for (pair, &col_off) in COL_OFFSETS.iter().enumerate() {
            let byte = s_tiles[base + col_off + py];
            let left = byte & 0x0F;
            let right = byte >> 4;
            if left != 0 {
                let rgba = lut[usize::from(pal[palette_base + usize::from(left)])];
                let off = (out_x0 + pair * 2) * 4;
                row_out[off..off + 4].copy_from_slice(&rgba);
            }
            if right != 0 {
                let rgba = lut[usize::from(pal[palette_base + usize::from(right)])];
                let off = (out_x0 + pair * 2 + 1) * 4;
                row_out[off..off + 4].copy_from_slice(&rgba);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_state::{StateIo, Stateful};

    #[test]
    fn fix_layer_renders_column_major_tile_with_correct_palette_color() {
        let mut lspc = Lspc2::new();
        // Set palette 0 color 1 to pure red ($0F00 -> r5=30, dark=0 -> r6=61).
        lspc.write_palette(1, 0x0F00);
        // Backdrop = pure black with dark bit ($8000).
        lspc.write_palette(0x0FFF, 0x8000);
        // Place tile 1 with palette 0 at column 0, visible row 0 (VRAM row 2).
        lspc.write_vram(0x7000 + 2, 0x0001);

        // Build 2 fix tiles (64 bytes): tile 1 has pixel (0, 0) = color 1 (cols 0-1 -> offset 16).
        let mut s_tiles = vec![0u8; 64];
        s_tiles[32 + 16] = 0x01; // low nibble = col 0 = color 1

        lspc.render_scanline(0, &[], &s_tiles);
        let fb = lspc.framebuffer();
        // Pixel (0, 0) should be bright red; pixel (1, 0) should be black backdrop.
        assert!(fb[0] > 240 && fb[1] < 10 && fb[2] < 10 && fb[3] == 255);
        assert_eq!(&fb[4..8], &[0, 0, 0, 255]);
    }

    #[test]
    fn sprite_layer_renders_16x16_tile_at_scb3_496_origin() {
        let mut lspc = Lspc2::new();
        lspc.write_palette(16 + 3, 0x00F0); // Palette 1, color 3 = bright green
        lspc.write_palette(0x0FFF, 0x8000); // Backdrop black

        // Sprite 1 at (X=8, Y=0), full shrink ($0FFF), height = 1 tile.
        lspc.write_vram(0x8001, 0x0FFF); // SCB2
        lspc.write_vram(0x8201, (496u16 << 7) | 1); // SCB3: Y=0, height=1
        lspc.write_vram(0x8401, 8u16 << 7); // SCB4: X=8
        // SCB1 sprite 1 tile 0: tile #1, palette 1.
        lspc.write_vram(64, 1);
        lspc.write_vram(65, 1 << 8);

        // Build 2 sprite tiles (256 bytes): tile 1 row 0 left half col 0 = color 3 (bp0=1, bp1=1).
        let mut c_tiles = vec![0u8; 256];
        c_tiles[128 + 64] = 0x01; // bp0 bit 0
        c_tiles[128 + 65] = 0x01; // bp1 bit 0

        lspc.render_scanline(0, &c_tiles, &[]);
        let fb = lspc.framebuffer();
        // Pixel (8, 0) should be bright green.
        let off = 8 * 4;
        assert!(fb[off] < 10 && fb[off + 1] > 240 && fb[off + 2] < 10);
    }

    #[test]
    fn lspc2_state_roundtrip_preserves_vram_palette_and_registers() {
        let mut lspc = Lspc2::new();
        lspc.write_vram(0x1234, 0xBEEF);
        lspc.write_vram(0x8205, 0xCAFE);
        lspc.write_palette(42, 0x0F0F);
        lspc.vram_mod = 32;
        lspc.scanline = 120;
        lspc.timer_reload = 0x0001_2345;
        lspc.timer_counter = 0x0000_0400;

        let mut io = StateIo::save();
        lspc.state(&mut io);
        let bytes = io.into_bytes();

        let mut restored = Lspc2::new();
        let mut io = StateIo::load(bytes);
        restored.state(&mut io);
        assert!(io.failed().is_none());
        assert_eq!(restored.read_vram(0x1234), 0xBEEF);
        assert_eq!(restored.read_vram(0x8205), 0xCAFE);
        assert_eq!(restored.read_palette(42), 0x0F0F);
        assert_eq!(restored.vram_mod, 32);
        assert_eq!(restored.scanline, 120);
        assert_eq!(restored.timer_counter, 0x0000_0400);
    }
}
