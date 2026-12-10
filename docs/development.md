# Development

You need the Rust toolchain that `rust-toolchain.toml` names.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; before every push
tools/check.sh clippy   # only one of its parts: format, clippy, tests, licenses or markdown
```

`tools/check.sh` also needs two tools:

```
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

## Playing

Document how to run `target/release/ngemu` with a game file, its default controls, any console
settings in the menu, and how to build `ngemu-libretro` and `ngemu-wasm` once those crates exist.

## Without a window (`ngemu-dev`)

Document only the subcommands, flags, and Cargo features that `ngemu-dev` actually implements
(`run`, `core`, `verify`, `reload`, `shot`, and comparing two builds with `forge`'s
`tools/builds.py`). If this console has a BIOS, boot ROM, or firmware replacement and `ngemu-dev`
implements the opt-in `firmware` Cargo feature (`--features firmware` with `compare`), document
that here per [the harness's firmware rules](https://github.com/emuforge/harness/blob/main/guides/firmware.md).

## The lab (`ngemu-lab`)

Document how to run `ngemu-lab` (`sweep`, `summary`, `steady`, `identify`) and what identifies a
title in `apps/ngemu-lab/games.tsv` once the lab exists.

## This documentation

It is the Markdown in `docs/`, and emuforge.org makes the pages. The harness says
[how it is written](https://github.com/emuforge/harness/blob/main/guides/documentation.md), and
`forge-docs check .` (part of `tools/check.sh`) validates every page and link.
