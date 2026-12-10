# Architecture

How ngemu is structured, how its chips keep time, and how the core talks to front ends.

## Workspace layout

| Crate / App | Role |
|---|---|
| `crates/ng-m68000` | Cycle-timed Motorola 68000 CPU core (verified against `SingleStepTests/m68000`), `#![forbid(unsafe_code)]`, `forge-state` savestates |
| `crates/ng-video` | LSPC2 video processor: 381 sprites (96/line), 40×32 fix layer, horizontal/vertical shrink with generated L0 table, auto-animation, 16-bit palette RAM with dark/shadow bits, raster timer IRQ |
| `crates/ng-ym2610` | Yamaha YM2610 (OPNB): 4 FM channels (4 operators), 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, and Timers A/B |
| `crates/ng-bios` | Programmatically assembled built-in MVS/AES 68k BIOS, Neo Geo CD / CDZ 68k BIOS, SFIX 8×8 font, and SM1 Z80 sound driver |
| `crates/ngemu-core` | Complete Neo Geo machine (`Console`): MVS/AES/CD memory maps, cartridge loader (MAME `.zip` and `.neo`), `NEO-PVC` hardware, Neo Geo CD DRAM/DMA/ISO-9660/CDDA (`forge-disc`), Z80 (`forge-z80`), NEC uPD4990A RTC, audio resampler, and savestates |
| `apps/ngemu` | Standalone desktop and Android app (`forge-app`), `--core` JSON protocol, and `CORE` export |
| `apps/ngemu-libretro` | Libretro core (`forge-libretro` over `ngemu::CORE`) |
| `apps/ngemu-wasm` | WebAssembly core (`forge-wasm` over `ngemu::CORE`) |
| `apps/ngemu-lab` | Headless compatibility lab (`forge-sweep`) and `games.tsv` retail catalog |
| `apps/ngemu-dev` | Developer CLI: headless stepping, screenshots, determinism/savestate checks, BIOS call logs, and opt-in `--features firmware` boundary comparison (`forge-firmware`) |

## Time and clocking

Everything derives from the Neo Geo's 24 MHz master crystal:

- **MC68000 (lead clock):** 12 MHz (`24 MHz / 2`), 768 cycles per scanline, 264 scanlines per NTSC frame (`202,752` cycles/frame, `59.185606 Hz`).
- **Z80 sound CPU:** 4 MHz (`24 MHz / 6`), stepped 256 cycles at each scanline boundary (held in reset on Neo Geo CD while `$FF0183` bit 0 is clear).
- **LSPC2 video:** 6 MHz pixel clock (`384` pixels/line, `320×224` framebuffer). Rendered one scanline at a time whenever the 68000 crosses a 768-cycle line boundary; updates the raster timer counter and raises VBlank/timer IRQs immediately.
- **YM2610 & CDDA audio:** 8 MHz YM2610 produces native stereo samples at `55,555.56 Hz` (`216` 68k cycles per sample), resampled to `44,100 Hz` and mixed with Red Book CDDA samples when a Neo Geo CD disc is playing.

## Bus, interrupts, and DMA

- **68000 ↔ LSPC2:** VRAM address (`$3C0000`), data (`$3C0002`), auto-increment modulo (`$3C0004`), mode/raster counter (`$3C0006`), timer reload (`$3C0008–$3C000A`), IRQ acknowledge (`$3C000C`), and 8 KiB dual-bank palette RAM (`$400000–$401FFF`).
- **68000 ↔ Z80 / YM2610:** Command latch (`$320000` write asserts Z80 NMI when enabled via Z80 port `$08`) and reply latch (Z80 port `$0C` read by 68k at `$320000`).
- **System latches (`$3A0000–$3A001F`):** 74HC259 addressable latch controls shadow mode, BIOS vs cartridge/PRG vector overlay (`$000000–$00007F`), memory card write locks, BIOS vs game FIX/M1 selection, MVS SRAM write lock, and palette bank.
- **Interrupt routing:**
  - MVS / AES: autovectored IPL 1 = VBlank (`$000064`), IPL 2 = LSPC2 Timer (`$000068`), IPL 3 = cold boot (`$00006C`).
  - Neo Geo CD (`NEO-GRC` vectored controller): IPL 1 = VBlank (vector 26, `$000068`), IPL 2 = CD decoder/drive IRQs (vectors 21–23, `$000054–$00005C`), IPL 3 = LSPC2 Timer (vector 25, `$000064`).
- **Neo Geo CD DMA & upload:** LC8953 DMA (`$FF0061–$FF0073`) performs word/long fills and memory copies; `$E00000–$EFFFFF` exposes banked SPR, PCM, Z80, and FIX DRAM selected by `REG_TRANSAREA` (`$FF0105`).

## Pictures, sound, and savestates

`Console` exposes a `320×224` RGBA8888 framebuffer (`framebuffer()`), `44,100 Hz` interleaved stereo `i16` audio (`audio_samples()`), battery-backed save RAM (`battery()` / `load_save_ram()`), and deterministic versioned savestates via `forge-state` (`save_state()` / `load_state()`). All front ends share the same core through `apps/ngemu`.
