# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes next. What games do
on ngemu belongs in its compatibility database on emuforge.org, and never here.

## The console

| Subsystem | State | Notes |
|---|---|---|
| MC68000 CPU (`ng-m68000`) | working | Full 68000 instruction set and exception frames; verified against `SingleStepTests/m68000` |
| Z80 sound CPU (`forge-z80`) | working | 4 MHz Z80 with 4 switchable M1 banks, 68k↔Z80 latch, and NMI handshaking |
| LSPC2 video (`ng-video`) | working | 381 sprites (96/line), 40×32 fix layer, H/V shrink (generated L0 table), auto-animation, dark/shadow palette bits, raster timer IRQ |
| YM2610 audio (`ng-ym2610`) | working | 4 FM channels, 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, Timers A/B, plus Red Book CDDA on CD |
| Cartridges (MVS / AES) | working | Unencrypted/decrypted MAME `.zip` sets and `.neo` images, split `V1x`/`V2x` ADPCM-A/B ROM buses, `NEO-273` inverted `!C_A20` and `PROG42G-COM` inverted-`A21` P2 normalization, `$2FFFF0` banking, `NEO-PVC` RAM/color-pack/banking |
| Neo Geo CD / CDZ | working | 7 MiB DRAM banks, LC8953 `$FF007E` DMA modes, ISO-9660 `IPL.TXT` / `BIOSF_LOADFILE` / `BIOSF_UPLOAD` / `.OBJ` RLE sprites / `.PAT` patching, `NEO-GRC` vectored IRQs, CDDA, 8 KiB backup RAM |
| Built-in BIOS, SFIX, SM1 (`ng-bios`) | working | Open-source MVS/AES and Neo Geo CD 68k BIOS, 8×8 SFIX font, and SM1 Z80 sound driver |
| I/O, saves, and RTC | working | 2-player 4-button arcade/AES/CD pads, MVS coins/service, 64 KiB MVS SRAM, 2 KiB memory card, 8 KiB CD backup RAM, NEC uPD4990A RTC |
| Savestates & determinism | working | Full `forge-state` roundtrip verified across MVS, AES, and Neo Geo CD |

## The app

- **Standalone (`apps/ngemu`):** Desktop and Android app over `forge-app` with menu overlay, controls mapping, `System` (MVS/AES), `Region` (Auto/Japan/USA/Europe), `CD Speed` (Fast/CDZ 2x/CD 1x), and optional `CPU Speed` (Accurate/No Lag, via `extras/turbo`) settings, saves, ten savestate slots, screenshots, `--core` JSON protocol, and Linux, macOS, and Windows desktop packaging.
- **Libretro (`apps/ngemu-libretro`):** `cdylib` core via `forge-libretro` over `ngemu::CORE`.
- **WebAssembly (`apps/ngemu-wasm`):** `wasm32-unknown-unknown` build via `forge-wasm` over `ngemu::CORE`.
- **Lab (`apps/ngemu-lab`):** `forge-sweep` compatibility runner with retail catalog (`games.tsv`).
- **Developer CLI (`apps/ngemu-dev`):** Headless runner, determinism/savestate checks, inspector, and `--features firmware` boundary comparison.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is missing here. Take a row out when a test shows that it is kept.

None. All ten commandments are kept; the latest compatibility results are
published in `emuforge/ngemu-compatibility`.

## Known gaps and guesses

- **Encrypted cartridge ASICs (`docs/hw/cartridges.md`):** Proprietary ROM cipher ASICs (`CMC42`, `CMC50`, `SMA`, `PCM2`, `PVC` ROM encryption) are not implemented; unencrypted and decrypted MAME `.zip` sets and `.neo` files are supported directly.
- **Mixed-size MVS C-ROM sets:** Some MVS cartridge dumps with uneven C-ROM bank pairs show scrambled sprite tiles (their Neo Geo CD versions render cleanly where available).
- **Built-in `CARD` (`docs/hw/bios.md`):** `CARD` (`$C00468`) supports format, search, load, save, and delete on the 2 KiB memory card SRAM; an interactive built-in card manager UI is not included.
- **Neo Geo CD low-level LC8951/CDD timing (`docs/hw/cd.md`):** Built-in CD BIOS file loading is high-level and instant in `Fast` mode; authentic cycle-level LC8951/CDD sector streaming (required by custom non-BIOS loaders and for booting a developer's own CD BIOS dump) is simplified.
