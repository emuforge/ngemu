# Architecture

How ngemu is structured, how its chips keep time, what order work runs in every frame, how
processors and peripherals interact, and how the core connects to front ends.

## Workspace layout

| Crate / App | Layer | Role |
|---|---|---|
| `forge-m68000` (in `forge`) | CPU | Cycle-timed Motorola 68000 CPU core (verified against `SingleStepTests/m68000`), `#![forbid(unsafe_code)]`, `forge-state` savestates (`M68K` v2, backward-compatible with v1) |
| `forge-ng-video` (in `forge`) | Video | LSPC2 video processor: 381 sprites (96/line), 40x32 fix layer, H/V shrink with mathematically generated L0 table, auto-animation, dual-bank 16-bit palette RAM with dark/shadow bits, raster timer IRQ (`LSPC`) |
| `forge-ym2610` (in `forge`) | Audio | Yamaha YM2610 (OPNB): 4 FM channels (4 operators), 3 SSG channels (`forge-ym2149`), 6 ADPCM-A channels, 1 ADPCM-B channel, Timers A/B (`2610`) |
| `forge-ng-bios` (in `forge`) | Firmware | Programmatically assembled built-in MVS/AES 68k BIOS, Neo Geo CD / CDZ 68k BIOS, 8x8 SFIX font, SM1 Z80 sound driver, and math lookup tables (`atan2`, `hypot`, `SIN_DATA`, `RND_DATA`) |
| `crates/ngemu-core` | Machine | Complete Neo Geo machine (`Console`): MVS/AES/CD memory maps, cartridge loader (`.zip`, `.neo`), `NEO-PVC`, Neo Geo CD DRAM/DMA/ISO-9660/CDDA (`forge-disc`), Z80 (`forge-z80`), NEC uPD4990A RTC, audio resampler, savestates (`NGEM`) |
| `extras/turbo` | Extra | Optional `CPU Speed` (`Accurate` / `No Lag`) extra backed by `forge-extra-speed` |
| `apps/ngemu` | Front end | Standalone desktop/mobile app (`forge-app`), `--control`, `--core` JSON protocol, default-built extras, and `CORE` static export |
| `apps/ngemu-libretro` | Core ABI | Dual-export `cdylib` (`forge-libretro` `retro_*` + `forge-c` v0.2 `emuforge_*`) with embedded controller SVG/layout, icon, and media identification |
| `apps/ngemu-wasm` | Web | Zero-import `wasm32-unknown-unknown` core (`forge-wasm` over `ngemu::CORE`) |
| `apps/ngemu-lab` | QA | Headless compatibility lab (`forge-sweep`) and `games.tsv` retail catalog |
| `apps/ngemu-dev` | Dev | Headless stepping, screenshots, WAV capture, `verify`/`core`/`reload` checks, BIOS call logs, and opt-in `--features firmware` boundary comparison (`forge-firmware`) |

Every crate under `crates/` and `extras/` enforces `#![forbid(unsafe_code)]`. `crates/ngemu-core`
contains no front-end or libretro code, reads no wall clock, random source, file path, or
environment variable, and supports multiple independent `Console` instances in one process.

## Clocks and timing

Every subsystem clock derives from the Neo Geo's 24 MHz master crystal (`MASTER_CLOCK = 24,000,000 Hz`):

| Clock domain | Divider | Frequency | Per scanline | Per frame (264 lines) | Role |
|---|---|---|---|---|---|
| Master crystal | 1 | 24.000 MHz | 1,536 | 405,504 | Shared hardware timebase |
| MC68000 (lead clock) | / 2 | 12.000 MHz | 768 cycles | 202,752 cycles | Main CPU; drives frame and scanline boundaries |
| YM2610 (OPNB) | / 3 | 8.000 MHz | 512 clocks | 135,168 clocks | FM/ADPCM/Timers; 144 clocks per native sample |
| LSPC2 pixel clock | / 4 | 6.000 MHz | 384 pixels | 101,376 pixels | Active display 320x224, NTSC frame rate 59.185606 Hz |
| Zilog Z80 | / 6 | 4.000 MHz | 256 cycles | 67,584 cycles | Sound CPU, stepped at each scanline boundary |
| YM2610 SSG (`forge-ym2149`) | / 12 | 2.000 MHz | 128 clocks | 33,792 clocks | 36 SSG clocks per native YM2610 sample |
| YM2610 native audio | / 432 | 55,555.56 Hz | ~3.556 samples | ~938.67 samples | 216 68k cycles per sample, resampled to 44,100 Hz |
| Host / CDDA audio | - | 44,100 Hz | ~2.822 samples | ~745.11 samples | Interleaved stereo `i16`; Red Book CDDA mixed 1:1 on CD |

When the optional `CPU Speed: No Lag` extra is enabled, `Console::set_hardware_limits` injects
`m68k_extra_vblank_cycles` (202,752 extra 68000 cycles) during vertical blank and lifts
`max_sprites_per_line` from 96 to 381 while keeping `m68k_cycles_per_line` (768), Z80 stepping,
LSPC2 scanline timing, and YM2610 audio clocking unchanged.

## Frame execution order

`Console::step_frame_opts(pads, render_video, render_audio)` runs one complete 264-scanline NTSC
frame in strict deterministic order:

1. **`begin_frame(pads)`:** Latches `[P1, P2]` inputs, clears `audio_out`, records
   `frame_m68k_start`, sets `next_line_cycle = frame_m68k_start + cycles_for_scanline(scanline)`,
   and computes `frame_end`.
2. **MC68000 scanline slice:** Executes 68000 instructions up to `next_line_cycle.min(frame_end)`.
   - Specialized bus views (`M68kCartView` for cartridges, `M68kView` for Neo Geo CD and BIOS)
     avoid per-access media dispatch inside hot loops (`cpu.run_while`).
   - When the built-in BIOS is active (`!custom_bios`) and `PC` lies in `$C00000..$C7FFFF`, a
     `TRAP #15` opcode (`$4E4F`) invokes `handle_builtin_bios_service()` directly in 34 cycles
     (used for high-level CD `BIOSF_LOADFILE`/`BIOSF_UPLOAD`/`BIOSF_CDDACMD`, memory card
     operations, and Soft DIP helpers). In `--features firmware` mode with a user's own BIOS dump,
     `custom_bios = true` disables this hook completely.
3. **`finish_scanline(render_video, render_audio)`** (runs every time `m68k.cycles() >= next_line_cycle`):
   - **Step Z80:** Unless held in reset on Neo Geo CD (`cd.z80_reset`), runs `forge-z80` for
     exactly 256 cycles (`Z80_CYCLES_PER_LINE`), using `Z80CartView` (cartridge M1 / SM1) or
     `Z80View` (64 KiB CD Z80 RAM).
   - **Step LSPC2:** Advances the scanline counter, renders the active scanline into the `320x224`
     RGBA8888 framebuffer (using packed C-ROM / CD SPR tiles and cartridge S-ROM / CD FIX RAM /
     SFIX), ticks the 32-bit raster pixel timer, and raises VBlank (at hardware raster `$1F0`) or
     timer IRQs. If either IRQ became pending, `m68k.invalidate_irq_cache()` wakes the 68000 IRQ
     check immediately.
   - **Step YM2610 and CDDA:** Accumulates 768 68k cycles into `ym_cycle_rem`, producing
     `ym_cycle_rem / 216` native YM2610 samples at 55,555.56 Hz. An exact `f64` phase accumulator
     (`audio_phase += 44100.0 / 55555.56`) resamples to 44,100 Hz stereo, stepping `forge-ym2149`
     by accumulated SSG clocks (`36` per FM sample) only when an output sample is emitted, and
     mixing scaled Red Book CDDA samples on Neo Geo CD.
4. **`end_frame()`:** Advances the deterministic NEC uPD4990A RTC by one frame. On MVS/AES, if the
   watchdog is armed and has gone 8 consecutive frames without a write to `REG_WATCHDOG`
   (`$300001`), resets the 68000, restores `bios_vectors = true`, and resets `p_bank_offset` to
   `$100000`.

## Subsystem interaction matrix

Every processor and chip pair in ngemu meets through an explicit hardware interface:

| Pair | Where they meet | Direction and synchronization |
|---|---|---|
| MC68000 <-> LSPC2 | `$3C0000..$3C000F` registers, `$400000..$401FFF` palette RAM, `$3A0001/$3A0011` shadow, `$3A000B/$3A001B` BIOS/cart fix, `$3A000F/$3A001F` palette bank | Immediate register/VRAM/palette writes; LSPC2 updates raster counter and raises VBlank / Timer IRQs at scanline boundaries (`IPL 1/2` on MVS/AES; `NEO-GRC` vectors 26/25 on CD) |
| MC68000 <-> Z80 | `$320000` (`REG_SOUND`) 8-bit command/reply latches, Z80 ports `$00` / `$08` / `$18` / `$0C`; on CD, `$FF0183` Z80 reset and `$E00000..$EFFFFF` upload area (`REG_TRANSAREA = 4`) | 68k write to `$320000` latches `sound_cmd` and sets `z80_nmi_pending` when Z80 NMI is enabled; Z80 reads port `$00`, replies on port `$0C` (`sound_reply`). Z80 catches up each scanline |
| Z80 <-> YM2610 | Z80 I/O ports `$04..$07` (Address/Data A and B) and YM2610 Timer A/B -> Z80 `/INT` (IM 1) | Z80 writes register indices and data synchronously; YM2610 ticks timers and audio at scanline end and asserts Z80 `/INT` when enabled in `$27` |
| MC68000 <-> Cartridge / `NEO-PVC` | `$000000..$0FFFFF` fixed P1, `$200000..$2FFFFF` banked P2 (`$2FFFF0..$2FFFFF`), `$2FE000..$2FFFFF` `NEO-PVC` RAM and color pack/unpack | Synchronous bus reads and writes; bank switches take effect immediately on the next instruction |
| MC68000 <-> Neo Geo CD (`NEO-GRC` / LC8953 / LC8951) | `$000000..$1FFFFF` PRG DRAM, `$E00000..$EFFFFF` banked SPR/PCM/Z80/FIX DRAM, `$FF0000..$FF01FF` control/DMA/CDC/CDD registers, `BIOSF_*` traps | DMA triggers (`$FF0061` bit 6) execute atomically on write; SPR DRAM uploads XOR byte offset by `1` and re-pack affected tiles for LSPC2; `NEO-GRC` delivers vectored IRQs (`IPL 1/2/3`) |
| MC68000 <-> I/O, SRAM, Card, RTC | `$300000`/`$340000` pads, `$300001` DIPs/watchdog, `$320001`/`$380000` status A/B, `$380051` RTC serial ctrl, `$800000..$803FFF` card/CD backup, `$D00000..$D0FFFF` MVS SRAM, `$3A0000..$3A001F` 74HC259 latches | Immediate synchronous reads/writes gated by `sram_locked`, `card_lock1`, and `card_lock2` |
| LSPC2 <-> Cartridge / CD Tiles | Cartridge `C` (packed 128-byte tiles) & `S` / `SFIX`; CD 4 MiB `SPR` DRAM & 128 KiB `FIX` DRAM / `SFIX` | Read-only during scanline render; switched live by `use_bios_fix` (`REG_BRDFIX`/`REG_CRTFIX`) |
| YM2610 <-> Cartridge V-ROM / CD PCM DRAM | Cartridge `v_rom_a` (ADPCM-A) and `v_rom_b` (ADPCM-B); CD 1 MiB `pcm_ram` (ADPCM-A only) | Read-only during scanline audio synthesis |

## Deferred work, caching, and invariants

- **Z80 and YM2610 scanline batching:** The Z80 and YM2610 step at each 768-cycle 68000 scanline
  boundary rather than per 68000 instruction. Because the 68000 and Z80 share no bus RAM on
  MVS/AES (only the 1-byte `$320000` latch), scanline-granularity stepping preserves command/reply
  protocol behavior while keeping CPU overhead minimal.
- **Packed sprite tiles (`pack_sprite_tile_range`):** Cartridge C-ROMs and Neo Geo CD Sprite DRAM
  are pre-decoded into linear packed pixel tiles at load time (and incrementally on CD SPR writes),
  allowing LSPC2 scanline rendering to read pixels directly without per-pixel bitplane shifting.
- **68000 IRQ and busy-loop caching:** `ng-m68000` caches the next interrupt check cycle and
  invalidates it when LSPC2 raises VBlank/Timer IRQs or when `SR` changes; simple spin-waits on
  unchanged work RAM flags fast-forward to `line_end` without altering observable state
  ([Performance](performance.md)).
- **SSG clock accumulation:** `forge-ym2149` advances its internal dividers by accumulated 36-clock
  batches on emitted 44,100 Hz samples instead of on skipped 55,555.56 Hz samples, producing
  identical tone/noise/envelope output at lower cost.

## Front-end boundary and savestates

`apps/ngemu` wraps `Console` in `forge_app::standalone::Core` (`EMULATOR` + `Opens::Discs`),
exposing:

- A `320x224` RGBA8888 framebuffer (optionally cropped to `304x224` by `forge-extra-overscan`)
  presented at 4:3 aspect (`59.185606 Hz`).
- Interleaved stereo `i16` audio at `44,100 Hz` (optionally passed through the single-pole arcade
  low-pass filter).
- Battery/card persistence (`battery()` and `card(0)`), 64 KiB system RAM access (`system_ram()`),
  and versioned `forge-state` savestates (`NGEM` v2). See [Savestates](savestates.md) for the
  complete section table and compatibility rules.
