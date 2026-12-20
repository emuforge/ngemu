# I/O, Controllers, Saves, and RTC

Peripheral I/O, memory-mapped 74HC259 latches, save storage, the 8-frame watchdog, and the MVS
NEC uPD4990A calendar chip are implemented in `crates/ngemu-core/src/console.rs`, `input.rs`, and
`rtc.rs`.

## Memory-mapped I/O

| Address | Read | Write |
|---|---|---|
| `$300000` | `REG_P1CNT` (active-low: D, C, B, A, Right, Left, Down, Up) | Unused |
| `$300001` | `REG_DIPSW` (MVS hardware DIPs; `$FF` = all OFF, bit 6 cleared when Free Play is on, bit 0 cleared when Service / Test Mode is on) | `REG_WATCHDOG` (arms and resets 8-frame watchdog timer) |
| `$300081` | `REG_SYSTYPE` (bit 7 active-low test switch, cleared in MVS mode when Service / Test Mode is on) | Unused |
| `$320000` | `REG_SOUND` (Z80 reply byte from Z80 port `$0C`) | `REG_SOUND` (command byte to Z80 + NMI when enabled) |
| `$320001` | `REG_STATUS_A` (b7=RTC data, b6=RTC TP, b2=Service, b1=Coin2, b0=Coin1) | Unused |
| `$340000` | `REG_P2CNT` (active-low: D, C, B, A, Right, Left, Down, Up) | Unused |
| `$380000` | `REG_STATUS_B` (b7=MVS flag, b5..4=card detect `00`=present / `11`=absent, b3..0=Start/Select) | Unused |
| `$380011` | Unused | `REG_CRDBANK` (memory card bank select) |
| `$380051` | Unused | `REG_RTCCTRL` (uPD4990A b2=STB, b1=CLK, b0=DATA) |
| `$3A0001` / `$3A0011` | Unused | `REG_NOSHADOW` / `REG_SHADOW` (global half-brightness) |
| `$3A0003` / `$3A0013` | Unused | `REG_SWPBIOS` / `REG_SWPROM` (vectors at `$000000..$00007F`) |
| `$3A0005` / `$3A0015` | Unused | `REG_CRDUNLOCK1` / `REG_CRDLOCK1` (memory card write lock 1) |
| `$3A0007` / `$3A0017` | Unused | `REG_CRDLOCK2` / `REG_CRDUNLOCK2` (memory card write lock 2) |
| `$3A000B` / `$3A001B` | Unused | `REG_BRDFIX` / `REG_CRTFIX` (SFIX+SM1 vs cart S+M1) |
| `$3A000D` / `$3A001D` | Unused | `REG_SRAMLOCK` / `REG_SRAMUNLOCK` (MVS backup RAM write lock) |
| `$3A000F` / `$3A001F` | Unused | `REG_PALBANK1` / `REG_PALBANK0` (active 8 KiB palette bank) |

## Saves, watchdog, and RTC

- **MVS Backup RAM:** 64 KiB battery-backed SRAM at `$D00000..$D0FFFF` (MVS mode only; unmapped on
  AES; writes ignored while `sram_locked` is set).
- **Memory Card:** 2 KiB SRAM at `$800000..$800FFF` (odd bytes, cartridge mode; writes require both
  `card_lock1` and `card_lock2` unlocked). Exposed in the menu as `Shared`, `Per-Game`, or `Off`
  (`Off` sets `REG_STATUS_B` bits 5..4 to `11` so games see no card inserted).
- **Neo Geo CD Backup RAM:** 8 KiB internal SRAM at `$800000..$803FFF` (odd bytes).
- **Watchdog (`$300001`):** Arms on the first kick in cartridge mode. If 8 consecutive frames pass
  without a write to `REG_WATCHDOG`, `Console::end_frame` resets the MC68000, switches vectors back
  to BIOS (`bios_vectors = true`), and resets `p_bank_offset` to `$100000`.
- **NEC uPD4990A RTC (`rtc.rs`):** Deterministic serial BCD clock starting at `1995-01-01 12:00:00`
  (Sunday, January 1, 1995) and advancing strictly from emulated frames (no host wall clock).

## Walkthrough: reading the uPD4990A serial calendar

1. The 68000 BIOS (`READ_CALENDAR`) shifts a 4-bit command (`3` = Time Read) into `$380051` LSB
   first by driving `DATA` (bit 0) and toggling `CLK` (bit 1) rising edges, then pulses `STB`
   (bit 2) to latch the current 48-bit BCD timestamp (`sec, min, hour, day, month|dow, year`) into
   the shift register.
2. It sends command `1` (Time Shift) with `STB` so bit 0 of the 48-bit BCD word immediately appears
   on `REG_STATUS_A` bit 7 (`data_out`).
3. For each of the 48 bits, the 68000 reads `REG_STATUS_A` bit 7 first and then pulses `CLK` on
   `$380051` to shift the next bit into `data_out`, assembling the 7-byte calendar block at
   `$10FDD2..$10FDD8`.

## Sources and known simplifications

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "Memory mapped registers", "UPD4990A",
  "Memory card", "Watchdog".
- NEC uPD4990A data sheet.
- The uPD4990A starts at a fixed deterministic epoch (`1995-01-01 12:00:00`) rather than reading
  the host system clock so execution remains 100% deterministic.
