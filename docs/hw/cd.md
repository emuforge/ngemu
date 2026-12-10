# Neo Geo CD / CDZ Hardware

The Neo Geo CD and CDZ replace cartridge ROMs with 7 MiB of DRAM loaded from an
ISO-9660 CD-ROM, paired with Red Book CDDA audio tracks and 8 KiB of internal
backup RAM (`crates/ngemu-core/src/cd.rs`).

## Memory layout

- **`$000000–$1FFFFF`:** 2 MiB PRG DRAM (`$000000–$00007F` overlaid by CD BIOS
  vectors while `REG_SWPBIOS` is active).
- **`$E00000–$EFFFFF`:** 1 MiB upload window mapped to SPR DRAM (4 MiB in four
  1 MiB banks via `$FF01A1`), PCM DRAM (1 MiB in two 512 KiB banks via
  `$FF01A3`), Z80 DRAM (64 KiB), or FIX DRAM (128 KiB), selected by
  `REG_TRANSAREA` (`$FF0105`).
- **`$800000–$803FFF` (odd bytes):** 8 KiB internal battery-backed save RAM.
- **`$FF0000–$FF01FF`:** Neo Geo CD system control registers:
  - `$FF0004` / `$FF000E`: CD IRQ mask and pending/acknowledge (IPL 1 = CD
    decoder, IPL 2 = VBlank, IPL 3 = CD drive communication).
  - `$FF0061–$FF0073`: LC8953 DMA controller (mode/trigger, source, destination,
    fill value, length).
  - `$FF0101` / `$FF0103`: LC8951 CDC register index and data.
  - `$FF0105`: `REG_TRANSAREA` (0 = SPR, 1 = PCM, 4 = Z80, 5 = FIX).
  - `$FF0111` / `$FF0115` / `$FF0119`: Video, sprite, and fix layer enables.
  - `$FF0161` / `$FF0163`: CDD serial status and command nibbles.
  - `$FF0183`: Z80 reset release (`0` = held in reset, `1` = running).
  - `$FF01A1` / `$FF01A3`: SPR and PCM upload bank selectors.

## Disc loading and CDDA

Disc images (`.cue`/`.bin`, `.chd`, and `.zip`-wrapped images) are opened via
`forge-disc`. On boot, the built-in CD BIOS reads `IPL.TXT` from the ISO-9660
root directory (sector 16 PVD → root directory records) and loads `.PRG`,
`.SPR`, `.PCM`, `.FIX`, `.Z80`, `.PAT`, and `.OBJ` files into the corresponding
DRAM zones. CDDA audio tracks (44,100 Hz 16-bit LE stereo) are streamed and
mixed directly with YM2610 audio.

## Sources and known simplifications

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "NeoGeo CD", "CD-ROM",
  "IPL.TXT", "BIOSF_LOADFILE", "BIOSF_CDDACMD", "LC8951".
- ECMA-119 / ISO-9660 specification.
- Disc loading defaults to fast/instant loading; low-level LC8951/CDD sector
  timing for custom non-BIOS loaders is a work in progress.
