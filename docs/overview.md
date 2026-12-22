# SNK Neo Geo games, with built-in BIOS

ngemu plays games for the SNK Neo Geo MVS, AES, and Neo Geo CD / CDZ from MAME `.zip` sets (encrypted
and merged ones too), `.neo` cartridge images, and `.cue`/`.bin`, `.chd`, or zipped CD images.
**There is no proprietary BIOS, SFIX, SM1, or L0 ROM to supply:** ngemu includes its own
open-source replacements for both MVS/AES and Neo Geo CD / CDZ, so **your own game is the only file
it needs**.

Builds are published for Linux (x86-64 and arm64, glibc and musl), macOS (universal), iOS (arm64),
Windows (x86-64), Android (arm64), libretro / `forge-c`, and WebAssembly. [Status](status.md) says
what is implemented and where the known gaps are.

## Where it comes from

ngemu is our own implementation in pure Rust under MPL-2.0, written from public hardware
documentation and tests, with Neo Geo MVS cartridge decryption, protection devices, and the
283-set ROM manifest isolated in a dedicated `BSD-3-Clause` crate (`crates/ngemu-cart-prot`)
ported from audited `BSD-3-Clause` MAME `mame0289` sources. It rests on the public research
of the NeoGeo Development Wiki contributors, Motorola, Zilog, Yamaha, NEC, Sanyo, MAMEdev
(for the ported cartridge crate), and the SingleStepTests project, built on emuforge's shared
`forge` crates.
[Attribution](../ATTRIBUTION.md) has the full list.

## What we added

- **Built-in MVS, AES, and Neo Geo CD BIOS replacements:** Programmatically assembled 68000 BIOSes,
  our own 8x8 SFIX font, SM1 Z80 sound driver, and mathematically generated L0 vertical shrink
  table ([Built-in BIOS](hw/bios.md)), so players supply only their own games.
- **One core for MVS, AES, and CD / CDZ:** Cartridge mode switches between MVS arcade and AES home
  console across Japan, USA, and Europe regions, with built-in BIOS Soft DIP controls (Free Play,
  Difficulty, Blood & violence) and Neo Geo CD / CDZ support in the same core ([Using ngemu](using.md)).
- **Bit-for-bit verified core optimization:** Two optimization rounds achieved a 2.37x cumulative
  speedup across six MVS and CD benchmark titles, running 1,862 to 2,939 fps headlessly on a Ryzen
  9 5950X ([Performance](performance.md)).
- **Default-built optional extras:** Live per-game `CPU Speed` (`Accurate` / `No Lag`, via
  `extras/turbo`), horizontal overscan crop (`320x224` to `304x224`), arcade button macros (`A+B`,
  `C+D`, `A+B+C`) and deterministic autofire, arcade cabinet low-pass filter, CD audio volume mix,
  and high-score persistence controls, all outside the pure core ([Features](features.md)).
