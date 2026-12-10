# I/O, Controllers, Saves, and RTC

Peripheral I/O, memory-mapped latches, save storage, and the MVS calendar chip
are implemented in `crates/ngemu-core/src/console.rs`, `input.rs`, and `rtc.rs`.

## Memory-mapped I/O

| Address | Read | Write |
|---|---|---|
| `$300000` | `REG_P1CNT` (active-low: D, C, B, A, R, L, D, U) | — |
| `$300001` | `REG_DIPSW` (MVS hardware DIPs, `$FF` = all OFF) | `REG_WATCHDOG` (resets 8-frame watchdog timer) |
| `$320000` | `REG_SOUND` (Z80 reply from port `$0C`) | `REG_SOUND` (command to Z80 + NMI) |
| `$320001` | `REG_STATUS_A` (b7=RTC data, b6=RTC TP, b2=Service, b1=Coin2, b0=Coin1) | — |
| `$340000` | `REG_P2CNT` (active-low: D, C, B, A, R, L, D, U) | — |
| `$380000` | `REG_STATUS_B` (b7=MVS flag, b5..4=card detect, b3..0=Start/Select) | — |
| `$380011` | — | `REG_CRDBANK` (memory card bank select) |
| `$380051` | — | `REG_RTCCTRL` (uPD4990A b2=STB, b1=CLK, b0=DATA) |
| `$3A0001` / `$3A0011` | — | `REG_NOSHADOW` / `REG_SHADOW` |
| `$3A0003` / `$3A0013` | — | `REG_SWPBIOS` / `REG_SWPROM` (vectors at `$000000..$00007F`) |
| `$3A0005` / `$3A0015` | — | `REG_CRDUNLOCK1` / `REG_CRDLOCK1` |
| `$3A0007` / `$3A0017` | — | `REG_CRDLOCK2` / `REG_CRDUNLOCK2` |
| `$3A000B` / `$3A001B` | — | `REG_BRDFIX` / `REG_CRTFIX` (SFIX+SM1 vs cart S+M1) |
| `$3A000D` / `$3A001D` | — | `REG_SRAMLOCK` / `REG_SRAMUNLOCK` (MVS backup RAM) |
| `$3A000F` / `$3A001F` | — | `REG_PALBANK1` / `REG_PALBANK0` |

## Saves and RTC

- **MVS Backup RAM:** 64 KiB battery-backed SRAM at `$D00000–$D0FFFF` (MVS mode
  only; unmapped on AES).
- **Memory Card:** 2 KiB SRAM at `$800000–$800FFF` (odd bytes, cartridge mode).
- **Neo Geo CD Backup RAM:** 8 KiB internal SRAM at `$800000–$803FFF` (odd bytes).
- **NEC uPD4990A RTC:** Deterministic serial BCD clock starting at
  `1995-01-01 12:00:00` and ticking from emulated frames (`rtc.rs`).

## Sources

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "Memory mapped registers",
  "UPD4990A", "Memory card", "Watchdog".
- NEC uPD4990A data sheet.
