# Cartridges and Formats (MVS / AES)

Neo Geo MVS and AES cartridges consist of separate ROM chips wired directly to
the 68000, LSPC2, Z80, and YM2610 buses (`P`, `S`, `M`, `V`, and `C` ROMs),
implemented in `crates/ngemu-core/src/cartridge.rs`.

## Supported formats

- **MAME `.zip` ROM sets (unencrypted / decrypted):** Classifies `P`, `S`, `M`,
  `V`, and `C` files from standard MAME naming conventions (`*-p1.rom`,
  `*-c1.rom`, `.p1`, `.sp1`, `.s1`, `.m1`, `.v1`, decrypted `*d-*.rom`).
  - Automatically detects byte-swapped (little-endian) P-ROMs via the
    `"NEO-GEO\0"` vs `"EN-OEG\0O"` header at `$000100`, and handles 2 MiB P1
    ROMs whose fixed 1 MiB bank sits in the upper half.
  - Interleaves odd/even C-ROM pairs (`c1`+`c2`, `c3`+`c4`, …) into linear
    128-byte 16×16 sprite tiles (`[bp0, bp1, bp2, bp3]` per 8-pixel row).
- **TerraOnion `.neo` single-file images:** Reads the 4 KiB `"NEO"` header
  followed by raw `P`, `S`, `M`, `V1`, `V2`, and pre-interleaved `C` blocks.

## Banking and board hardware

- **Standard bankswitching (`$2FFFF0–$2FFFFF`):** Writes select a 1 MiB P-ROM
  bank mapped at `$200000–$2FFFFF` from the upper P-ROM region (`>= 1 MiB`).
- **`NEO-PVC` runtime hardware (`$2FE000–$2FFFFF`):** Provides 8 KiB internal
  RAM, hardware color unpack (`$2FFFE0` → `$2FFFE2–$2FFFE5`) and pack
  (`$2FFFE8–$2FFFEB` → `$2FFFEC–$2FFFED`), and PVC bank registers
  (`$2FFFF0–$2FFFF7`).
- **Title identification:** Deterministic lowercase hex SHA-1 over canonical
  `P`, `S`, `M`, `V`, and `C` buffers so `.zip` and `.neo` representations of
  the same cartridge share one ID.

## Sources and known gaps

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map",
  "Bankswitching", "NEO-PVC", "Cartridge header".
- TerraOnion `.neo` file format specification.
- Proprietary cartridge encryption ASICs (`CMC42`, `CMC50`, `SMA`, `PCM2`,
  `PVC` ROM ciphers) are not included in this pure from-scratch core;
  unencrypted and decrypted MAME `.zip` sets and `.neo` files run directly.
