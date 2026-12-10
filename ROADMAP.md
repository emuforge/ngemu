# Roadmap

Where ngemu is going. `docs/status.md` says where it is.

1. **Scaffold, license, logo, and attribution**: MPL-2.0 workspace, logo assets,
   `ATTRIBUTION.md`, `docs/features.md`, and `docs/overview.md`.
2. **Motorola 68000 CPU (`ng-m68000`)**: cycle-timed 68000 core from public
   Motorola manuals, verified against `SingleStepTests/m68000` (designed to move
   into `forge-m68000` when shared).
3. **Core Neo Geo hardware subsystems** (each with unit tests and its `docs/hw/`
   page):
   - Cartridge loader (MAME `.zip` sets and `.neo` single-file ROMs, banking,
     and documented runtime cart registers such as `NEO-PVC` RAM/color-pack).
   - LSPC2 video processor (sprites, 96-per-line limit, horizontal/vertical
     shrinking with generated L0 table, auto-animation, fix layer, 16-bit
     palette RAM with dark/shadow bits, raster timer IRQ).
   - YM2610 (OPNB) audio (4 FM channels, `forge-ym2149` 3-channel SSG, 6
     ADPCM-A channels, 1 ADPCM-B channel) and Z80 (`forge-z80`) sound CPU with
     68k-Z80 latch and NMI handshaking.
   - MVS/AES bus, controllers, memory card (2 KiB SRAM), MVS backup RAM (64 KiB)
     and uPD4990A RTC, and watchdog.
   - Neo Geo CD / CDZ hardware (7 MB DRAM banks, DMA, LC8951 / CD-ROM
     controller via `forge-disc`, CDDA playback, 8 KiB internal backup RAM,
     fast-loading option).
4. **Developer CLI (`ngemu-dev`) and `forge-firmware` boundary watcher**:
   headless stepping, traces, screenshots, RAM/VRAM inspection, and the dev-only
   `firmware` feature for watching a developer's own BIOS dumps at the call
   boundary.
5. **Built-in BIOS replacements**: MVS/AES 68k BIOS + SFIX font + SM1 Z80 sound
   driver, and Neo Geo CD / CDZ 68k BIOS (`BIOSF_*` vectors, `IPL.TXT` /
   ISO-9660 loader, CDDA, and memory card routines), verified against cartridge
   and CD game libraries.
6. **Front ends, lab, and packages**: standalone app (`apps/ngemu`), libretro
   (`apps/ngemu-libretro`), WebAssembly (`apps/ngemu-wasm`), compatibility lab
   (`apps/ngemu-lab`), Linux/macOS packaging, and CI release jobs.
7. **Verification, optimization, and launch**: library sweeps, playtesting,
   performance tuning, full documentation audit (`docs/how-it-was-made.md`,
   `docs/performance.md`), and `./harness launch ngemu`.

It is complete when it keeps all of
[the commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md).
`docs/status.md` lists those it does not keep yet.
