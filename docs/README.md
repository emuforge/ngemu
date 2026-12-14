# ngemu

ngemu is an SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) emulator core written from public
documentation and tests in pure Rust. It includes its own open-source MVS/AES and Neo Geo CD
68000 BIOS, SFIX font, SM1 Z80 sound driver, and generated L0 shrink table, so your own game is
the only file required.

These pages are built from the `docs/` folder of [the repository](https://github.com/emuforge/ngemu)
at `main`. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/ngemu/compatibility/), never in these pages.

## Using and building

- **[Using ngemu](using.md)**: running cartridges and CD images, controls, menu settings, saves,
  and platform notes.
- **[Status](status.md)**: implemented hardware subsystems and apps, commandments status, and known
  gaps.
- **[Features](features.md)**: emuforge base features, Neo Geo hardware coverage, and optional
  extras.
- **[Development](development.md)**: building, `tools/check.sh`, `ngemu-dev`, `ngemu-lab`, and
  boundary-only firmware comparison.
- **[Releasing](releasing.md)**: CI workflows, published artifacts per platform, provenance
  attestations, and local release builds.
- **[Releases](releases.md)**: versioned release notes for stable tags.

## Design

- **[Architecture](architecture.md)**: crates, clocks, frame stepping order, processor/chip
  interactions, and memory/bus routing.
- **[Performance](performance.md)**: core benchmarks, profiling, and bit-for-bit verified
  optimizations.
- **[Savestates](savestates.md)**: `forge-state` container format, versioned section table, and
  compatibility rules.
- **[How it was made](how-it-was-made.md)**: owner decisions, agent work, public sources, and
  verification caveats.

## Hardware and formats

- **[The hardware](hw/README.md)**: system block diagram linking the MC68000 and Z80 processors,
  LSPC2 video, YM2610 OPNB and CDDA audio, MVS/AES cartridges and formats, Neo Geo CD / CDZ
  hardware, I/O and RTC, and the built-in BIOS, SFIX, and SM1 replacements.

ngemu is licensed under the Mozilla Public License 2.0 (`COPYING`). Full credits and sources are in
[Attribution](../ATTRIBUTION.md). No game, BIOS, or other console ROM data is included.
