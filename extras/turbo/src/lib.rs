//! Optional Turbo Mode extra for `ngemu`: live-toggleable **No Lag** mode.
//!
//! Backed by `forge-extra-speed` while keeping `ngemu-turbo`'s setting name
//! (`"cpu_speed"`), menu choices (`"Accurate"` / `"No Lag"`), and [`profile`]
//! helper 100% backward-compatible.
//!
//! Defaults to **Accurate** (stock hardware) so the core behaves identically
//! unless the player opts in.

#![forbid(unsafe_code)]

pub use forge_extra_speed::{
    NO_LAG_CHOICES as CHOICES, NoLag, SETTING_LABEL, SETTING_NAME, TurboProfile, profile,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accurate_returns_stock_hardware_limits() {
        let p = profile(false, 768, 202_752, 96, 381);
        assert_eq!(p.m68k_cycles_per_line, 768);
        assert_eq!(p.extra_vblank_cycles, 0);
        assert_eq!(p.max_sprites_per_line, 96);
    }

    #[test]
    fn no_lag_adds_vblank_cpu_headroom_and_uncaps_sprites() {
        let p = profile(true, 768, 202_752, 96, 381);
        assert_eq!(p.m68k_cycles_per_line, 768);
        assert_eq!(p.extra_vblank_cycles, 202_752);
        assert_eq!(p.max_sprites_per_line, 381);
    }
}
