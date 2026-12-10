//! NEC uPD4990A serial real-time clock (MVS calendar chip).
//!
//! Source: NEC uPD4990A data sheet and NeoGeo Development Wiki
//! (`wiki.neogeodev.org`), "UPD4990A".
//!
//! Deterministic: starts at 1995-01-01 12:00:00 and advances strictly from
//! emulated frame count rather than the host wall clock.

use forge_state::{StateIo, Stateful};

/// NEC uPD4990A serial RTC state.
#[derive(Debug, Clone)]
pub struct Upd4990a {
    /// 4-bit command register (0=hold, 1=shift, 2=time set, 3=time read, 4..=7=TP rate).
    pub command: u8,
    /// 4-bit incoming command shift register (for 3-bit / 4-bit serial commands).
    pub cmd_shift: u8,
    /// 48-bit BCD time shift register (sec, min, hour, day, dow/month, year).
    pub shift_reg: u64,
    /// Previous CLK line state for rising-edge detection.
    pub prev_clk: bool,
    /// Previous STB line state for rising-edge detection.
    pub prev_stb: bool,
    /// Current DATA_OUT bit (`$320001` bit 7).
    pub data_out: bool,
    /// Current TP pulse bit (`$320001` bit 6).
    pub tp: bool,
    /// Emulated seconds elapsed since deterministic epoch (1995-01-01 12:00:00).
    pub seconds: u32,
    /// Sub-second frame accumulator (ticks every 60 frames).
    pub sub_frames: u8,
}

impl Default for Upd4990a {
    fn default() -> Self {
        Self::new()
    }
}

impl Upd4990a {
    /// Create a newly reset uPD4990A at 1995-01-01 12:00:00.
    pub const fn new() -> Self {
        Self {
            command: 0,
            cmd_shift: 0,
            shift_reg: 0,
            prev_clk: false,
            prev_stb: false,
            data_out: false,
            tp: false,
            seconds: 12 * 3600,
            sub_frames: 0,
        }
    }

    /// Advance the deterministic clock by one video frame (~1/60 s).
    pub fn step_frame(&mut self) {
        self.tp = !self.tp;
        self.sub_frames += 1;
        if self.sub_frames >= 60 {
            self.sub_frames = 0;
            self.seconds = (self.seconds + 1) % 86400;
        }
    }

    /// Handle a 68000 write to `REG_RTCCTRL` (`$380051`):
    /// bit 2 = STB, bit 1 = CLK, bit 0 = DATA_IN.
    pub fn write_ctrl(&mut self, val: u8) {
        let data = (val & 0x01) != 0;
        let clk = (val & 0x02) != 0;
        let stb = (val & 0x04) != 0;

        if clk && !self.prev_clk {
            // Rising edge of CLK: shift in command bit (or shift time register in mode 1).
            if self.command == 1 {
                self.data_out = (self.shift_reg & 1) != 0;
                self.shift_reg = (self.shift_reg >> 1) | (u64::from(data) << 47);
            } else {
                self.cmd_shift = (self.cmd_shift >> 1) | (u8::from(data) << 3);
            }
        }

        if stb && !self.prev_stb {
            // Rising edge of STB: latch command.
            self.command = self.cmd_shift & 0x0F;
            if self.command == 3 {
                // Time read: latch current BCD time into 48-bit shift register.
                self.shift_reg = self.encode_bcd_time();
                self.data_out = (self.shift_reg & 1) != 0;
            }
        }

        self.prev_clk = clk;
        self.prev_stb = stb;
    }

    fn encode_bcd_time(&self) -> u64 {
        let to_bcd = |v: u32| -> u64 { u64::from(((v / 10) << 4) | (v % 10)) };
        let sec = to_bcd(self.seconds % 60);
        let min = to_bcd((self.seconds / 60) % 60);
        let hour = to_bcd((self.seconds / 3600) % 24);
        let day = to_bcd(1);
        let month_dow = 0x10u64; // Month 1 (Jan) in high nibble, Sunday (0) in low nibble
        let year = 0x95u64; // 1995
        sec | (min << 8) | (hour << 16) | (day << 24) | (month_dow << 32) | (year << 40)
    }
}

impl Stateful for Upd4990a {
    fn state(&mut self, io: &mut StateIo) {
        io.section(*b"RTC ", 1, |io, _| {
            self.command.state(io);
            self.cmd_shift.state(io);
            self.shift_reg.state(io);
            self.prev_clk.state(io);
            self.prev_stb.state(io);
            self.data_out.state(io);
            self.tp.state(io);
            self.seconds.state(io);
            self.sub_frames.state(io);
        });
    }
}
