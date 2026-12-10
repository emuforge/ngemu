//! Optional Turbo Mode extra for `ngemu`: live-toggleable **No Lag** mode.
//!
//! When enabled, injects an additional frame's worth of 68000 cycles during
//! VSync (`+1x` = `2x` effective CPU throughput per frame) while keeping all
//! 224 active visible scanlines at exact stock 12 MHz (`768` cycles/line) so
//! mid-screen raster splits, Z80/YM2610 audio handshakes, and boot-time
//! hardware timing checks stay intact, and lifts the LSPC2 per-scanline sprite
//! cap from 96 up to all 381 hardware sprite slots.
//!
//! Defaults to **Accurate** (stock hardware) so the core behaves identically
//! unless the player opts in.

#![forbid(unsafe_code)]

/// Setting key in `settings.txt`, CLI/control channel, and libretro options.
pub const SETTING_NAME: &str = "cpu_speed";
/// Human-readable label shown in the overlay menu.
pub const SETTING_LABEL: &str = "CPU Speed";
/// Menu choices (`0` = stock hardware, `1` = No Lag).
pub const CHOICES: [&str; 2] = ["Accurate", "No Lag"];

/// Computed hardware limits for a chosen mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurboProfile {
    /// Main CPU cycles per active scanline (`768` at stock 12 MHz).
    pub m68k_cycles_per_line: u64,
    /// Extra main CPU cycles injected during VSync (`0` on stock hardware).
    pub m68k_extra_vblank_cycles: u64,
    /// Maximum sprites per scanline to apply.
    pub max_sprites_per_line: usize,
}

/// Resolve the active hardware limits from the `no_lag` toggle and stock constants.
#[must_use]
pub const fn profile(
    no_lag: bool,
    stock_cycles_per_line: u64,
    stock_cycles_per_frame: u64,
    stock_sprites_per_line: usize,
    max_sprites: usize,
) -> TurboProfile {
    if no_lag {
        TurboProfile {
            m68k_cycles_per_line: stock_cycles_per_line,
            m68k_extra_vblank_cycles: stock_cycles_per_frame,
            max_sprites_per_line: max_sprites,
        }
    } else {
        TurboProfile {
            m68k_cycles_per_line: stock_cycles_per_line,
            m68k_extra_vblank_cycles: 0,
            max_sprites_per_line: stock_sprites_per_line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accurate_returns_stock_hardware_limits() {
        let p = profile(false, 768, 202_752, 96, 381);
        assert_eq!(p.m68k_cycles_per_line, 768);
        assert_eq!(p.m68k_extra_vblank_cycles, 0);
        assert_eq!(p.max_sprites_per_line, 96);
    }

    #[test]
    fn no_lag_adds_vblank_cpu_headroom_and_uncaps_sprites() {
        let p = profile(true, 768, 202_752, 96, 381);
        assert_eq!(p.m68k_cycles_per_line, 768);
        assert_eq!(p.m68k_extra_vblank_cycles, 202_752);
        assert_eq!(p.max_sprites_per_line, 381);
    }
}
