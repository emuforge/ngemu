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
  `REG_TRANSAREA` (`$FF0105`). Neo Geo CD `.SPR` files and Sprite DRAM store
  each 8-pixel row's bitplanes in `[bp1, bp0, bp3, bp2]` order (16-bit
  byte-swapped relative to cartridge C-ROM `[bp0, bp1, bp2, bp3]`); `CdHardware`
  XORs Sprite DRAM offsets by `1` on upload/readback so LSPC2 decodes standard
  bitplane order directly.
- **`$800000–$803FFF` (odd bytes):** 8 KiB internal battery-backed save RAM.
- **`$FF0000–$FF01FF`:** Neo Geo CD system control registers:
  - `$FF0004` / `$FF000E`: CD IRQ mask and pending/acknowledge. The Neo Geo CD
    `NEO-GRC` interrupt controller drives vectored 68000 interrupts: `IPL 1` =
    LSPC2 VBlank (vector 26 / `$000068`), `IPL 2` = CD decoder/drive IRQs
    (vectors 21–23 / `$000054–$00005C`), and `IPL 3` = LSPC2 Timer (vector 25 /
    `$000064`).
  - `$FF0061` (`REG_STARTDMA`, bit 6 trigger), `$FF0064–$FF0073` (source,
    destination, fill value, length), and `$FF007E` (`REG_DMAMODE`, microcode
    word selecting 16/32-bit fill or copy such as `$FFDD`, `$FDDD`/`$FE6D`,
    `$FFCD`, and `$FFED`): LC8953 / NEO-GRC DMA controller.
  - `$FF0101` / `$FF0103`: LC8951 CDC register index and data.
  - `$FF0105`: `REG_TRANSAREA` (0 = SPR, 1 = PCM, 4 = Z80, 5 = FIX).
  - `$FF0111` (`REG_DISBLSPR`, active-high disable), `$FF0115` (`REG_DISBLFIX`,
    active-high disable), `$FF0119` (`REG_ENVIDEO`, active-high enable).
  - `$FF0161` / `$FF0163`: CDD serial status and command nibbles.
  - `$FF0183`: Z80 reset release (`0` = held in reset, `1` = running).
  - `$FF01A1` / `$FF01A3`: SPR and PCM upload bank selectors.

## Disc loading and CDDA

Disc images (`.cue`/`.bin`, `.chd`, and `.zip`-wrapped images) are opened via
`forge-disc`. On boot, the built-in CD BIOS reads `IPL.TXT` from the ISO-9660
root directory (sector 16 PVD -> root directory records) and loads `.PRG`,
`.A80`/`.ACM`/`.AAT` (PRG DRAM), `.SPR` (Sprite DRAM), `.OBJ` (per-sector
zero-run RLE compressed sprites decompressed into Sprite DRAM), `.PCM` (ADPCM
DRAM), `.FIX` (Fix DRAM), `.Z80` (Z80 DRAM), and `.PAT` (10-byte Z80 sound
sample table patch records) files into the corresponding DRAM zones. Runtime
`BIOSF_LOADFILE` / `BIOSF_LOADFILEX` parse each entry as a NUL-terminated 8.3
filename immediately followed by a 1-byte bank, optional 1-byte alignment pad,
and 32-bit offset; `BIOSF_UPLOAD` reads `BIOS_UPZONE` (`$10FEDA`, low nibble
`0`/`8` = PRG, `1` = FIX, `2`/`7` = SPR/OBJ, `3` = Z80, `4` = PCM, `5` = PAT,
ignoring upper transfer flag bits such as `$13`), `BIOS_UPBANK` (`$10FEDB`),
`BIOS_UPDEST` (`$10FEF4`), `BIOS_UPSRC` (`$10FEF8`), and `BIOS_UPSIZE`
(`$10FEFC`). CDDA audio tracks (44,100 Hz 16-bit LE stereo) are streamed via
`BIOSF_CDDACMD` (`$00xx` loop, `$01xx` play once, `$02xx` pause, `$03xx`
resume, `$04xx`..`$07xx` stop) and mixed directly with YM2610 audio.

## Sources and known simplifications

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "NeoGeo CD", "CD-ROM",
  "IPL.TXT", "BIOSF_LOADFILE", "BIOSF_CDDACMD", "LC8951".
- ECMA-119 / ISO-9660 specification.
- Disc loading defaults to fast/instant loading; low-level LC8951/CDD sector
  timing for custom non-BIOS loaders is a work in progress.
