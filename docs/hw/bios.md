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
  cartridge header into `$10FD84–$10FD93`, resets the Z80 sound driver (`$03`),
  and invokes cartridge `USER` (`$000122`) with `BIOS_USER_REQUEST = 0` (Init)
  followed by `2` (Demo/Title) on `SYSTEM_RETURN`.
- **Input and coins (`SYSTEM_IO`):** Polls `REG_P1CNT`, `REG_P2CNT`,
  `REG_STATUS_B`, and MVS `REG_STATUS_A` coins, updating `$10FD94–$10FDAD`,
  calling `COIN_SOUND` (`$000134`) on coin insertion, and dispatching
  `PLAYER_START` (`$000128`) on Start press in Title/Demo mode.

## Neo Geo CD / CDZ 68000 BIOS (`crates/ng-bios/src/cd.rs`)

Mapped at `$C00000–$C7FFFF` (512 KiB). Implements the `$C00402–$C004D4` base
vectors with swapped CD IRQ priorities (IPL 2 = VBlank) plus the
`$C00522–$C00582` `BIOSF_*` jump table (`BIOSF_UPLOAD`, `BIOSF_LOAD_IPL`,
`BIOSF_LOADFILE`, `BIOSF_LOADFILEX`, `BIOSF_CDPLAYER`, `BIOSF_CDDACMD`,
`BIOSF_VIDEOEN`, `BIOSF_RESETGAME`).

## SFIX Font and SM1 Z80 Driver

- **`sfix.rs`:** Original 8×8 monochrome bitmap font encoded into Neo Geo's
  32-byte 4bpp column-pair fix tile format (`$20–$7F` and `$120–$17F`, with
  blank tile `$00FF`).
- **`sm1.rs`:** Minimal Z80 driver handling NMI command acknowledgement on port
  `$0C`, slot-switch command `$01`, and soft-reset command `$03`.

## Provenance and boundary watching

No bytes from SNK's BIOS, SFIX, SM1, or L0 ROMs are used, and none were
disassembled. Public documentation (`wiki.neogeodev.org`) provides the initial
entry points and RAM contract; subsequent refinements verified against
developer-owned console dumps via `ngemu-dev --features firmware`
(`forge-firmware`) are recorded here with the game and boundary observation
that motivated each change.
