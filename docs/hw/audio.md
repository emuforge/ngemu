# Audio (YM2610 OPNB and CDDA)

The Neo Geo sound subsystem pairs a 4 MHz Zilog Z80 (`forge-z80`) with a Yamaha YM2610 (OPNB)
clocked at 8 MHz (`24 MHz / 3`), implemented in `crates/ng-ym2610`. On Neo Geo CD / CDZ, Red Book
CDDA stereo audio is mixed with the YM2610 output.

## YM2610 sound generators

Native synthesis runs at `8,000,000 / 144 = 55,555.56 Hz` (`216` MC68000 cycles per sample) and is
resampled to `44,100 Hz` interleaved stereo `i16` in `ngemu-core`:

- **FM (4 channels x 4 operators):** Yamaha OPN phase modulation with 8 algorithms, 3-bit Op 1
  feedback, ADSR envelope generator (clocked every 3 FM samples), Channel 2 3-slot mode, LFO AM,
  and per-channel L/R panning.
- **SSG (3 channels):** Yamaha YM2149F-compatible tone/noise/envelope generator provided by
  `forge-ym2149`, clocked at 2 MHz (`36` clocks per FM sample).
- **ADPCM-A (6 channels):** Fixed `18,518.5 Hz` (`1/3` of FM rate) 4-bit to 12-bit ADPCM channels
  with per-channel L/R pan, 5-bit channel level, 6-bit master level, 256-byte start/end alignment,
  and 1 MiB bank-boundary wrap.
- **ADPCM-B (1 channel):** Variable-rate (Delta-N, up to 55.5 kHz) 4-bit to 16-bit Delta-T channel
  with linear interpolation, loop mode, L/R pan, and 8-bit volume (present on MVS/AES; unused on
  Neo Geo CD).

## Z80 port interface

| Port | Read | Write |
|---|---|---|
| `$04` | Status 0 (bit 1 = Timer B, bit 0 = Timer A) | Port A register address |
| `$05` | SSG readback (when addr `<= $0F`) | Port A register data (SSG, ADPCM-B, timers, FM ch 1 to 2) |
| `$06` | Status 1 masked by `$1C` (bit 7 = B EOS, bits 5..0 = A1 to A6 EOS; masked bits in `$1C` do not latch on EOS) | Port B register address |
| `$07` | `$FF` | Port B register data (ADPCM-A, FM ch 5 to 6) |

## Timers and interrupts

- **Timer A (10-bit):** Period `(1024 - reload) * 144` YM2610 clocks.
- **Timer B (8-bit):** Period `(256 - reload) * 16 * 144` YM2610 clocks.
- Both drive Z80 `/INT` (IM 1) when enabled in register `$27`.

## Walkthrough: scanline audio synthesis and CDDA mixing

1. At the end of every scanline (`finish_scanline`), `Console` adds 768 MC68000 cycles to
   `ym_cycle_rem` and computes `fm_samples = ym_cycle_rem / 216` (3 or 4 native samples per line).
2. For each native sample, `audio_phase` advances by `44100.0 / 55555.56` and `ssg_clocks`
   accumulates 36 clocks:
   - When `audio_phase < 1.0`, YM2610 steps timers, FM envelopes/phase, and ADPCM channels without
     computing the final mixed output sample (`step_sample_opts(..., false, 0)`).
   - When `audio_phase >= 1.0`, `audio_phase` wraps by `-1.0` and `step_sample_opts(..., true, ssg_clocks)`
     advances `forge-ym2149` by the accumulated SSG clocks and emits a stereo `(yl, yr)` pair.
3. On Neo Geo CD, each emitted 44,100 Hz sample reads one 16-bit LE stereo frame from the active
   Red Book CDDA track via `CdHardware::next_cdda_sample()`, scales it by the optional `cdda_volume`
   percentage (`0%` to `200%`), and saturating-adds it to `(yl, yr)`.
4. In `apps/ngemu`, if the optional `Arcade low-pass filter` extra is enabled, a single-pole IIR
   filter (`~7.5 kHz` rolloff at 44.1 kHz) runs over the frame's output buffer before host playback.

## Sources and known simplifications

- Yamaha YM2608/YM2610 OPN/OPNB public application documentation.
- NeoGeo Development Wiki (`wiki.neogeodev.org`): "YM2610", "ADPCM codecs".
- SSG-EG looping envelope modes and LFO phase modulation (PMS) are not yet implemented; LFO
  amplitude modulation (AMS), standard ADSR envelopes, and all four synthesis sections are
  implemented.
