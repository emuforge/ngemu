# SNK Neo Geo games

ngemu plays games for the SNK Neo Geo MVS, AES, and Neo Geo CD / CDZ from
unencrypted or decrypted MAME `.zip` sets, `.neo` cartridge images, and
`.cue`/`.bin`, `.chd`, or zipped CD images, with its own built-in MVS/AES and
Neo Geo CD BIOS replacements so no proprietary BIOS files are needed. It is
currently under active development: [Status](status.md) says what works.

## Where it comes from

ngemu is our own implementation in Rust under MPL-2.0, written from public
hardware documentation and tests rather than ported from another emulator. It
rests on the public research of the NeoGeo Development Wiki contributors,
Motorola, Zilog, Yamaha, NEC, Sanyo, and the SingleStepTests project, built on
emuforge's shared `forge` crates. [The credits](../ATTRIBUTION.md) have the full
list.

## What we added

- **Built-in MVS, AES, and Neo Geo CD BIOS replacements**, with our own SFIX
  font, SM1 Z80 sound driver, and mathematically generated L0 vertical shrink
  table, so players supply only their own games.
- **One core for MVS, AES, and CD / CDZ**, with a setting to switch cartridges
  between MVS arcade mode and AES home console mode across Japan, USA, and
  Europe regions.
- **Two rounds of bit-for-bit verified core optimization** (`2.37×` cumulative
  speedup across six MVS and CD benchmark titles, running 1,862 to 2,939 fps on
  a Ryzen 9 5950X; see [Performance](performance.md)).
- **Optional `extras/turbo` (`CPU Speed`):** Live, per-game `Accurate` / `No Lag`
  toggle baked into the app by default (`turbo` feature), injecting VSync 68000
  headroom and uncapping LSPC2 sprites per scanline while keeping audio, active
  scanline timing, and the core itself pure.
