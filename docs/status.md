# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes next. What games do
on ngemu belongs in the
[compatibility database](https://emuforge.org/emulators/ngemu/compatibility/), never here.

## The console

| Subsystem | Crate | State |
|---|---|---|
| MC68000 CPU | `forge-m68000` (in `forge`) | Working: full 68000 instruction set and exception frames; verified against `SingleStepTests/m68000` |
| Z80 sound CPU | `forge-z80` (in `ngemu-core`) | Working: 4 MHz Z80 with 4 switchable M1 banks (cartridge) or 64 KiB Z80 RAM (CD), 68k-Z80 latch, and NMI handshaking |
| LSPC2 video | `forge-ng-video` + `ngemu-core` | Working: 381 sprites (96/line), 40x32 fix layer with CMC42/CMC50 banked fix Modes 1 and 2, H/V shrink (generated L0 table), auto-animation, dual-bank 16-bit palette RAM with dark/shadow bits, raster timer IRQ |
| YM2610 audio | `forge-ym2610` (in `forge`) | Working: 4 FM channels, 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, Timers A/B, plus Red Book CDDA mixing on CD |
| Cartridges (MVS / AES) | `crates/ngemu-core` + `crates/ngemu-cart-prot` | Working: 283-set MVS CRC-32 manifest with encrypted/protected cart decryption and runtime devices (`CMC42`, `CMC50`, `SMA`, `PCM2`, `KOF2002`, `PVC`, `NEO-MVH`, `ALPHA-8921`, `KOF98`, `MSlugX`, bootlegs), merged `.zip` parent/clone isolation, unencrypted/decrypted `.zip` and `.neo` fallback, split `V1x`/`V2x` ADPCM buses, `$2FFFF0` banking |
| Neo Geo CD / CDZ | `crates/ngemu-core` | Working: 7 MiB DRAM banks, LC8953 `$FF007E` DMA modes, ISO-9660 `IPL.TXT` / `BIOSF_LOADFILE` / `BIOSF_UPLOAD` / `.OBJ` RLE sprites / `.PAT` patching, `NEO-GRC` vectored IRQs, CDDA, 8 KiB backup RAM |
| Built-in BIOS, SFIX, SM1 | `forge-ng-bios` (in `forge`) | Working: open-source MVS/AES and Neo Geo CD 68k BIOS with Soft DIPs (Free Play, Difficulty, Blood & violence), 8x8 SFIX font, and SM1 Z80 sound driver |
| I/O, saves, and RTC | `crates/ngemu-core` | Working: 2-player 4-button arcade/AES/CD pads, MVS Coin/Service, 64 KiB MVS SRAM, 2 KiB memory card (Shared/Per-Game/Off), 8 KiB CD backup RAM, NEC uPD4990A RTC, 8-frame watchdog |
| Savestates and determinism | `crates/ngemu-core` | Working: versioned `forge-state` (`NGEM` v3, loads v1/v2, with `CPRT` protection state) roundtrip verified across MVS, AES, and Neo Geo CD ([Savestates](savestates.md)) |

## The app

- **Standalone (`apps/ngemu`):** Desktop and mobile app over `forge-app` for Linux (x86-64 and
  arm64, glibc and musl), macOS (universal), iOS (arm64), Windows (x86-64), and Android (arm64);
  shared 16-language mini-frontend pause menu, controls mapping, core settings (`System`, `Region`,
  `Free Play`, `Service / Test Mode`, `Difficulty`,
  `Blood & violence`, `CD Speed`, `CD Model`, `Memory card`, `Save NVRAM`), default-built extras
  (`Crop overscan`, `CPU Speed`, `Button macros`, `Autofire rate`, `Arcade low-pass filter`,
  `CD audio volume`, `Save high scores`), ten savestate slots, rewind, fast-forward, screenshots,
  `--control`, and `--core` JSON protocol.
- **Libretro and `forge-c` (`apps/ngemu-libretro`):** Dual-export `cdylib` exposing both `retro_*`
  (`forge-libretro`) and `emuforge_*` (`forge-c` v0.2) over `ngemu::CORE`, with embedded Neo Geo
  controller SVG/layout, icon, and cartridge/disc identification.
- **WebAssembly (`apps/ngemu-wasm`):** Zero-import `wasm32-unknown-unknown` core via `forge-wasm`
  over `ngemu::CORE` supporting cartridges and CD images.
- **Lab (`apps/ngemu-lab`):** `forge-sweep` compatibility runner with retail catalog (`games.tsv`).
- **Developer CLI (`apps/ngemu-dev`):** Headless runner, determinism/savestate checks (`verify`,
  `core`, `reload`), BIOS call logger (`calls`), state inspector (`inspect`), and opt-in
  `--features firmware` boundary comparison (`compare`).

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

None. All ten commandments are kept; per-game results are published in the
[compatibility database](https://emuforge.org/emulators/ngemu/compatibility/).

## Known gaps and guesses

- **Built-in `CARD` ([Built-in BIOS](hw/bios.md)):** `CARD` (`$C00468`) supports format, search,
  load, save, and delete on the 2 KiB memory card SRAM; an interactive built-in card manager UI is
  not included.
- **Neo Geo CD low-level LC8951/CDD timing ([Neo Geo CD](hw/cd.md)):** Built-in CD BIOS file
  loading is high-level and instant in `Fast` mode; authentic cycle-level LC8951/CDD sector
  streaming (required by custom non-BIOS loaders and for booting a developer's own CD BIOS dump)
  and authentic 1x/2x drive pacing are simplified.
- **YM2610 audio edge cases ([Audio](hw/audio.md)):** SSG-EG looping envelope modes and LFO phase
  modulation (PMS) are not yet implemented.
- **Generated L0 vertical shrink table ([Video](hw/video.md)):** The mathematically generated L0
  table is an exact 1:1 identity at full size (`$FF`) and may differ by a single scanline from
  SNK's mask ROM at rare intermediate shrink factors.
