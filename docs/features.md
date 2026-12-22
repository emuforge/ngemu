# Features

ngemu implements the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base) shared by
emuforge emulators alongside SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) hardware emulation.
**State** is *done*, *started*, *planned*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| Standalone app, `--control`, `--core`, dual-export libretro + `forge-c` (`emuforge.h`) | done |
| Zero-import WebAssembly core (`apps/ngemu-wasm`) | done |
| Boot directly from cartridge or disc image without proprietary BIOS files | done |
| Shared `forge-app` menu overlay: pause, savestates, controls, settings, reset, quit | done |
| Window, fullscreen, aspect ratio (4:3), integer scaling, VSync, FPS display, screenshots | done |
| Stereo audio output (44,100 Hz) and volume control | done |
| Two-player hot-plugged gamepads and keyboard port 1 | done |
| Standard emuforge button mapping, customizable in menu | done |
| Console saves (64 KiB MVS SRAM, 2 KiB memory card Shared/Per-Game/Off, 8 KiB CD backup RAM) | done |
| Ten savestate slots with thumbnails, `--state` boot, and system RAM inspection hook | done |
| Settings persisted between runs and applied live where hardware allows | done ([Using ngemu](using.md#settings)) |
| Rewind and fast forward | done |
| Disc drive speed setting (`Fast`, `CDZ (2x)`, `CD (1x)`) | started: `Fast` instant loading is done; authentic 1x/2x sector pacing is planned |
| 3D picture options (render scale, FXAA, anisotropic filtering) | not for this console: 2D sprite and fix-layer hardware |
| Widescreen setting | not for this console: fixed 320x224 (304x224 visible) display |
| Controller rumble | not for this console: no rumble hardware |
| Choice of CPU back end (`--cpu`) | not for this console: single deterministic interpreter |

## The console's hardware

| Hardware | State |
|---|---|
| Cartridge formats: MAME `.zip` ROM sets (encrypted, protected, merged, unencrypted and decrypted) and `.neo` single-file ROMs | done |
| Disc formats: `.cue`/`.bin`, `.chd`, and `.zip`-wrapped disc images via `forge-disc` | done |
| Cartridge system mode (`MVS` / `AES`), `Region` (`Auto`/`Japan`/`USA`/`Europe`), MVS DIPs (`Free Play`, `Service / Test Mode`), and Soft DIPs (`Difficulty`, `Blood & violence`) | done |
| Neo Geo CD / CDZ models (`Auto`, `Front Loader`, `Top Loader`, `CDZ`) | started: core CD/CDZ hardware and high-level BIOS done; cycle-exact 1x/2x drive pacing planned |
| Motorola MC68000 main CPU (12 MHz) | done |
| Zilog Z80 sound CPU (4 MHz, via `forge-z80`) | done |
| LSPC2 video: 381 sprites (96/line), 40x32 fix layer, H/V shrink (generated L0 table), auto-animation, dual-bank 16-bit palette with dark/shadow bits, raster timer IRQ | done |
| YM2610 (OPNB) sound: 4 FM channels, 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, Timers A/B, plus Red Book CDDA on Neo Geo CD | done (SSG-EG and LFO PMS planned) |
| Standard cartridge bankswitching (`$2FFFF0`), split `V1x`/`V2x` V-ROM buses, `NEO-273` `!C_A20` and `PROG42G-COM` `A21` normalization, `NEO-PVC` RAM/color-pack/banking | done |
| 64 KiB MVS backup RAM, NEC uPD4990A deterministic RTC, 2 KiB memory card, 8 KiB CD backup RAM, 8-frame watchdog | done |
| Built-in MVS/AES 68k BIOS, 8x8 SFIX font, and SM1 Z80 sound driver replacements | done |
| Built-in Neo Geo CD / CDZ 68k BIOS replacement (`BIOSF_*`, `IPL.TXT` / ISO-9660 loader, `.OBJ` RLE, `.PAT`, CDDA, memory card) | done |
| 2-player Neo Geo arcade stick / AES / CD pads (`A` to `D`, `Start`, `Select`) and MVS `Coin` / `Service` | done |
| Encrypted and protected cartridges (`CMC42`, `CMC50`, `SMA`, `PCM2`, `PVC` and the others in [Cartridges](hw/cartridges.md)), by a manifest of 283 sets | done |

## Extras

[Extras](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras) are optional
crates and front-end wrappers outside the pure core, built by default in `apps/ngemu` behind
removable Cargo features:

| Extra | Cargo feature | State |
|---|---|---|
| `CPU Speed` (`Accurate` / `No Lag`, per-game via `extras/turbo` + `forge-extra-speed`) | `turbo` | done: adds VBlank 68k cycle headroom and uncapping LSPC2 sprites per line |
| `Crop overscan` (`Off (320x224)` / `Crop Sides (304x224)` via `forge-extra-overscan`) | `overscan` | done |
| `Button macros` (`L2`=A+B, `R2`=C+D, `L3`=A+B+C) and `Autofire rate` (`Off`/`Slow`/`Medium`/`Fast` via `forge-extra-autofire`) | `autofire` | done |
| `Arcade low-pass filter` (~7.5 kHz single-pole IIR) and `CD audio volume` (0% to 200%) | `audio_enhancements` | done |
| `Save high scores` (NVRAM/high-score persistence toggle) | `hiscores` | done |
| HD texture packs, custom shaders, cheats | none | planned |
