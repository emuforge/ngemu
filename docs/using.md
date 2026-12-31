# Using ngemu

How to run cartridges and Neo Geo CD images, configure controls and settings, manage saves and
savestates, and use ngemu across supported platforms.

## Starting a game

ngemu opens SNK Neo Geo cartridges and discs directly:

- **Cartridges (MVS / AES):** MAME `.zip` ROM sets as they are, encrypted and merged ones too,
  decrypted sets, and TerraOnion `.neo` single-file images.
- **Discs (Neo Geo CD / CDZ):** `.cue`/`.bin`, `.chd`, and `.zip`-wrapped disc images (via
  `forge-disc`).

Your game file is the only file required: ngemu includes its own built-in MVS/AES and Neo Geo CD
BIOS, SFIX font, SM1 Z80 driver, and generated L0 shrink table.

- **Graphical picker:** start `ngemu` with no arguments (from your desktop menu, Finder/Dock on
  macOS, or the app icon on Android/iOS) to open a native file picker.
- **Command line:**

```sh
ngemu path/to/game.zip [options]
ngemu path/to/game.neo [options]
ngemu path/to/game.chd [options]
```

Common command-line options (shared across `forge-app` emulators):

| Option | Effect |
|---|---|
| `--data-dir DIR` | Override the data folder (saves, memory cards, states, screenshots, settings) |
| `--fullscreen` | Start in fullscreen and save the setting |
| `--volume N` | Set output volume (`0` to `100`) for this run |
| `--state N\|FILE` | Start directly from savestate slot `0`..`9` or a `.state` file |
| `--log LEVEL` | Log verbosity: `off`, `error`, `warn`, `info` (default), `debug`, `trace` |
| `--frames N` | Exit after `N` frames (for automated runs) |
| `--screenshot-at N` | Save a screenshot at frame `N` |
| `--screenshot-dir DIR` | Directory for screenshots (default: `screenshots/` in the data folder) |
| `--control[=PATH]` | Open a local Unix control socket alongside the window |
| `--core` | Run headless-menu mode driven by JSON over stdin/stdout for a front end |
| `--install-desktop` | Install the Linux desktop entry and icon in `~/.local/share` |
| `--install-libretro [DIR]` | Install the bundled libretro core and `.info` file |
| `--version`, `--help` | Print build version/commit or command-line help |

## Controls

Two-player Neo Geo arcade sticks, AES pads, and CD pads are supported through `gilrs` (hot-plugged
at any time), with the keyboard playing port 1. Every binding can be customized from the menu's
**Controls** page and is saved to `controls.txt`.

### Emulator hotkeys

| Key / Input | Action |
|---|---|
| `F1`, `Escape`, or gamepad Guide button | Open or close the menu (pauses the game) |
| `F2` / `F4` | Save / load state in the current slot |
| `F6` / `F7` | Previous / next savestate slot (`0` to `9`) |
| `F11`, `Alt+Enter`, or double-click | Toggle fullscreen |
| `F12` | Save a JPEG screenshot |
| Fast forward / Rewind | Shared `forge-app` controls configurable in the menu |

### Default Neo Geo controller mapping

| Gamepad (by position) | Neo Geo control |
|---|---|
| D-pad or left stick | 8-way joystick (`up`, `down`, `left`, `right`) |
| South / East / West / North | `A` / `B` / `C` / `D` |
| Start / Select | `Start` / `Select` |
| `L1` / `R1` | MVS `Coin` / MVS `Service` |
| `L2` / `R2` / `L3` | Optional arcade macros: `A+B` / `C+D` / `A+B+C` (when **Button macros** is enabled) |

On the keyboard: the arrows, `Z` `X` `C` `V` for `A` to `D`, `1` or `Enter` for Start, `Backspace` for
Select, `5` for a coin, `N` for Service, and player 2's Start on `2` and coin on `6`.

## Settings

The menu contains shared `forge-app` settings (Fullscreen, Aspect, Integer scaling, VSync, Show
FPS, Volume, Rewind) plus the Neo Geo settings below (defined in `apps/ngemu/src/lib.rs`).
Settings marked *(CD only)* appear only when a Neo Geo CD image is loaded; settings marked
*(Cartridge only)* appear only when an MVS/AES cartridge is loaded.

| Setting | Key | Values (default first unless noted) | Applies | Scope |
|---|---|---|---|---|
| System | `system` | `MVS (Arcade)`, `AES (Home Console)` | On reset | Global |
| Region | `region` | `Auto`, `Japan`, `USA`, `Europe` | On reset | Global |
| Free Play (MVS) | `free_play` | Off (default) / On | Immediately | Global |
| Service / Test Mode (MVS) *(Cartridge only)* | `service_mode` | Off (default) / On | Immediately | Per-game |
| Difficulty | `difficulty` | `Level 4 (Normal)`, `Level 1 (Easiest)`, `Level 2`, `Level 3`, `Level 5`, `Level 6`, `Level 7`, `Level 8 (Hardest)` | On reset | Global |
| Blood & violence | `blood_violence` | `Default`, `On (Uncensored)`, `Off (Censored)` | On reset | Global |
| CD Speed *(CD only)* | `cd_speed` | `Fast`, `CDZ (2x)`, `CD (1x)` | Immediately | Global |
| CD Model *(CD only)* | `cd_model` | `Auto`, `Front Loader`, `Top Loader`, `CDZ` | On reset | Global |
| Crop overscan *(extra)* | `crop_overscan` | `Off (320x224)`, `Crop Sides (304x224)` | Immediately | Global |
| CPU Speed *(extra)* | `cpu_speed` | `Accurate`, `No Lag` | Immediately | Per-game |
| Button macros *(extra)* | `button_macros` | Off (default) / On | Immediately | Global |
| Autofire rate *(extra)* | `turbo_rate` | `Off`, `Slow`, `Medium`, `Fast` | Immediately | Global |
| Arcade low-pass filter *(extra)* | `audio_lowpass` | Off (default) / On | Immediately | Global |
| CD audio volume *(CD only, extra)* | `cdda_volume` | `0%` to `200%` in `10%` steps (default `100%`) | Immediately | Global |
| Memory card | `memcard` | `Shared`, `Per-Game`, `Off` | On reset | Global |
| Save NVRAM | `nvram_save` | On (default) / Off | On reset | Global |
| Save high scores *(extra)* | `hiscores` | On (default) / Off | On reset | Global |

Notes on settings:

- **Region `Auto`:** Infers Japan, Europe, or USA from standard region tags in the filename
  (`(Japan)`, `(Europe)`, `(USA)`, `(World)`), falling back to `USA`.
- **CPU Speed `No Lag`:** Injects an extra 202,752 MC68000 cycles during VBlank and raises the
  LSPC2 sprites-per-scanline limit from 96 to 381 while keeping active-scanline timing and audio
  clocking intact.
- **Aspect ratio:** Defaults to 4:3 (`square() = 4.0 / 3.0`).

## Data directory, saves, and savestates

Default location: `$XDG_DATA_HOME/ngemu` (or `~/.local/share/ngemu`) on Linux, standard app data
paths on macOS/Windows, and app-private storage on Android/iOS.

- **MVS Backup RAM (64 KiB):** Saved per game when **Save NVRAM** and **Save high scores** are
  enabled.
- **Memory Card (2 KiB, MVS/AES):** In `Shared` mode, stored as a single shared memory card across
  cartridge games (`card(0)`). In `Per-Game` mode, stored per title alongside MVS NVRAM (or as the
  AES battery save). `Off` reports no card inserted to `REG_STATUS_B`.
- **Neo Geo CD Backup RAM (8 KiB):** Saved per title when **Save NVRAM** and **Save high scores**
  are enabled.
- **Savestates:** Ten slots per game (`slot0` to `slot9`) with thumbnails, stored under
  `states/<game id>/`. See [Savestates](savestates.md) for format details.

## Platform notes and the emuforge ecosystem

- **Standalone app (`forge-app`):** Ships `forge-app`'s shared mini-frontend in-game pause menu
  (`F1` / `Escape`), automatically matching the OS locale across 16 languages, with DPI-aware
  landscape and portrait layouts, savestate slot cards with thumbnails, and full mouse, keyboard,
  gamepad, and touch navigation.
- **[emuforge frontend](https://emuforge.org/frontend/):** Multi-system app for Linux, macOS,
  Windows, Android, and iOS that downloads SHA-256-verified `forge-c` cores on demand and shares
  battery saves, memory cards, and savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** Self-hosted personal game library server with
  in-browser play, server streaming, on-demand disc streaming for Neo Geo CD discs, cross-device
  save and savestate sync, and pairing with the emuforge app.
- **[wasmemu](https://emuforge.org/web/):** Embeddable WebAssembly player (`<emuforge-player>`
  and `wasmemu-pack`) serving ngemu's `stable` and `nightly` cores at `wasmemu.emuforge.org` on
  `forge`'s shared `emuforge-worker.mjs` runtime and `wasmemu-ui.wasm` overlay.
- **Linux (x86-64 and arm64, glibc and musl):** AppImage and `.tar.gz` bundles, plus standalone
  `ngemu-lab` and libretro/core archives.
- **macOS (universal: Apple silicon and Intel):** Unpack `ngemu.app` from the `.zip`. Pre-releases
  are ad-hoc signed; allow the app once in Privacy & Security or remove `com.apple.quarantine`.
  `ngemu.app` also bundles `libngemu_libretro.dylib` for `--install-libretro`.
- **iOS (arm64):** Unsigned/ad-hoc `.ipa` for sideloading and `ngemu_core.framework` (`forge-c`
  core) in `*-arm64-ios-core.zip`.
- **Windows (x86-64):** Portable `.zip` with static MSVC CRT (`ngemu.exe` and `ngemu_libretro.dll`)
  plus a standalone libretro archive.
- **Android (arm64):** Install the signed `.apk`, or load `ngemu_libretro_android.so` from the
  Android libretro zip.
- **WebAssembly (`wasm32`):** Zero-import `ngemu.wasm` with `emuforge-wasm.mjs` and TypeScript
  definitions (`ngemu.json`, `emuforge-wasm.d.ts`), supporting cartridges and discs and served via
  `wasmemu.emuforge.org`.
- **Libretro and `forge-c` (`apps/ngemu-libretro`):** The dynamic core library dual-exports both
  standard libretro (`retro_*`) and `forge-c` v0.2 (`emuforge_*`) symbols, with embedded Neo Geo
  controller SVG/layout, icon, and cartridge/disc identification.
