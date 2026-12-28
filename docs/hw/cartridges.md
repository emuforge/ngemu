# Cartridges and Formats (MVS / AES)

Neo Geo MVS and AES cartridges consist of separate ROM chips wired directly to the 68000, LSPC2,
Z80, and YM2610 buses (`P`, `S`, `M`, `V`, and `C` ROMs), implemented in
`crates/ngemu-core/src/cartridge.rs`.

## Supported formats

- **MAME `.zip` ROM sets (encrypted, protected, unencrypted, and merged):**
  `crates/ngemu-cart-prot` matches archive entries by IEEE CRC-32 and uncompressed size against
  the 283-set Neo Geo MVS manifest (163 parents, 120 clones), loading root parent ROMs cleanly
  from merged archives (such as `kof2000.zip` containing a `kof2000n/` clone subdirectory),
  performing post-load layout rearrangements (`SwapP1Halves`, `SwapCChunks6M`, `SwapCChunks8M`,
  `CopyAdpcmB`, etc.), decrypting protected ROMs, and attaching runtime protection devices
  (`CMC42`, `CMC50`, `SMA`, `PCM2`, `KOF2002`, `PVC`, `NEO-MVH`, `ALPHA-8921`, `KOF98`, `MSlugX`,
  `SBP`, `KOG`, 8 KiB cart SRAM, and audited bootlegs).
- **Unlisted / decrypted MAME `.zip` fallback:** Archives that do not match a manifest entry
  fall back to filename classification (`*-p1.rom`, `*-c1.rom`, `.p1`, `.sp1`, `.s1`, `.m1`,
  `.v1`, decrypted `*d-*.rom`) while ignoring clone subdirectories when root ROMs are present.
  - Automatically detects byte-swapped (little-endian) P-ROMs via the 7-byte `"NEO-GEO"` vs
    `"EN-OEG"+"O"` header at `$000100` (across all header version bytes such as `$00`, `$01`,
    `$10`), handles 2 MiB P1 ROMs whose fixed 1 MiB bank sits in the upper half, and normalizes
    4 MiB banked `P2` ROMs wired with inverted `A21` (`PROG42G-COM` boards where bank-ID words at
    `$0FFFF0` or `$0FFFE0` read `[2, 3, 0, 1]`).
  - Interleaves odd/even C-ROM pairs (`c1`+`c2`, `c3`+`c4`, ...) into linear 128-byte 16x16 sprite
    tiles (`[bp0, bp1, bp2, bp3]` per 8-pixel row) and packs them for LSPC2, normalizing 4 MiB
    (32 Mbit) C-ROM mask dumps wired with `NEO-273` inverted `!C_A20` (pin 47) where tile `$0000`
    sits in the upper 2 MiB half.
  - Separates early pre-`NEO-PCM` split-bus V-ROM sets (`v11`, `v12`, ... on ADPCM-A `SDRAD` and
    `v21`, `v22`, ... on ADPCM-B `SDPAD`) into distinct `v_rom_a` and `v_rom_b` buffers, while
    sharing unified `NEO-PCM` V-ROM sets (`v1`, `v2`, ...) across both channels.
  - Infers `NEO-CMC` type-2 fix-layer bankswitching for unlisted decrypted KOF 2000 dumps
    (NGH `$0257`) with S-ROMs larger than 128 KiB, and reverses the four 128 KiB banks of the
    legacy pre-decrypted `257d-s1.rom` layout (CRC-32 `0x8d1f51fd`) from logical `[3, 2, 1, 0]`
    order into the hardware `[0, 1, 2, 3]` order expected by `NEO-CMC`'s inverted (`^ 3`) VRAM
    bank bits.
- **TerraOnion `.neo` single-file images:** Reads the 4 KiB `"NEO"` header followed by raw `P`,
  `S`, `M`, `V1`, `V2`, and pre-interleaved `C` blocks.

## Banking and board hardware

- **Standard bankswitching (`$2FFFF0..$2FFFFF`):** Writes select a 1 MiB P-ROM bank mapped at
  `$200000..$2FFFFF` from the upper P-ROM region (`>= 1 MiB`).
- **`NEO-PVC` runtime hardware (`$2FE000..$2FFFFF`):**
  - 8 KiB internal RAM (`$2FE000..$2FFFFF` minus registers).
  - Hardware color unpack: writing a 16-bit Neo Geo palette word to `$2FFFE0..$2FFFE1` unpacks it
    into `$2FFFE2` (G), `$2FFFE3` (B), `$2FFFE4` (D/LSB), and `$2FFFE5` (R).
  - Hardware color pack: writing G, B, D, R to `$2FFFE8..$2FFFEB` packs a 16-bit palette word
    readable at `$2FFFEC..$2FFFED`.
  - Bank registers (`$2FFFF0..$2FFFF3`): supports both the `NEO-PVC` 24-bit bank address formula
    and standard 1 MiB bank index writes used by decrypted sets.
- **Title identification:** Deterministic lowercase hex SHA-1 over canonical `P`, `S`, `M`, `V`,
  and `C` buffers so `.zip` and `.neo` representations of the same cartridge share one ID.

## Walkthrough: loading a MAME `.zip` cartridge set

1. `Cartridge::from_bytes` inspects the magic bytes: `"NEO\0"` routes to the TerraOnion `.neo`
   loader, while `"PK"` opens the `.zip` archive via `forge-zip`.
2. Archive members are sorted into `P`, `S`, `M`, `V1` (ADPCM-A), `V2` (ADPCM-B), and odd/even `C`
   buckets by filename pattern.
3. `P` ROMs are checked for byte-swapped `"NEO-GEO"` headers and normalized (including 2 MiB
   upper-half P1 layout and `PROG42G-COM` inverted `A21` P2 banks); the NGH ID at `$000108` is
   parsed and `NEO-PVC` board presence is detected.
4. Odd/even `C` ROM pairs are interleaved into 128-byte tiles (with 4 MiB `NEO-273` `!C_A20`
   half-swap normalization) and pre-packed via `ng_video::pack_sprite_tile_range`.
5. Canonical buffers are hashed with SHA-1 to produce `title_id` (matching `apps/ngemu-lab/games.tsv`
   and `apps/ngemu-libretro`'s `forge-c` identification hook).

## Sources and known gaps

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map", "Bankswitching", "NEO-PVC",
  "Cartridge header", "V ROM", "PCM".
- TerraOnion `.neo` file format specification.
- Audited `BSD-3-Clause` MAME `mame0289` sources (isolated in `crates/ngemu-cart-prot`, see
  [Attribution](../../ATTRIBUTION.md)) for cartridge ROM decryption, protection devices, and the
  283-set MVS manifest.
