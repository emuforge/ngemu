# Cartridges and Formats (MVS / AES)

Neo Geo MVS and AES cartridges consist of separate ROM chips wired directly to
the 68000, LSPC2, Z80, and YM2610 buses (`P`, `S`, `M`, `V`, and `C` ROMs),
implemented in `crates/ngemu-core/src/cartridge.rs`.

## Supported formats

- **MAME `.zip` ROM sets (unencrypted / decrypted):** Classifies `P`, `S`, `M`,
  `V`, and `C` files from standard MAME naming conventions (`*-p1.rom`,
  `*-c1.rom`, `.p1`, `.sp1`, `.s1`, `.m1`, `.v1`, decrypted `*d-*.rom`).
  - Automatically detects byte-swapped (little-endian) P-ROMs via the 7-byte
    `"NEO-GEO"` vs `"EN-OEG"+"O"` header at `$000100` (across all header
    version bytes such as `$00`, `$01`, `$10`), handles 2 MiB P1 ROMs whose
    fixed 1 MiB bank sits in the upper half, and normalizes 4 MiB banked `P2`
    ROMs wired with inverted `A21` (`PROG42G-COM` boards where bank-ID words at
    `$0FFFF0` or `$0FFFE0` read `[2, 3, 0, 1]`).
  - Interleaves odd/even C-ROM pairs (`c1`+`c2`, `c3`+`c4`, …) into linear
    128-byte 16×16 sprite tiles (`[bp0, bp1, bp2, bp3]` per 8-pixel row), and
    normalizes 4 MiB (32 Mbit) C-ROM mask dumps wired with `NEO-273` inverted
    `!C_A20` (pin 47) where tile `$0000` sits in the upper 2 MiB half.
  - Separates early pre-`NEO-PCM` split-bus V-ROM sets (`v11`, `v12`, ... on
    ADPCM-A `SDRAD` and `v21`, `v22`, ... on ADPCM-B `SDPAD`) into distinct
    `v_rom_a` and `v_rom_b` buffers, while sharing unified `NEO-PCM` V-ROM sets
    (`v1`, `v2`, ...) across both channels.
- **TerraOnion `.neo` single-file images:** Reads the 4 KiB `"NEO"` header
  followed by raw `P`, `S`, `M`, `V1`, `V2`, and pre-interleaved `C` blocks.

## Banking and board hardware

- **Standard bankswitching (`$2FFFF0–$2FFFFF`):** Writes select a 1 MiB P-ROM
  bank mapped at `$200000–$2FFFFF` from the upper P-ROM region (`>= 1 MiB`).
- **`NEO-PVC` runtime hardware (`$2FE000–$2FFFFF`):** Provides 8 KiB internal
  RAM, hardware color unpack (`$2FFFE0` → `$2FFFE2` G, `$2FFFE3` B, `$2FFFE4`
  D, `$2FFFE5` R) and pack (`$2FFFE8–$2FFFEB` → `$2FFFEC–$2FFFED`), and PVC
  bank registers (`$2FFFF0–$2FFFF3`, supporting both the `NEO-PVC` address
  formula and standard 1 MiB bank writes used by decrypted sets).
- **Title identification:** Deterministic lowercase hex SHA-1 over canonical
  `P`, `S`, `M`, `V`, and `C` buffers so `.zip` and `.neo` representations of
  the same cartridge share one ID.

## Sources and known gaps

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map",
  "Bankswitching", "NEO-PVC", "Cartridge header", "V ROM", "PCM".
- TerraOnion `.neo` file format specification.
- Proprietary cartridge encryption ASICs (`CMC42`, `CMC50`, `SMA`, `PCM2`,
  `PVC` ROM ciphers) are not included in this pure from-scratch core;
  unencrypted and decrypted MAME `.zip` sets and `.neo` files run directly.
