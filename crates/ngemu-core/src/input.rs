//! SNK Neo Geo controller input definitions.

/// Active-high button bitmask for a single Neo Geo player port.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pad(pub u16);

impl Pad {
    /// Joystick Up (`REG_P1CNT` bit 0).
    pub const UP: u16 = 1 << 0;
    /// Joystick Down (`REG_P1CNT` bit 1).
    pub const DOWN: u16 = 1 << 1;
    /// Joystick Left (`REG_P1CNT` bit 2).
    pub const LEFT: u16 = 1 << 2;
    /// Joystick Right (`REG_P1CNT` bit 3).
    pub const RIGHT: u16 = 1 << 3;
    /// Button A (`REG_P1CNT` bit 4).
    pub const A: u16 = 1 << 4;
    /// Button B (`REG_P1CNT` bit 5).
    pub const B: u16 = 1 << 5;
    /// Button C (`REG_P1CNT` bit 6).
    pub const C: u16 = 1 << 6;
    /// Button D (`REG_P1CNT` bit 7).
    pub const D: u16 = 1 << 7;
    /// Start button (`REG_STATUS_B` bit 0 / bit 2).
    pub const START: u16 = 1 << 8;
    /// Select (AES/CD) or Coin (MVS).
    pub const SELECT: u16 = 1 << 9;
    /// MVS Coin insert (dedicated button in addition to Select in MVS mode).
    pub const COIN: u16 = 1 << 10;
    /// MVS Service button.
    pub const SERVICE: u16 = 1 << 11;

    /// Active-low hardware byte for `REG_P1CNT` / `REG_P2CNT`.
    #[inline(always)]
    pub const fn cnt_byte(self) -> u8 {
        !(self.0 as u8)
    }

    /// True if Start is pressed.
    #[inline(always)]
    pub const fn start(self) -> bool {
        (self.0 & Self::START) != 0
    }

    /// True if Select is pressed.
    #[inline(always)]
    pub const fn select(self) -> bool {
        (self.0 & Self::SELECT) != 0
    }

    /// True if Coin (or Select in MVS mode) is pressed.
    #[inline(always)]
    pub const fn coin(self) -> bool {
        (self.0 & (Self::COIN | Self::SELECT)) != 0
    }

    /// True if Service is pressed.
    #[inline(always)]
    pub const fn service(self) -> bool {
        (self.0 & Self::SERVICE) != 0
    }
}
