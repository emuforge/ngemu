//! SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) emulator core.
//!
//! Written from public hardware documentation and tests under MPL-2.0, with
//! built-in MVS/AES and Neo Geo CD BIOS, SFIX font, SM1 sound driver, and
//! mathematically generated L0 vertical shrink table replacements.

#![forbid(unsafe_code)]

pub mod cartridge;
pub mod cd;
pub mod console;
pub mod input;
pub mod rtc;

pub use cartridge::{Board, Cartridge};
pub use cd::CdHardware;
pub use console::{
    AUDIO_SAMPLE_RATE, BloodViolence, CdModel, CdSpeed, Console, Difficulty, FRAME_RATE,
    HardwareLimits, M68K_CYCLES_PER_FRAME, M68K_CYCLES_PER_LINE, MASTER_CLOCK_HZ, Media, Region,
    Settings, SystemMode,
};
pub use forge_ng_video::{MAX_SPRITES, MAX_SPRITES_PER_LINE, SCREEN_HEIGHT, SCREEN_WIDTH};
pub use input::Pad;

#[cfg(test)]
mod tests {
    use super::*;
    use forge_state::{StateIo, Stateful};

    #[test]
    fn two_consoles_are_turned_on_alike_by_default() {
        let a = Console::new();
        let b = Console::new();
        assert_eq!(a.settings, b.settings);
        assert_eq!(a.m68k.pc, b.m68k.pc);
        assert_eq!(a.framebuffer(), b.framebuffer());
    }

    #[test]
    fn console_state_roundtrip_is_deterministic() {
        let mut c = Console::new();
        c.work_ram[0x1234] = 0x5A;
        c.mvs_sram[0x0042] = 0xA5;
        c.step_frame([Pad::default(); 2]);

        let mut io = StateIo::save();
        c.state(&mut io);
        let bytes = io.into_bytes();

        let mut restored = Console::new();
        let mut io = StateIo::load(bytes);
        restored.state(&mut io);
        assert!(io.failed().is_none(), "load failed: {:?}", io.failed());
        assert_eq!(restored.work_ram[0x1234], 0x5A);
        assert_eq!(restored.mvs_sram[0x0042], 0xA5);
        assert_eq!(restored.m68k.cycles(), c.m68k.cycles());
    }
}
