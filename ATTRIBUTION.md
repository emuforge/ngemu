# Attribution

**ngemu is our own implementation, written from public documentation and
tests,** and not a port of another emulator. Our code is MPL-2.0 (`COPYING`). It
is not called a clean room: AI agents write it with a person, and what they
learned in their training cannot be ruled out.
[How it was made](docs/how-it-was-made.md) records the process, and
[the harness](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md)
has the general rules.

It rests on the public hardware research of many people. They have no part in
ngemu: please report its problems here, and not to them. If somebody is missing
or something is wrong, please say so: that comes first.

## The people whose research it rests on

- **The NeoGeo Development Wiki contributors ([wiki.neogeodev.org](https://wiki.neogeodev.org/))**,
  for public hardware documentation of the SNK Neo Geo MVS, AES, and Neo Geo CD /
  CDZ: 68000 and Z80 memory maps, LSPC / LSPC2 sprite and fix-layer video
  architecture, vertical/horizontal shrinking, palette RAM and dark/shadow bits,
  NEO-C1 / NEO-B1 / NEO-F0 / NEO-ZMC / NEO-PVC registers, cartridge banking,
  memory card interface, CD DRAM banking, CD DMA and LC8951 CDC registers, and
  documented MVS/AES/CD BIOS entry points and work RAM variables.
- **Motorola**, for the public *M68000 Family Programmer's Reference Manual* and
  *MC68000 User's Manual*.
- **Zilog**, for the public *Z80 CPU User Manual*.
- **Yamaha**, for public OPN / OPNB (YM2610) and SSG (YM2149 / AY-3-8910)
  application notes and technical documentation.
- **NEC**, for the public uPD4990A serial real-time clock data sheet.
- **Sanyo**, for public LC8951 CD-ROM decoder documentation.
- **SingleStepTests (`SingleStepTests/m68000` and `SingleStepTests/z80`, MIT)**,
  by Tom Harte and contributors, for single-instruction processor test suites
  (run from outside this repository when `$CHIP_TESTS` is set).
- **smkdan, jwestfall69, and contributors (`neogeo-diag-bios`)** and **Artemio
  Urbina / Dustin Dembrosky (`240p Test Suite` for Neo Geo, GPL)**, for public
  diagnostic and test ROMs runnable from outside this repository.

## Built-in BIOS, SFIX, SM1, and L0 replacements

ngemu includes its own open-source replacements for the MVS/AES 68000 BIOS,
Neo Geo CD 68000 BIOS, SFIX system font, SM1 Z80 system sound driver, and
mathematically generated L0 vertical sprite-shrink table. They rest on public
documentation, what games call and read from outside, and (where noted in
`docs/hw/bios.md` and `docs/hw/cd.md`) boundary-only observations of
SNK's BIOS run from dumps of a developer's own consoles via `forge-firmware`
([rules](https://github.com/emuforge/harness/blob/main/guides/firmware.md)).
SNK's ROMs were never disassembled, and none of their bytes are in this
repository. What this cannot rule out: a routine that behaves identically at the
boundary can resemble the original, and an agent that wrote it may have known of
the original from training.

## Ported cartridge decryption, protection, and manifest (`crates/ngemu-cart-prot`, BSD-3-Clause)

By owner decision, `crates/ngemu-cart-prot` is isolated in its own `BSD-3-Clause`
crate (`crates/ngemu-cart-prot/LICENSE`) and ported from audited `BSD-3-Clause`
sources of pinned MAME `mame0289` (annotated tag
`d0b7160e54874fa58f553614db373d73100d5ecb`, commit
`f34f02505e32c1993c6a782b6814232cbfc74e36`):

- `src/mame/snk/neogeo.cpp`, `src/mame/snk/neopcb.cpp` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/cmc.cpp`, `cmc.h`, `prot_cmc.cpp`, `prot_cmc.h` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/pcm2.cpp`, `pcm2.h`, `prot_pcm2.cpp`, `prot_pcm2.h` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/sma.cpp`, `sma.h`, `prot_sma.cpp`, `prot_sma.h` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/pvc.cpp`, `pvc.h`, `prot_pvc.cpp`, `prot_pvc.h` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/kof2k2.cpp`, `kof2k2.h`, `prot_kof2k2.cpp` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/fatfury2.cpp`, `fatfury2.h`, `prot_fatfury2.cpp`, `prot_fatfury2.h` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/kof98.h`, `prot_kof98.cpp`, `mslugx.h`, `prot_mslugx.cpp` (`BSD-3-Clause`)
- `src/devices/bus/neogeo/sbp.cpp`, `prot_misc.cpp`, `boot_misc.cpp`, `boot_kof2k2.cpp`,
  `boot_svc.cpp`, `boot_kof2k3.cpp`, `prot_kof2k3bl.cpp`, `boot_cthd.cpp`, `prot_cthd.cpp`,
  `boot_kof10th.cpp` (`BSD-3-Clause`)
- `src/devices/machine/alpha_8921.cpp`, `alpha_8921.h` (`BSD-3-Clause`)

The rest of `ngemu` remains our own `MPL-2.0` implementation written from public
documentation and tests.

## Not used

- The source code of FBNeo, Geolith, ares, GnGeo, NeoCD-Libretro, Nebula,
  Kawaks, Raine, MAME 2003 / 2010, or any HDL/FPGA core.
- SNK's MVS, AES, or Neo Geo CD BIOS, SFIX, SM1, or L0 ROM bytes or any
  disassembly of them.
- Leaked or confidential documents or SDKs.

## Crates that it is built with

`cargo deny check` checks that the license of each dependency is allowed
(`deny.toml`).

| Crate | By | License | Used for |
|---|---|---|---|
| [forge](https://github.com/emuforge/forge) (`forge-state`, `forge-z80`, `forge-ym2149`, `forge-disc`, `forge-firmware`, `forge-app`, `forge-libretro`, `forge-wasm`, `forge-sweep`) | emuforge | MPL-2.0 (`forge-libretro` includes libretro types from `libretro.h`, MIT) | savestates, Z80 CPU, YM2149 SSG, CD images, firmware boundary watching, standalone app, libretro core, WebAssembly core, and compatibility lab |

- This software is based in part on the work of the Independent JPEG Group
  (through the `jpeg-encoder` crate, which writes screenshots).
