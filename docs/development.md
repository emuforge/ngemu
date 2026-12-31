# Development

You need the Rust toolchain named in `rust-toolchain.toml` (Rust 1.90+, edition 2024).

```bash
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; run before every push
tools/check.sh clippy   # one check only: format, clippy, tests, bins, licenses, or markdown
```

`tools/check.sh` also uses two tools:

```bash
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

## Building apps and cores

```bash
# Standalone app (default features: activity, turbo, overscan, audio_enhancements, autofire, hiscores)
cargo build --release -p ngemu
target/release/ngemu /path/to/game.zip

# Pure core app without optional extras
cargo build --release -p ngemu --no-default-features

# Dual-export libretro + forge-c core (target/release/libngemu_libretro.so / .dylib / .dll)
cargo build --release -p ngemu-libretro

# WebAssembly core (target/wasm32-unknown-unknown/release/ngemu_wasm.wasm)
cargo build --release -p ngemu-wasm --target wasm32-unknown-unknown
```

For full controls, settings, and platform packaging details, see [Using ngemu](using.md) and
[Releasing](releasing.md).

## Headless developer CLI (`ngemu-dev`)

`apps/ngemu-dev` provides headless stepping, screenshots, WAV capture, determinism and savestate
verification, BIOS call logging, and memory inspection:

```bash
cargo run --release -p ngemu-dev -- run --frames 300 --screenshot out.ppm /path/to/game.zip
cargo run --release -p ngemu-dev -- verify --frames 200 /path/to/game.zip
cargo run --release -p ngemu-dev -- core --frames 200 --headless --out core.bin /path/to/game.zip
cargo run --release -p ngemu-dev -- reload --frames 200 /path/to/game.zip
cargo run --release -p ngemu-dev -- calls --frames 300 --script mvs /path/to/game.zip
cargo run --release -p ngemu-dev -- inspect --frames 60 --mem 000100:64 /path/to/game.zip
```

Subcommands and options implemented in `apps/ngemu-dev/src/main.rs`:

- `run`: step frames with `--frames N`, `--headless` / `--no-video`, `--no-audio`, `--seed N`,
  `--script mvs|cd`, `--system mvs|aes`, `--region jp|us|eu`, `--screenshot PATH.ppm`,
  `--wav PATH.wav`, `--state PATH`, `--firmware PATH`.
- `verify`: compare two runs and savestate roundtrip (`--frames N`, `--seed N`, `--out FILE`).
- `core`: run and write a frame/audio digest (`--frames N`, `--seed N`, `--headless`, `--out FILE`).
- `reload`: verify loading a savestate into a fresh instance (`--frames N`, `--seed N`).
- `calls`: log game-to-BIOS calls (`--frames N`, `--script mvs|cd`, `--system mvs|aes`,
  `--region jp|us|eu`, `--firmware PATH`).
- `inspect`: dump CPU/hardware state and 68000 memory (`--frames N`, `--mem ADDR:LEN`, `--state PATH`).

### Boundary-only firmware comparison (`--features firmware`)

To compare the built-in BIOS against a dump of your own Neo Geo console strictly at the
game-to-BIOS call boundary (registers, work RAM, VRAM, and SRAM, without logging or copying any
BIOS ROM bytes), enable the opt-in `firmware` Cargo feature per
[the harness's firmware rules](https://github.com/emuforge/harness/blob/main/guides/firmware.md):

```bash
cargo run --release -p ngemu-dev --features firmware -- compare \
  --firmware /path/to/your-own-bios.rom --frames 1200 --script mvs --detail 10 --only C0044A \
  /path/to/game.zip
```

## External CPU test suites

MC68000 and Z80 single-instruction verification against `SingleStepTests/m68000` (MIT) and
`SingleStepTests/z80` (MIT) lives in the shared `forge-m68000` and `forge-z80` crates in
`emuforge/forge`, where tests run when `$CHIP_TESTS` is set and skip cleanly with a printed note
when it is absent.

## The compatibility lab (`ngemu-lab`)

`apps/ngemu-lab` runs unattended compatibility sweeps over the retail catalog in
`apps/ngemu-lab/games.tsv` (`forge-sweep`):

```bash
cargo build --release -p ngemu-lab
target/release/ngemu-lab sweep /path/to/your/games --out results/
target/release/ngemu-lab summary results/
target/release/ngemu-lab steady /path/to/game.zip
target/release/ngemu-lab identify /path/to/game.zip
```

Cartridges in `apps/ngemu-lab/games.tsv` are identified by the lowercase SHA-1 of their canonical
`P`, `S`, `M`, `V`, and `C` ROM buffers (so `.zip` and `.neo` dumps of the same release share one
ID). Neo Geo CD discs are identified by the lowercase SHA-1 of their track TOC, ISO-9660 primary
volume descriptor, and `IPL.TXT`.

## Benchmarking and documentation

- **Benchmarks:** See [Performance](performance.md) for benchmark commands and optimization rules.
- **Rustdoc:** `cargo doc --workspace --no-deps` builds API docs locally (not published to the site).
- **Markdown docs:** Every page in `docs/` is validated by `forge-docs check .` (part of
  `tools/check.sh`) following
  [the harness documentation guide](https://github.com/emuforge/harness/blob/main/guides/documentation.md).
