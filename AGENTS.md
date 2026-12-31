# ngemu: rules for agents and humans

ngemu is an SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) emulator core in Rust,
part of [emuforge](https://emuforge.org). It is **our own implementation,
written from public documentation and tests** under **MPL-2.0**, and not a port
of another emulator. Start from the
[harness](https://github.com/emuforge/harness): it has
[the ten commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
the [spec](https://github.com/emuforge/harness/blob/main/guides/spec.md),
the [rules](https://github.com/emuforge/harness/blob/main/guides/rules.md),
[how an emulator is written from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md),
[how a console's own program is replaced](https://github.com/emuforge/harness/blob/main/guides/firmware.md),
and [cores and front ends](https://github.com/emuforge/harness/blob/main/guides/frontends.md).
They all hold here. MUST, SHOULD and MAY are used as in RFC 2119.

- Keep `docs/` (including `docs/using.md`, `docs/status.md`, `docs/features.md`,
  `docs/development.md`, `docs/releasing.md`, `docs/releases.md`, `docs/architecture.md`,
  `docs/savestates.md`, `docs/hw/*.md`, and `ROADMAP.md`) in sync with code changes in the same
  piece of work (no HTML, no em dashes, no per-game compatibility counts, verified with
  `forge-docs check .`). Always update `docs/releases.md` on `main` before cutting a version tag
  ([documentation](https://github.com/emuforge/harness/blob/main/guides/documentation.md)).
- `ATTRIBUTION.md` names the public documentation, data sheets, and test suites
  this rests on, and what was not used.

## Sources (strictly enforced)

- **Used:** public hardware documentation (`wiki.neogeodev.org`), chip makers'
  public data sheets (Motorola M68000, Zilog Z80, Yamaha YM2610/YM2149, NEC
  uPD4990A, Sanyo LC8951), published measurements, test data and test programs
  (run from outside the repository unless their license permits committing), and
  what games do from outside.
- **Not used:** the source code of any other Neo Geo emulator (MAME, FBNeo,
  Geolith, ares, GnGeo, NeoCD-Libretro, etc.) in any language or form, including
  HDL/FPGA cores; leaked or confidential documents; disassemblies or bytes of
  SNK's MVS, AES, or Neo Geo CD BIOS, SFIX, SM1, or L0 ROMs.
- **Watching the original BIOS:** allowed only from a developer's own console
  dumps, run through `ngemu-dev`'s `firmware` Cargo feature with `forge-firmware`
  at the call boundary only ([firmware](https://github.com/emuforge/harness/blob/main/guides/firmware.md)).
  No instruction inside the BIOS ROM is logged, and no BIOS bytes ever enter
  this repository, commits, logs, or docs. Every change to our BIOS replacements
  states what was observed.

## Code

- Every crate has `#![forbid(unsafe_code)]`. A crate that cannot is named here,
  with the reason, and each `unsafe` block says why it is sound.
- `crates/ngemu-core` is a core that others build on, through emuforge's own
  interface. It has no code for libretro or any other front end. Its settings are
  data, including a cartridge system setting (`MVS` / `AES`), region setting, and
  CD drive speed setting. A game can be unloaded and another loaded, and several
  cores can run at once.
- It is published as one binary for each platform: standalone, `--core`, a
  library with the C API, and a libretro core (plus WebAssembly via
  `apps/ngemu-wasm`). How it is started decides which. The modes, the app's
  [basics](https://github.com/emuforge/harness/blob/main/guides/frontends.md#the-basics),
  the menu, the wrapping and the button mapping are forge's, and ngemu has none
  of its own.
- The core has the
  [base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
  and stays pure. Anything else (HD textures, shaders, cheats) is an
  [extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras).
- There is one
  [standard build](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-standard-build).
  No Cargo feature or environment variable may change what the core does or how
  fast it is; developer switches (`firmware` in `ngemu-dev`) are off by default
  and never in any published or measured build.
- The core is deterministic. It reads no clock, random source, file or
  environment variable.
- Savestates use forge's `forge-state`. Each section has a version, and older
  ones are still read. A test records each layout.
- Emulate the hardware. Never recognise a game to treat it specially.
- Every hardware rule cites the public document, test, or game observation it
  rests on; any guess is marked as a guess and tracked in `docs/status.md`.
- `//!` on every module and `///` on every public item. Comments say what is
  true now, not how it came to be.

## Tests

- Named as a sentence that must be true. A fix has a test that fails without it.
  No test is weakened to make a check pass.
- CPU accuracy is verified against `SingleStepTests/m68000` (MIT) and
  `SingleStepTests/z80` (MIT) when `$CHIP_TESTS` is available.
- A test that needs a person's own game passes, with a printed note, when it is
  not there.

## Working

- Commit each milestone as it is built (scaffold and license, 68000 CPU,
  hardware subsystems with their `docs/hw/` pages, BIOS replacements with
  observations, app/libretro/wasm/lab/packages, playtest fixes, and optimization
  passes) once its tests pass. Never squash or bundle the build into a single
  commit.
- `tools/check.sh` (format, clippy, tests, bins, licenses, markdown) MUST pass
  before every push. Say which checks ran, and which did not.
- No AI attribution lines in commits. No comparison with another project.
