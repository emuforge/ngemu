# Features

ngemu has the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
that every emuforge core has, and emulates the SNK Neo Geo (MVS, AES, and Neo
Geo CD / CDZ). **State** is *done*, *planned*, or *not for this console* with
the reason.

## The base

| Feature | State |
|---|---|
| One binary with standard wrapping: standalone, `--core`, C API and libretro | done |
| WebAssembly core (`apps/ngemu-wasm`) | done |
| A game from its file on the command line, and the base's options | done |
| The menu overlay, from forge: pause, savestates, controls, settings, reset and quit | done |
| Window and fullscreen, aspect ratio, integer scaling, VSync, frame rate on screen, screenshots | done |
| Sound and volume | done |
| Gamepads on every port, plugged in at any time, and the keyboard | done |
| Standard button mapping, with every control able to be mapped again | done |
| The console's own saves (MVS 64 KiB backup RAM, 2 KiB memory card, CD 8 KiB backup RAM) | done |
| Ten savestate slots for each game, with pictures, and starting from a state | done |
| Settings kept between runs, and changed while a game runs | done |
| Rewind and fast forward, from forge | done |
| Disc drive speed: authentic 1x/2x or fast loading (Neo Geo CD / CDZ) | done (fast loading active; 1x/2x pacing planned) |
| 3D picture options (render scale, FXAA, anisotropic filtering) | not for this console: 2D sprite and fix-layer hardware |
| Widescreen setting | not for this console: fixed 320×224 (304×224 visible) display |
| Controller rumble | not for this console: no rumble hardware |
| Choice of CPU back end (`--cpu`) | not for this console: single deterministic interpreter |

## The console's hardware

| Hardware | State |
|---|---|
| Cartridge formats: MAME `.zip` ROM sets (unencrypted/decrypted) and `.neo` single-file ROMs | done |
| Disc formats: `.cue`/`.bin`, `.chd`, and `.zip`-wrapped disc images via `forge-disc` | done |
| Cartridge system mode setting: MVS (arcade) and AES (home console) | done |
| Regions: Japan, USA, and Europe | done |
| Neo Geo CD (1x) and Neo Geo CDZ (2x) modes | done (CDZ/CD core support; cycle-exact drive pacing planned) |
| Motorola 68000 main CPU (12 MHz) | done |
| Zilog Z80 sound CPU (4 MHz, via `forge-z80`) | done |
| LSPC2 video: 381 sprites (96/line), fix layer, horizontal/vertical shrink (generated L0 table), auto-animation, 16-bit palette with dark/shadow bits, raster timer IRQ | done |
| YM2610 (OPNB) sound: 4 FM channels, 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, plus CDDA on Neo Geo CD | done |
| Standard cartridge bankswitching (`$2FFFF0`), 64 KiB MVS backup RAM, uPD4990A RTC, 2 KiB memory card, and documented runtime cart registers (`NEO-PVC` RAM and color-pack) | done |
| Built-in MVS/AES 68k BIOS, SFIX font, and SM1 Z80 sound driver replacements | done |
| Built-in Neo Geo CD / CDZ 68k BIOS replacement (`BIOSF_*` calls, `IPL.TXT` / ISO-9660 loader, CDDA, memory card) | done |
| Controllers: 2-player Neo Geo arcade stick / AES pad (4 buttons A–D, Start, Select/Coin) and MVS test/service inputs | done |
| Encrypted cartridge ASICs (CMC42, CMC50, SMA, PCM2, PVC ROM ciphers) | planned (not in initial pure from-scratch milestone; decrypted MAME `.zip` and `.neo` sets are supported directly) |

## Extras

Everything else is an
[extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras):
an optional crate that plugs in. There are none yet.
