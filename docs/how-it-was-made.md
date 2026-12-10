# How it was made

AI agents wrote ngemu together with a person, in December 2026. It is not a port
of another SNK Neo Geo emulator: the Motorola 68000 CPU (`crates/ng-m68000`),
LSPC2 video processor and generated L0 shrink table (`crates/ng-video`), Yamaha
YM2610 synthesizer (`crates/ng-ym2610`), built-in MVS/AES and Neo Geo CD BIOS,
SFIX font, and SM1 Z80 sound driver (`crates/ng-bios`), and the Neo Geo machine
core (`crates/ngemu-core`) are all written from scratch in Rust under MPL-2.0.
This page is for people who want to do the same for another console, or who want
to check how it was done.

The general rules are in
[the harness](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md),
and the full source list is in [ATTRIBUTION.md](../ATTRIBUTION.md).

## What the person decided, and what agents did

| The person (an owner of emuforge) | Agents |
|---|---|
| Write ngemu from scratch under **MPL-2.0** rather than porting a GPL or non-commercial emulator | Surveyed existing emulators, public hardware documentation, and CPU test suites; designed and built the workspace crates |
| Cover **MVS, AES, and Neo Geo CD / CDZ** in one emulator with `System`, `Region`, and `CD Speed` settings, keeping the core 100% from scratch first (supporting unencrypted/decrypted sets, `.neo`, `NEO-PVC` runtime hardware, and CD/CDZ) | Implemented `ng-m68000`, `ng-video`, `ng-ym2610`, `ng-bios`, `ngemu-core`, `ngemu-dev`, `ngemu`, `ngemu-libretro`, `ngemu-wasm`, and `ngemu-lab` |
| Build our own open-source **MVS/AES and Neo Geo CD BIOS**, SFIX font, SM1 sound driver, and L0 shrink table replacements, watching the developer's own console BIOS dumps strictly at the game↔BIOS boundary (`forge-firmware`) and never disassembling or copying bytes from them | Built `ngemu-dev --features firmware compare`, assembled the built-in 68000 BIOSes in readable Rust (`asm68k.rs`), refined BIOS and hardware contracts against the owner's game libraries, and documented every finding in [docs/hw/](hw/README.md) |
| Chose the **ngemu** logo design (`ngemu-text.svg`, `ngemu-icon.svg`, `ngemu-mark.svg`) | Generated the SVG assets and rendered the Linux and Android app icons |
| Provided access to their own MVS/AES cartridge sets, Neo Geo CD discs, and console BIOS dumps for local testing | Ran automated cartridge and CD verification runs, inspected screenshots visually, wrote regression tests for every fix, and wrote the documentation |

The games and BIOS dumps are the person's own. They stay where they are and are
only read.

## Which sources, and why

| Used | Not used |
|---|---|
| Motorola *M68000 Family Programmer's Reference Manual* and *MC68000 User's Manual* | The source code or HDL of MAME, FinalBurn Neo, GnGeo, NeoCD, Furrtek's MiSTer core, Geolith, or any other Neo Geo emulator |
| `SingleStepTests/m68000` (MIT) as an external instruction-level test suite for `ng-m68000` | Confidential or leaked SNK SDKs or hardware manuals |
| NeoGeo Development Wiki (`wiki.neogeodev.org`) public documentation for LSPC2, YM2610, memory maps, cartridge headers, `NEO-273`, `NEO-PVC`, Neo Geo CD registers, `.PAT` files, `IPL.TXT`, `BIOSF_*`, and `$10FD80–$10FFFF` BIOS RAM | Any disassembly, listing, internal instruction trace, or raw bytes of SNK's MVS, AES, CD, SFIX, SM1, or L0 ROMs |
| Yamaha YM2610 / YM2608 / YM2612 public FM and ADPCM manuals, NEC uPD4990A data sheet, and ECMA-119 (ISO-9660) | Proprietary cartridge encryption tables (`CMC42`, `CMC50`, `SMA`, `PCM2`, `PVC` ROM ciphers) |
| The developer's own MVS BIOS dump, watched strictly at the public `$C00400` API boundary via `ngemu-dev --features firmware` (`forge-firmware`) | |

## How the hardware and BIOS were built and verified

1. **Motorola 68000 (`crates/ng-m68000`):** Built first as a standalone crate
   implementing the complete MC68000 instruction set, BCD/shift/divide edge
   cases, address error frames, and interrupt/trace priority, verified with unit
   tests and `SingleStepTests/m68000`.
2. **LSPC2 video and YM2610 audio (`crates/ng-video`, `crates/ng-ym2610`):**
   Implemented scanline-based rendering of 381 sprites (with 96-sprite-per-line
   cap, sticky chaining, horizontal/vertical shrink using a mathematically
   generated L0 table, and auto-animation), the 40×32 fix layer, 16-bit palette
   RAM with dark/shadow bits, raster timer IRQ, and YM2610 FM/SSG/ADPCM-A/ADPCM-B
   audio synthesis paired with `forge-z80` and `forge-ym2149`.
3. **Cartridge and CD hardware (`crates/ngemu-core`):** Real games surfaced
   specific hardware and media rules that were locked down with regression tests:
   - P-ROM byte-swap detection must match the 7-byte `"NEO-GEO"` signature across
     all header version bytes (`$00`, `$01`, `$10`, etc.).
   - 4 MiB (32 Mbit) C-ROM mask dumps wired with `NEO-273` inverted `!C_A20`
     (pin 47) store tile `$0000` in the upper 2 MiB half and need 2 MiB half
     normalization when interleaving.
   - `NEO-PVC` color unpack/pack registers follow `G, B, D, R` order at
     `$2FFFE2–$2FFFE5` / `$2FFFE8–$2FFFEB`, and `$2FFFF0–$2FFFF3` supports both
     `NEO-PVC` bank addresses and standard 1 MiB bank writes.
   - Neo Geo CD `.PAT` files contain 10-byte Z80 ADPCM sample table patch
     records (never PRG RAM overlays).
   - Neo Geo CD video control registers use active-high disable at `$FF0111`
     (`REG_DISBLSPR`) and `$FF0115` (`REG_DISBLFIX`) and active-high enable at
     `$FF0119` (`REG_ENVIDEO`).
   - The Neo Geo CD `NEO-GRC` interrupt controller delivers vectored 68000
     interrupts (`IPL 1` = VBlank at vector 26 / `$000068`, `IPL 2` = CD IRQs
     at vectors 21–23, `IPL 3` = LSPC2 Timer at vector 25 / `$000064`).
4. **Built-in BIOS replacements (`crates/ng-bios`):** Assembled in Rust with
   `asm68k.rs` from `wiki.neogeodev.org` contracts and refined via game testing
   and `forge-firmware` boundary watching on the developer's MVS BIOS dump:
   - Soft DIP decoding copies the 6 special bytes raw and shifts the 10 option
     bytes right by 4.
   - MVS watchdog handling arms on first kick, leaves `SYSTEM_INT1` without a
     watchdog kick during `USER(0)` so MVS anti-bootleg loops reset cleanly, and
     warm-boots straight to `USER(2)` when Backup RAM slot 0 NGH (`$D00124`)
     already matches `$000108`.
   - `USER(2)` enters with `$10FD80 = $80` and `SR = $2700` so games can finish
     initializing VRAM queues before unmasking VBlank.
   - `BIOSF_LOADFILE` entries place the 1-byte bank immediately after the NUL
     terminator and align to an even address before the 32-bit offset;
     `BIOSF_UPLOAD` reads `$10FEDA–$10FEFC`; `$10F6D9 = 1` signals CDDA ready.
   - `CREDIT_CHECK` checks both P1 and P2, `CREDIT_DOWN` and coin insertion use
     BCD (`ABCD`/`SBCD`) with SRAM unlock/lock, `FIX_CLEAR`/`LSP_1st` use fast
     register-indirect loops and clear `$10FCEF`, `MESS_OUT` tracks `$10FF00` /
     `$10FDC2`, and the unused BIOS tail uses deterministic `xorshift32` bytes.

## What this approach shows, and what it cannot

- **No direct silicon measurements yet:** Hardware edge cases such as exact
  LSPC2 sprite-line timing, YM2610 SSG-EG envelope details, and low-level LC8951
  CDD timing are based on public documentation rather than logic-analyzer traces
  from physical Neo Geo boards.
- **Unexercised BIOS routines:** `MESS_OUT` command scripts, full memory-card
  formatting/management (`CARD`), and `SYSTEM_IO` hold-repeat timers remain
  simplified where not yet exercised by tested titles.
- **Automated runs vs. playtesting:** Automated sweeps verify boot, rendering,
  determinism, and savestate reload; calling a game playable requires a human
  playtest or a verified movie run to its ending.
