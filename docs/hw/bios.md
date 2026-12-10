# Built-in BIOS, SFIX, and SM1 Replacements

ngemu requires no proprietary SNK BIOS, SFIX, SM1, or L0 files. All built-in
system ROMs are assembled programmatically from readable Rust source in
`crates/ng-bios`.

## MVS / AES 68000 BIOS (`crates/ng-bios/src/mvs_aes.rs`)

Mapped at `$C00000–$C1FFFF` (128 KiB):

- **`$C00400` / `$C00401`:** System type (`$80` = MVS, `$00` = AES) and region
  (`$00` = Japan, `$01` = USA, `$02` = Europe), populated from the core's
  `Settings`.
- **`$C00402–$C004D4`:** Standard BIOS jump table (`RESET`, `SYSTEM_INT1`,
  `SYSTEM_INT2`, `SYSTEM_RETURN`, `SYSTEM_IO`, `CREDIT_CHECK`, `CREDIT_DOWN`,
  `READ_CALENDAR`, `SETUP_CALENDAR`, `CARD`, `CARD_ERROR`, `HOW_TO_PLAY`,
  `CHECKSUM`, `FIX_CLEAR`, `LSP_1st`, `MESS_OUT`, `CONTROLLER_SETUP`).
- **Boot sequence:** Clears work RAM and palette RAM, initializes LSPC2
  (`FIX_CLEAR`, `LSP_1st`), switches to cartridge vectors (`$3A0013`) and
  cartridge FIX/M1 (`$3A001B`), copies regional soft DIP defaults from the
  cartridge header into `$10FD84–$10FD93` (first 6 special bytes raw, remaining
  10 option bytes shifted right by 4 to extract the default choice), resets the
  Z80 sound driver (`$03`), and invokes cartridge `USER` (`$000122`) with
  `BIOS_USER_REQUEST = 0` (Init, `$10FD80 = $00`, IRQs enabled, watchdog not
  kicked by `SYSTEM_INT1` so MVS watchdog checks reset cleanly) followed by `2`
  (Demo/Title, `$10FD80 = $80`, `SR = $2700` until the game unmasks interrupts)
  on `SYSTEM_RETURN` or MVS warm boot (when Backup RAM slot 0 NGH at `$D00124`
  already matches cartridge `$000108`).
- **Input, auto-repeat, and coins (`SYSTEM_IO`):** Polls `REG_P1CNT`,
  `REG_P2CNT`, `REG_STATUS_B`, and MVS `REG_STATUS_A` coins, updating
  `$10FD95–$10FDAD` (leaving `P1STATUS`/`P2STATUS` at `$10FD94`/`$10FD9A`
  initialized once at boot, driving auto-repeat timers `$10FD99`/`$10FD9F` and
  repeat pulses `$10FD98`/`$10FD9E`, and keeping previous-coin scratch at
  `$10FEF0`, away from `$10FE80` `BIOS_DEVMODE`), BCD-incrementing credits in
  `$D00034`/`$D00035` (mirrored to `$10FE00`/`$10FE01`) with temporary
  `REG_SRAMUNLOCK`/`REG_SRAMLOCK`, calling `COIN_SOUND` (`$000134`) on coin
  insertion, and dispatching `PLAYER_START` (`$000128`) on Start press in
  Title/Demo mode.
- **Credits (`CREDIT_CHECK`, `CREDIT_DOWN`):** Performs unsigned BCD comparison
  and subtraction (`SBCD`) against `$D00034`/`$D00035` (shared `$D00034` on
  Japan/Europe common-chute MVS, separate P1/P2 on USA MVS), clearing any
  player's request byte when credits are below the requested count and mirroring
  updated balances to `$10FE00`/`$10FE01`.
- **Calendar (`READ_CALENDAR`) and memory card (`CARD`, `CARD_ERROR`):** Reads
  the live deterministic NEC uPD4990A BCD calendar into `$10FDD2–$10FDD8`;
  executes documented memory card commands (`$10FDC4` = `0..=7`) against the
  2 KiB card SRAM (returning `$81` when unformatted, `$00` on format/valid
  operations, `$82` when a record is missing) and mirrors `$10FDC6` into
  `$10FDC7` on `CARD_ERROR`.
- **System ROM lookup tables (`crates/ng-bios/src/tables.rs`):** Both the
  MVS/AES and Neo Geo CD built-in BIOS images emit the publicly documented
  `wiki.neogeodev.org` System ROM tables from standard mathematics:
  - `$C02000–$C02FFF`: 64 × 64 2D `atan2(dy, dx)` table (`0..=64`, where `64` =
    90° and `32` = 45°), indexed by `dy * 64 + dx`.
  - `$C03000–$C03FFF`: 64 × 64 2D Euclidean distance table `round(hypot(dx, dy))`
    (`0..=89`), indexed by `dy * 64 + dx`.
  - `$C04000–$C041FF`: 256-word unsigned half-sine table (`SIN_DATA`, two
    identical 128-word halves in 0.16 fixed point with the `0x0001` overflow
    sentinel at peaks 64 and 192).
  - `$C04200–$C043FF`: 512-byte deterministic `xorshift32` entropy table
    (`RND_DATA`), with the remaining unused ROM tail filled deterministically as
    well (used by titles such as *Soccer Brawl* and *The King of Fighters '98*).

## Neo Geo CD / CDZ 68000 BIOS (`crates/ng-bios/src/cd.rs`)

Mapped at `$C00000–$C7FFFF` (512 KiB). Implements the `$C00402–$C004D4` base
vectors paired with the Neo Geo CD vectored IRQ controller (`IPL 1` = VBlank at
vector 26 / `$000068`, `IPL 2` = CD IRQs at vectors 21–23, `IPL 3` = LSPC2
Timer at vector 25 / `$000064`), sets the CDDA ready flag `$10F6D9 = 1`, and
provides the `$C00522–$C00582` `BIOSF_*` jump table (`BIOSF_UPLOAD`,
`BIOSF_LOAD_IPL`, `BIOSF_LOADFILE`, `BIOSF_LOADFILEX`, `BIOSF_CDPLAYER`,
`BIOSF_CDDACMD`, `BIOSF_VIDEOEN`, `BIOSF_RESETGAME`).

## SFIX Font and SM1 Z80 Driver

- **`sfix.rs`:** Original 8×8 monochrome bitmap font encoded into Neo Geo's
  32-byte 4bpp column-pair fix tile format (`$20–$7F` and `$120–$17F`, with
  blank tile `$00FF`).
- **`sm1.rs`:** Minimal Z80 driver handling NMI command acknowledgement on port
  `$0C`, slot-switch command `$01`, and soft-reset command `$03`.

## Provenance and boundary watching

No bytes from SNK's BIOS, SFIX, SM1, or L0 ROMs are used, and none were
disassembled. Public documentation (`wiki.neogeodev.org`) provides the initial
entry points and RAM contract. Boundary-only watching (`ngemu-dev --features
firmware compare --frames 3600 --script mvs`, using `forge-firmware` on
developer-owned console dumps across the MVS library) motivated these specific
refinements:

- `BIOS_MVS_FLAG` (`$10FD82`): set to `$80` on MVS (copied from `$C00400`) and
  `$00` on AES rather than `$01`.
- `SYSTEM_INT1` (`$C00438`): increment the BIOS VBlank frame counter `$10FE8B`
  and clear the BIOS VBlank wait flag `$10FE8C` (polled by titles such as *Real
  Bout Fatal Fury 2* and *Nightmare in the Dark*).
- `SYSTEM_IO` (`$C0044A`): write `P1STATUS`/`P2STATUS` (`$10FD94`/`$10FD9A`)
  once at boot and drive auto-repeat timers `$10FD99`/`$10FD9F` (16-frame initial
  delay, 8-frame repeat interval) with repeat pulses in `$10FD98`/`$10FD9E`.
- `CREDIT_CHECK` (`$C00450`) and `CREDIT_DOWN` (`$C00456`): compare full BCD
  balances (`credits < requested`) across both P1 and P2, sharing `$D00034` on
  Japan/Europe common-chute MVS and mirroring active balances to
  `$10FE00`/`$10FE01` (*2020 Super Baseball*, *Alpha Mission II*, *League
  Bowling*).
- `READ_CALENDAR` (`$C0045C`): read live deterministic BCD values from the NEC
  uPD4990A RTC (and fix uPD4990A serial `CLK` shift ordering so bit 0 is
  presented before shifting).
- `CARD` (`$C00468`) and `CARD_ERROR` (`$C0046E`): implement format/search/load/save/delete
  commands on the 2 KiB memory card SRAM, returning `$81` (`CARD_NOT_FORMATTED`)
  on unformatted cards and copying `$10FDC6` to `$10FDC7` on `CARD_ERROR`
  (*2020 Super Baseball*, *3 Count Bout*, *Blazing Star*).
- `FIX_CLEAR` (`$C004C2`): set `$10FCEF = $FF`, fill overscan columns 0 and 39
  (`$7000..$701F`, `$74E0..$74FF`) with `$0020` and visible columns 1..38
  (`$7020..$74DF`) with `$00FF`, and leave `D0 = $00000020` (even, required by
  *Nightmare in the Dark*), `D1 = $0000FFFF`, `A0 = $003C0002` (*2020 Super
  Baseball*, *Bakatonosama Mahjong Manyuuki*, *Nightmare in the Dark*).
- `LSP_1st` (`$C004C8`): initialize `SCB4` (`$8400..$85FF`) to `$BE00`
  (`X = 380` off-screen right) alongside `SCB2 = $0FFF` and `SCB3 = $0000`
  (*Alpha Mission II*, *Bakatonosama Mahjong Manyuuki*).
- `MESS_OUT` (`$C004CE`) and `SYSTEM_RETURN` (`$C00444`): `SYSTEM_RETURN`
  restores `BIOS_MESS_POINT` (`$10FDBE`) to `$10FF00` and clears
  `BIOS_MESS_BUSY` (`$10FDC2`), and `MESS_OUT` executes queued
  `BIOS_MESS_BUFFER` (`$10FF00` to `$10FDBE`) command lists (Commands
  `$00–$0D`, respecting `BIOS_MESS_BUSY`) while resetting any out-of-range
  `BIOS_MESS_POINT` back to `$10FF00` (verified memory-identical across 845
  calls on *Windjammers*, and preventing Data East titles such as *Magical Drop
  2* and *Windjammers* that clear `$10FDBE` during `USER(0)` from overwriting
  PRG DRAM exception vectors `$000060..$00006F` on Neo Geo CD).
- Neo Geo CD BIOS parity (`crates/ng-bios/src/cd.rs`): applies the same
  `SYSTEM_INT1` (`$10FE8B`/`$10FE8C`), `SYSTEM_IO` auto-repeat, `FIX_CLEAR`,
  and `LSP_1st` contracts to the built-in CD BIOS, and points exception vectors
  25 and 26 (`$C00064`/`$C00068`) to the `JMP abs.L` jump-table stubs at
  `$C0043E`/`$C00438` so titles that inspect `2([$C00068])` read a valid
  handler address.
