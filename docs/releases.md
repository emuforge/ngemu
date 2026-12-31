# Releases

Versioned release notes for ngemu. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/ngemu/compatibility/), never in release
notes.

## 0.1.3

Legacy pre-decrypted banked fix-layer cartridge support and shared `forge` platform upgrades
across standalone, mobile, and WebAssembly builds.

### Core and cartridges

- **Pre-decrypted KOF 2000 banked fix-layer S-ROM:** Legacy pre-decrypted ROM sets that include a
  banked 512 KiB fix-layer S-ROM now select the correct banked fix mode instead of rendering
  corrupted text tiles.

### Platform and ecosystem (`forge` `33bd5a5`)

- **Shared mini-frontend pause menu:** Standalone builds use `forge-app`'s shared in-game pause
  menu with 16 languages matching the OS locale automatically, DPI-aware landscape and portrait
  layouts, savestate slot cards with thumbnails, and mouse, keyboard, gamepad, and touch
  navigation.
- **Cross-platform savestates (`forge-state` / `EMUFORG`):** Updated shared savestate packaging for
  interoperability across standalone builds, the [emuforge frontend](https://emuforge.org/frontend/),
  [emuserver](https://emuforge.org/server/), and [wasmemu](https://emuforge.org/web/).
- **Android ADPF performance hints:** Reports frame timing to Android's Performance Hint Manager
  for steadier frame pacing on mobile devices.
- **WebAssembly and `wasmemu`:** Uses `forge`'s shared `emuforge-worker.mjs` runtime with a 180 ms
  audio latency cap and `wasmemu-ui.wasm` overlay, with automatic `stable` and `nightly` channel
  publishing to `wasmemu.emuforge.org`.
- **Verification and documentation:** Added binary smoke checks (`bins`) to `tools/check.sh` and
  updated repository documentation for the full emuforge ecosystem (`emuforge` frontend,
  `emuserver` with on-demand Neo Geo CD disc streaming, and `wasmemu`).

## 0.1.2

Encrypted and protected cartridges.

- **MAME `.zip` sets as they are:** a set is recognized by the checksums of its files, from a manifest of
  283 MVS sets, and its ROMs are decrypted as it loads. The protection devices on the cartridges run too:
  CMC42, CMC50, SMA, PCM2, PVC and the others that [Cartridges](hw/cartridges.md) lists.
- **Merged sets:** a `.zip` that also has the clones' files loads the parent game.
- **Text layer:** the banked fix layer of the CMC42 and CMC50 cartridges is drawn.
- **Service / Test Mode (MVS)** is a setting of each cartridge game. It is the first DIP switch of the arcade board.
- **Savestates** have the state of the cartridge's protection. Those of earlier versions still load.

The decryption, the protection devices and the manifest are a crate of their own, ported from MAME's
BSD-3-Clause sources ([Attribution](../ATTRIBUTION.md)).

## 0.1.1

The same emulation as 0.1.0, now with the 68000, the video chip, the YM2610 and the built-in BIOS that
all emuforge cores share.

- **Discs from a server:** in a browser, a disc is read as it is needed and not downloaded first.
- **The keyboard** has the keys that MAME has for coins and starts: `5` and `1` for player 1, `6` and `2`
  for player 2. Service is on `N`.
- **Smaller downloads:** the Linux programs, libraries and AppImages have no debug information. CI keeps
  it apart, for reading crash reports.
- **Every button has a default key,** also one that a gamepad does not have.
- **For front ends:** core interface 0.3. A page is told the exact shape of the picture, so a game in a
  browser looks as it does in the app.
- **The app** looks at gamepads less often while there is none, which uses less of the processor.

## 0.1.0 - Alpha baseline

First alpha baseline release of ngemu, an SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) emulator
core written from public documentation and tests in pure Rust under MPL-2.0.

### Supported consoles and formats

- **SNK Neo Geo MVS and AES:** unencrypted or decrypted MAME `.zip` ROM sets and TerraOnion `.neo`
  single-file images, including split-bus `V1x`/`V2x` ADPCM ROMs, `NEO-273` inverted `!C_A20`
  C-ROM normalization, `PROG42G-COM` inverted-`A21` P2 normalization, standard `$2FFFF0` banking,
  and `NEO-PVC` RAM, color unpack/pack, and banking.
- **SNK Neo Geo CD and CDZ:** `.cue`/`.bin`, `.chd`, and `.zip`-wrapped disc images via
  `forge-disc`, with 7 MiB DRAM banking, LC8953 DMA, ISO-9660 `IPL.TXT` / `BIOSF_LOADFILE` /
  `BIOSF_UPLOAD` / `.OBJ` RLE sprite decompression / `.PAT` Z80 patching, `NEO-GRC` vectored
  interrupts, and Red Book CDDA playback.
- **Built-in BIOS, SFIX, SM1, and L0 replacements:** No proprietary SNK BIOS, SFIX, SM1, or L0
  files are needed; ngemu ships with programmatically assembled MVS/AES and Neo Geo CD 68000
  BIOSes, an 8x8 SFIX font, an SM1 Z80 sound driver, and a mathematically generated L0 vertical
  shrink table.

### Published platforms and packaging

- **Linux:** x86-64 and arm64, both glibc 2.28+ and Alpine/musl (`AppImage`, `.tar.gz`,
  `ngemu-lab`, and dual-export libretro / `forge-c` archives).
- **macOS:** universal (`arm64` + `x86_64`) `.app` bundle and universal libretro / `forge-c` core.
- **iOS:** arm64 `.ipa` for sideloading and `ngemu_core.framework` (`forge-c`).
- **Windows:** portable x86-64 `.zip` (static MSVC CRT) and standalone libretro / `forge-c` core.
- **Android:** signed arm64 `.apk` and libretro / `forge-c` core.
- **WebAssembly:** zero-import `wasm32` bundle (`ngemu.wasm`, `ngemu.json`, `emuforge-wasm.mjs`,
  `emuforge-wasm.d.ts`) supporting cartridges and discs.

### Hardware and core highlights

- Cycle-timed Motorola MC68000 (`ng-m68000`, verified against `SingleStepTests/m68000`) and 4 MHz
  Zilog Z80 (`forge-z80`) sound CPU.
- LSPC2 video processor (`ng-video`): 381 sprites (96 per scanline), 40x32 fix layer, horizontal
  and vertical shrink, auto-animation, dual-bank 16-bit palette RAM with dark/shadow bits, and
  raster timer IRQ.
- Yamaha YM2610 OPNB audio (`ng-ym2610`): 4 FM channels, 3 SSG channels (`forge-ym2149`), 6 ADPCM-A
  channels, 1 ADPCM-B channel, Timers A/B, and CDDA mixing on Neo Geo CD.
- Complete I/O and persistence: 2-player arcade/AES/CD controllers, MVS Coin/Service, 64 KiB MVS
  backup SRAM, 2 KiB memory card (Shared, Per-Game, or Off), 8 KiB CD backup RAM, NEC uPD4990A
  deterministic RTC, and 8-frame watchdog.
- Versioned `forge-state` savestates (`NGEM` v2), rewind, fast-forward, ten savestate slots with
  thumbnails, and two rounds of bit-for-bit verified core optimization.
- Built-in BIOS Soft DIPs (`Free Play`, `Difficulty`, `Blood & violence`), `System` (`MVS`/`AES`),
  `Region`, `CD Speed`, and `CD Model` settings, plus default-built extras: `CPU Speed` (`No Lag`),
  horizontal overscan crop (`304x224`), arcade button macros and autofire, arcade low-pass filter,
  CD audio volume mix, and high-score persistence.

### Known limitations

- Proprietary encrypted cartridge ASIC ciphers (`CMC42`, `CMC50`, `SMA`, `PCM2`, `PVC` ROM
  encryption) are not implemented; unencrypted or decrypted `.zip` sets and `.neo` files are
  supported directly.
- Some mixed-size MVS C-ROM sets with uneven bank pairs exhibit scrambled sprite tiles.
- Built-in `CARD` implements format, search, load, save, and delete on the 2 KiB memory card, but
  does not include an interactive card manager UI.
- Neo Geo CD low-level LC8951/CDD sector streaming timing is simplified in favor of instant
  high-level BIOS loading; `CDZ (2x)` and `CD (1x)` authentic cycle-level drive pacing is still
  planned.
- YM2610 SSG-EG looping envelope modes and LFO phase modulation (PMS) are not yet implemented.

### Links

- [Using ngemu](using.md) | [Status](status.md) | [Features](features.md) |
  [Architecture](architecture.md) | [Savestates](savestates.md) | [Releasing](releasing.md) |
  [Attribution](../ATTRIBUTION.md)
- [Compatibility database](https://emuforge.org/emulators/ngemu/compatibility/)

## 0.0.1

Early development tag (`03ca0d7`) introducing dual-exported `forge-c` v0.2 (`emuforge_*`) alongside
`retro_*` in `ngemu-libretro`, embedded Neo Geo controller SVG/layout assets, and lab-matching
cartridge and disc identification.
