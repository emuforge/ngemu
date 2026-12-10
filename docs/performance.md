# Performance

Every optimization in `ngemu` is verified bit-for-bit against the previous build
across memory, framebuffer, audio samples, savestate bytes, and `--headless`
execution using `forge/tools/builds.py compare --headless` and timed with
`builds.py times`.

All optimizations live in the single standard release build (`#![forbid(unsafe_code)]`,
no alternate fast paths or build flags that alter output).

## Benchmark setup

- **CPU:** AMD Ryzen 9 5950X (Linux x86_64)
- **Baseline commit:** `db858b8` (`ngemu-dev --release` built before optimization)
- **Workload:** 1,800 frames per game (`--seed 42`, deterministic active input),
  5 alternating rounds via `builds.py times --rounds 5`
- **Correctness check:** 900 frames per game via `builds.py compare --headless`
  across all 6 titles (`6/6 same` on RAM, picture, audio, savestate, and headless core)

## Results

| Game | Hardware | Baseline (µs/frame) | Optimized (µs/frame) | Ratio | Throughput |
|---|---|---:|---:|---:|---:|
| *Windjammers* | MVS cart | 1,068.1 | 521.5 | 0.488× | ~1,918 fps |
| *Metal Slug* | MVS cart | 1,002.3 | 532.9 | 0.532× | ~1,877 fps |
| *The King of Fighters '98* | MVS cart | 1,195.4 | 580.1 | 0.485× | ~1,724 fps |
| *The King of Fighters 2003* | MVS NEO-PVC | 1,229.8 | 627.3 | 0.510× | ~1,594 fps |
| *Samurai Shodown II* | MVS cart | 1,091.6 | 545.5 | 0.500× | ~1,833 fps |
| *Soccer Brawl* | Neo Geo CD | 963.3 | 466.1 | 0.484× | ~2,145 fps |
| **Geometric mean (6 games)** | | | | **0.500×** | **2.00× speedup** |

### Hardware counter totals (`perf stat`, 1,800 frames including load)

| Game | Metric | Baseline | Optimized | Change |
|---|---|---:|---:|---:|
| *The King of Fighters '98* | `instructions:u` | 38.27 B | 18.97 B | −50.4% |
| *The King of Fighters '98* | `cycles:u` | 11.61 B | 6.42 B | −44.7% |
| *Metal Slug* | `instructions:u` | 30.03 B | 15.12 B | −49.7% |
| *Metal Slug* | `cycles:u` | 9.23 B | 5.14 B | −44.3% |

## What was changed and why output is identical

### Video (`ng-video` / `Lspc2`)

- **Direct RGBA palette caches (`pal_rgba_normal`, `pal_rgba_shadow`):** Updated on
  `write_palette`, CD bulk palette DMA (`rebuild_palette_cache_bank`), and savestate
  load. Replaces per-pixel double indirection through the 256 KiB `color_lut` with a
  single L1-resident palette lookup.
- **Dirty-tracked active sprite list and per-scanline sprite cache:** Decodes SCB2/3/4
  sticky chains once when `vram_high` changes instead of 224 times per frame, and
  buckets visible sprites per scanline at `y == 0` while still counting off-screen-X
  sprites toward the 96-sprites-per-line hardware limit. Mid-frame `vram_high` writes
  invalidate the line cache and fall back to scanning `active_sprites` so raster splits
  remain exact.
- **Identity `v_shrink == 0xFF` fast path:** Skips the 64 KiB `l0_table` lookup when
  no vertical shrinking is applied (where L0 is the identity mapping across all 512
  lines).
- **Pre-packed 4bpp cartridge sprite tiles (`pack_sprite_tiles`):** After computing
  the cartridge SHA-1 `title_id`, converts read-only cartridge `C`-ROM from planar
  quadrants into adjacent `[left, right]` packed 4bpp `u32` pairs (same 128 bytes/tile,
  zero extra memory). Planar tiles (Neo Geo CD `spr_ram`) unpack via a 1 KiB
  `BITPLANE_EXPAND` table.
- **Unshrunk full-width and opaque fast paths:** Writes on-screen unshrunk 16-pixel
  sprite halves directly into `row_out.as_chunks_mut::<4>()`, skipping empty halves
  and using branchless 8-pixel stores when all 8 pixels are opaque.
- **Cached CD fix RAM non-empty flag:** Tracks whether `cd.fix_ram` holds any non-zero
  byte (recomputed on savestate load) instead of scanning 128 KiB 264 times per frame.

### CPUs and bus (`ng-m68000`, `ngemu-core`)

- **Scanline-batched 68000 execution (`Cpu::run_while`):** Takes `self.m68k` once per
  scanline instead of per instruction and stays in a tight loop inside `ng-m68000`
  whenever PC is outside the built-in BIOS `TRAP #15` region.
- **Selective IRQ cache invalidation (`Bus::write_may_affect_ipl`):** Plain Work RAM
  writes no longer force `check_interrupt` on the next instruction; only writes to
  LSPC2 (`$3C0000..$3FFFFF`) and CD control (`$FF0000..$FFFFFF`) invalidate
  `next_irq_check`.
- **Hot/cold 68000 bus split and slice P-ROM reads:** Keeps the common ROM/RAM regions
  inline in `M68kView` while moving I/O, palette, BIOS, SRAM, and CD register decode
  to `#[cold] #[inline(never)]` slow paths, eliminating 64-bit modulo divisions and
  shrinking instruction-cache footprint across `ng-m68000`.
- **Inlined EA and ALU helpers:** Inlines `resolve_ea`, `read_ea`, `write_ea`,
  `resolve_control_ea`, `alu_add`, and `alu_sub` so `Size` constant-propagates at
  each opcode site.
- **Z80 bus fast paths:** Inlines `Z80View::fetch` and `Z80View::read` (checking
  `addr < 0x8000` first, removing `% rom.len()` divisions) and returns `u64::MAX`
  from `Z80View::next_interrupt` when YM2610 `/IRQ` is inactive during a scanline
  slice (timers only advance after the Z80 slice finishes).

### Audio (`ng-ym2610`, `ngemu-core`)

- **Cached FM operator phase increments (`phase_inc`):** Recomputed only on frequency,
  detune, multiplier, or Ch2 3-slot register writes and savestate load instead of
  888,888 times per second.
- **Silent FM channel and high-attenuation fast paths:** Returns `0` immediately in
  `eval_op` when `att10 >= 832` (guaranteed zero output), skips EG rate computation
  when `EnvState::Off`, and advances only `phase` and `out_prev` when all four
  operators on a channel are off.
- **Dropped-sample synthesis and SSG clock batching (`step_sample_opts`):** When
  55.555 kHz → 44.1 kHz resampling drops a native sample (~20.6% of samples), timers,
  LFO, FM phases/EG/Op1 feedback, and ADPCM state still advance identically while
  Op2–Op4 evaluation and output mixing are skipped, and `forge-ym2149` clocks are
  batched to the next emitted sample (or scanline end).
- **Removed modulo divisions in ADPCM-A and ADPCM-B ROM reads.**

## Standalone app verification

Running the full desktop binary (`target/release/ngemu`) on *Metal Slug* under
`xvfb-run` (`--volume 0 --frames 180`) completed 180 frames in 3.07 s with 0 late
frames, 0 audio underruns, and no video errors.
