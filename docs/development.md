# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```bash
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
tools/check.sh clippy   # only one of its parts: format, clippy, tests, licenses or markdown
```

`tools/check.sh` also needs two tools:

```bash
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

## Playing

Build and run the standalone app (`apps/ngemu`) with any `.neo` cartridge,
unencrypted/decrypted MAME `.zip` cartridge set, or Neo Geo CD `.cue`, `.chd`,
or zipped disc image:

```bash
cargo build --release -p ngemu
target/release/ngemu /path/to/game.zip
```

- **Default controls:** D-pad / arrow keys, `A` (south), `B` (east), `C` (west),
  `D` (north), `Start`, `Select`, `L1` (MVS Coin), and `R1` (MVS Service). Press
  `F1` or `Escape` for the menu overlay.
- **Core settings in the menu:**
  - `System`: `MVS (Arcade)` (default) or `AES (Home Console)` (applied on reset).
  - `Region`: `Auto`, `Japan`, `USA`, or `Europe` (applied on reset).
  - `CD Speed`: `Fast` (default), `CDZ (2x)`, or `CD (1x)`.
- **Libretro core:** `cargo build --release -p ngemu-libretro` produces
  `target/release/libngemu_libretro.so` (or `.dylib` / `.dll`).
- **WebAssembly core:** `cargo build --release -p ngemu-wasm --target wasm32-unknown-unknown`
  produces `target/wasm32-unknown-unknown/release/ngemu_wasm.wasm`.

## Without a window (`ngemu-dev`)

`apps/ngemu-dev` provides headless stepping, screenshots, determinism and
savestate verification, and BIOS diagnostics:

```bash
cargo run --release -p ngemu-dev -- run --frames 300 --screenshot out.ppm /path/to/game.zip
cargo run --release -p ngemu-dev -- verify --frames 200 /path/to/game.zip
cargo run --release -p ngemu-dev -- core --frames 200 --out core.bin /path/to/game.zip
cargo run --release -p ngemu-dev -- reload --frames 200 /path/to/game.zip
cargo run --release -p ngemu-dev -- calls --frames 300 /path/to/game.zip
cargo run --release -p ngemu-dev -- inspect --frames 60 --only 000122 --mem 000100:64 /path/to/game.zip
```

Supported flags: `--frames N`, `--system mvs|aes`, `--region jp|us|eu`,
`--script mvs|cd`, `--screenshot PATH.ppm`, `--wav PATH.wav`, `--out FILE`,
`--headless`, `--seed N`, `--no-video`, `--no-audio`, `--state FILE`,
`--only HEX`, and `--mem ADDR:LEN`.

### Boundary-only firmware comparison (`--features firmware`)

To compare the built-in BIOS against a dump of your own Neo Geo console strictly
at the game↔BIOS call boundary (registers, work RAM, VRAM, and SRAM, without
printing or copying any BIOS ROM bytes), enable the opt-in `firmware` Cargo
feature per [the harness's firmware rules](https://github.com/emuforge/harness/blob/main/guides/firmware.md):

```bash
cargo run --release -p ngemu-dev --features firmware -- compare \
  --firmware /path/to/your-own-bios.rom --frames 1200 /path/to/game.zip
```

## The lab (`ngemu-lab`)

`apps/ngemu-lab` runs unattended compatibility sweeps over the retail catalog in
`apps/ngemu-lab/games.tsv` (`forge-sweep`):

```bash
cargo build --release -p ngemu-lab
target/release/ngemu-lab sweep /path/to/your/games --out results/
target/release/ngemu-lab summary results/
target/release/ngemu-lab steady /path/to/game.zip
target/release/ngemu-lab identify /path/to/game.zip
```

Cartridges in `apps/ngemu-lab/games.tsv` are identified by the lowercase SHA-1
of their canonical `P`, `S`, `M`, `V`, and `C` ROM buffers (so `.zip` and `.neo`
dumps of the same release share one ID). Neo Geo CD discs are identified by the
lowercase SHA-1 of their track TOC, ISO-9660 primary volume descriptor, and
`IPL.TXT`.

## This documentation

It is the Markdown in `docs/`, and emuforge.org makes the pages. The harness says
[how it is written](https://github.com/emuforge/harness/blob/main/guides/documentation.md), and
`forge-docs check .` (part of `tools/check.sh`) validates every page and link.
