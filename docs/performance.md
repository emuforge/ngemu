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

## Round 2 optimization

- **CPU:** AMD Ryzen 9 5950X (Linux x86_64)
- **Round 2 baseline commit:** `5592c3b` (`ngemu-dev --release` built after MVS/CD BIOS and loader fixes)
- **Workload:** 1,800 frames per game (`--seed 42`, deterministic active input),
  5 alternating rounds via `builds.py times --rounds 5`
- **Correctness check:** 900 frames per game via `builds.py compare --headless`
  and `builds.py reload` across 10 titles (8 MVS + 2 Neo Geo CD: *Windjammers*,
  *Metal Slug*, *The King of Fighters '98*, *The King of Fighters 2003*, *Samurai
  Shodown II*, *Real Bout Fatal Fury 2*, *Samurai Shodown IV*, *Magical Drop 2*,
  *Soccer Brawl* CD, *Art of Fighting* CD: `10/10 same`, `0 wrong` on reload)

| Game | Hardware | Round 1 (`5592c3b`) (µs/frame) | Round 2 (µs/frame) | Ratio vs R1 | Cumulative vs `db858b8` | Throughput |
|---|---|---:|---:|---:|---:|---:|
| *Windjammers* | MVS cart | 512.8 | 413.5 | 0.806× | 0.387× | ~2,418 fps |
| *Metal Slug* | MVS cart | 521.7 | 507.6 | 0.973× | 0.506× | ~1,970 fps |
| *The King of Fighters '98* | MVS cart | 559.8 | 487.5 | 0.871× | 0.408× | ~2,051 fps |
| *The King of Fighters 2003* | MVS NEO-PVC | 617.5 | 537.1 | 0.870× | 0.437× | ~1,862 fps |
| *Samurai Shodown II* | MVS cart | 569.9 | 498.9 | 0.875× | 0.457× | ~2,004 fps |
| *Soccer Brawl* | Neo Geo CD | 449.5 | 340.2 | 0.757× | 0.353× | ~2,939 fps |
| **Geometric mean (6 games)** | | | | **0.856×** | **0.422×** | **2.37× total** |

### Round 2 hardware counters (`perf stat`, 1,800 frames including load)

| Game | Metric | Round 1 (`5592c3b`) | Round 2 | Change |
|---|---|---:|---:|---:|
| *The King of Fighters '98* | `instructions:u` | 18.24 B | 15.54 B | −14.8% |
| *The King of Fighters '98* | `cycles:u` | 6.19 B | 5.54 B | −10.5% |
| *Metal Slug* | `instructions:u` | 14.84 B | 13.98 B | −5.8% |
| *Metal Slug* | `cycles:u` | 4.95 B | 4.80 B | −2.9% |

### Round 2 changes kept (and what was dropped)

- **Specialized cartridge 68000 / Z80 buses and 32-bit `read_long`/`fetch_long`/`write_long` (`ng-m68000`, `ngemu-core`):**
  `M68kCartView` borrows a frame-scoped `Arc<Cartridge>` directly, removing
  `Media` enum matching and `Arc` indirection on every 68000 fetch, read, and
  write. Native 32-bit bus methods decode Work RAM, P-ROM, and CD PRG DRAM longs
  in one check instead of two 16-bit accesses (falling back across 64 KiB /
  1 MiB boundaries). `Z80CartView` caches the scanline's M-ROM / SM1 slice.
- **Const-specialized `exec_move` and inlined `exec_bit_op` (`ng-m68000`):**
  Specializes `MOVE.B`, `MOVE.W`, and `MOVE.L` on `const SZ: u8` so `Size`
  constant-propagates through EA validation, resolution, memory access, and flag
  updates.
- **Provably invariant 68000 busy-wait loop and `STOP` fast-forward (`ng-m68000`, `ngemu-core`):**
  Inside `Cpu::run_while`, when a short backward branch (`<= 64` bytes, Trace
  off) completes a full pass with no side-effecting writes (allowing only
  idempotent re-kicks of an already-reset watchdog at `$300001`), only pure
  ROM/RAM reads (`$000080..$2FDFFF`), and identical `(d, a, sr, ssp, usp)`, the
  remaining whole iterations before `min(until, next_irq_check)` are skipped in
  O(1) (`cycles += skips * loop_cycles`). Verified cycle-for-cycle against
  single-stepping across all loop remainders and mid-iteration IRQ boundaries
  (`invariant_wait_loop_fast_forward_matches_single_step_exactly`).
- **Pre-packed Neo Geo CD sprite tile cache (`ng-video`, `ngemu-core`):**
  Mirrors CD `spr_ram` into `spr_tiles_packed` via `pack_sprite_tile_range` and
  `pack_sprite_row_at` (rebuilt on savestate load), so Neo Geo CD uses the same
  `step_scanline_packed` renderer as cartridges.
- **Fix-layer power-of-two modulo skip (`ng-video`):** Skips `% total_tiles` in
  `render_fix_on_line` when `total_tiles >= 4096`.
- **YM2610 ADPCM-A active channel bitmask and FM table/EG split (`ng-ym2610`):**
  Tracks playing (and post-EOS sample-clearing) ADPCM-A channels in a 6-bit
  mask, separates `step_fm_eg` (1-in-3 samples) from per-sample phase updates,
  skips Op2-Op4 synthesis when both L/R pans are muted, and folds the FM
  exponential shift into a 3,328-entry `exp_full` lookup table with branchless
  half-wave negation.
- **Dropped:** Branchless conditional-move (`cmov`) blitting for partially
  transparent sprite halves in `draw_sprite_row` regressed `step_scanline_packed`
  by ~0.9% on *The King of Fighters '98* and *Windjammers* due to extra
  read-modify-write traffic on mostly-transparent sprite edges, and was reverted.

## Standalone app verification

Running the full desktop binary (`target/release/ngemu`) on *Metal Slug* under
`xvfb-run` (`--volume 0 --frames 180`) completed 180 frames in 3.07 s with 0 late
frames, 0 audio underruns, and no video errors.
