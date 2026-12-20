# Savestates

ngemu supports deterministic full-machine savestates for MVS, AES, and Neo Geo CD / CDZ titles,
exposed through `Console::save_state` and `Console::load_state`
(`crates/ngemu-core/src/console.rs`). The standalone app provides ten slots per game (`F2` save,
`F4` load, `F6`/`F7` select slot) with thumbnail images, rewind buffering, and `--state N|FILE`
boot support.

## File format and sections

When written to disk by `forge-app`, raw core state bytes are wrapped by `forge_state::pack`:

- **Magic:** 8-byte header `EMUFORG\x01`.
- **Wrapper section:** `FILE` (version 1) containing the emulator name (`"ngemu"`), the game's
  deterministic title ID, and a 64-bit FNV-1a checksum of the raw core payload.
- **Core payload:** Uncompressed little-endian unpadded `forge-state` stream framed into nested
  sections, each beginning with a 4-byte ASCII tag, a 16-bit version, and a 32-bit byte length.

The raw core payload consists of a single top-level `NGEM` section wrapping all subsystem sections
in fixed order:

| Order | Tag | Nesting | Version | Owning crate | Contents |
|---|---|---|---|---|---|
| 1 | `NGEM` | Top-level | 3 | `ngemu-core` | Outer machine container; wraps sections 2 through 8 plus inline console RAM, latches, sound latches, watchdog, and audio resampler phase |
| 2 | `M68K` | Inside `NGEM` | 2 | `forge-m68000` | `D0..D7`, `A0..A6`, `USP`, `SSP`, `PC`, `SR`, `stopped`, `prev_ipl`, `nmi_pending`, `cycles`, `current_ir`, optional `irq_sample` (v1 backward-compatible) |
| 3 | `Z80 ` | Inside `NGEM` | 1 | `forge-z80` | Z80 main/alternate registers, `IX`/`IY`/`SP`/`PC`, `I`/`R`, `IFF1`/`IFF2`, `IM`, `halted`, `ei_delay`, cycle counter |
| 4 | `LSPC` | Inside `NGEM` | 1 | `forge-ng-video` | 64 KiB lower VRAM (`vram_low`), 4 KiB upper VRAM (`vram_high`), dual 8 KiB palette banks, VRAM address/modulo/read buffer, palette bank, shadow flag, auto-animation state, 32-bit pixel timer, pending VBlank/timer IRQs, scanline counter, sprite/fix/video/BIOS-fix enables |
| 5 | `2610` | Inside `NGEM` | 1 | `forge-ym2610` | Inline `forge-ym2149` SSG state (16 registers, prescaler, tone/noise/envelope counters, LFSR, I/O ports), YM2610 port A/B addresses, status0/1, EOS flag mask (`$1C`), Timers A/B, CH2 3-slot frequencies, LFO, EG prescaler, 4 FM channels (4 operators each), 6 ADPCM-A channels, 1 ADPCM-B channel |
| 6 | `RTC ` | Inside `NGEM` | 1 | `ngemu-core` | NEC uPD4990A command/shift registers, clock/strobe edge trackers, `data_out`, `tp`, elapsed seconds, and sub-frame counter |
| 7 | `NGCD` | Inside `NGEM` *(CD only)* | 1 | `ngemu-core` | 2 MiB PRG RAM, 4 MiB SPR RAM, 1 MiB PCM RAM, 128 KiB FIX RAM, 64 KiB Z80 RAM, 8 KiB CD backup RAM, upload zone, SPR/PCM banks, Z80 reset/bus flags, `NEO-GRC` IRQ mask/pending, LC8953 DMA registers, LC8951 CDC registers, CDD status/command state, CDDA playback track/LBA/offset/loop/pause state |
| 8 | `CPRT` | Inside `NGEM` *(v3+)* | 1 | `ngemu-cart-prot` | Active cartridge protection device state (`ALPHA-8921`, `KOF98`, `MSlugX`, `SMA` RNG, `PVC` RAM, 8 KiB cart SRAM, bootleg overlays/RAM), followed by optional mutable `S`-ROM (`cart_s_ram`) flag and bytes |

Inline fields stored inside `NGEM` after `RTC ` (and before `NGCD` on CD):

- 64 KiB 68000 work RAM (`work_ram`), 2 KiB cartridge Z80 RAM (`z80_ram`), 64 KiB MVS backup SRAM
  (`mvs_sram`), 2 KiB memory card (`memcard`), and 8 KiB `NEO-PVC` internal RAM (`pvc.ram`).
- System latches and banking state: `bios_vectors`, `sram_locked`, `card_lock1`, `card_lock2`,
  `card_bank`, `p_bank_offset` (stored as `u32`), and `z80_banks` (`[u16; 4]`).
- Inter-CPU and reset state: `sound_cmd`, `sound_reply`, `z80_nmi_enabled`, `z80_nmi_pending`,
  `cold_boot_irq`, `watchdog_frames`, `watchdog_armed`, `ym_cycle_rem`.
- After the optional `NGCD` section (in `NGEM` version 2+): `audio_phase` (IEEE-754 `f64` bits)
  for bit-exact `55,555.56 Hz` to `44,100 Hz` resampling across save/load boundaries.

## Save and load protocol

- **Saving:** `Console::save_state` creates a `StateIo::save()` stream and calls `self.state(&mut io)`
  at a clean frame boundary. Read-only cartridge ROM buffers (`P`, `S`, `M`, `V`, `C`), the mounted
  CD disc handle, and derived lookup caches are not written to the state.
- **Loading:**
  1. In the standalone app, `forge_state::unpack` verifies the `EMUFORG\x01` magic, matching
     emulator ID (`ngemu`), matching title ID, and FNV-1a payload checksum before passing the raw
     bytes to `Console::load_state`.
  2. `Console::load_state` deserializes each section in order, validating invariants: MC68000 `SR`
     reserved bits and `prev_ipl <= 7`, LSPC2 scanline `< 264`, YM2610 operator `EnvState` enum
     values, finite `audio_phase` in `[0.0, 1.0)`, and CDDA sector offset bounds.
  3. On load, derived caches are rebuilt deterministically: LSPC2 decoded palette and sprite/fix
     caches (`rebuild_caches`), YM2610 FM phase increments and `adpcm_a_active` bitmask, CD packed
     sprite tiles (`pack_sprite_tile_range`) and `fix_ram_nonempty`, MC68000 IRQ/loop caches, and
     frame/scanline cycle targets (`frame_m68k_start`, `next_line_cycle`).
  4. In `apps/ngemu`, the audio low-pass filter state (`lp_state`) is cleared on load and per-game
     combined MVS/card save buffers are re-synchronized.

## Versioning and compatibility rules

- **Backward compatibility:** New fields are appended at the end of a section behind a version check
  (`ver >= N`). For example, `NGEM` version 2 added `audio_phase`, while still loading version 1
  states by defaulting `audio_phase` to `0.0`.
- **Forward protection:** Any state carrying a section version higher than what the build supports,
  a mismatched section tag, or truncated bytes marks `StateIo` failed and returns an error.
- **Determinism tests:** `ngemu-dev verify` and `ngemu-dev reload` assert that saving mid-run,
  loading into a fresh or running `Console`, and stepping forward yields bit-for-bit identical
  video frames and audio buffers.

## Limitations

- **Media mode must match:** A Neo Geo CD savestate includes the `NGCD` section and can only be
  loaded into the matching Neo Geo CD title; cartridge states omit `NGCD` and load only into the
  matching cartridge title.
- **Battery-backed RAM inside states:** `NGEM` snapshots `mvs_sram`, `memcard`, and (on CD)
  `backup_ram` so in-game RAM pointers and backup slots stay coherent across rewind and quick-load.
  Loading an older savestate therefore rolls back in-memory SRAM until the next save.
- **Extra wrapper state:** Front-end extra state (such as `overscan` crop selection or `audio_lowpass`
  IIR state) is not stored inside the core savestate; `CPU Speed` (`Accurate` / `No Lag`) changes
  frame cycle budgets, so states saved under one mode may diverge from an un-loaded run in the
  other mode.
