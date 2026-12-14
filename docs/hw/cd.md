# Neo Geo CD / CDZ Hardware

The Neo Geo CD and CDZ replace cartridge ROMs with 7 MiB of DRAM loaded from an ISO-9660 CD-ROM,
paired with Red Book CDDA audio tracks and 8 KiB of internal backup RAM
(`crates/ngemu-core/src/cd.rs`).

## Memory layout

- **`$000000..$1FFFFF`:** 2 MiB PRG DRAM (`$000000..$00007F` overlaid by CD BIOS vectors while
  `REG_SWPBIOS` is active).
- **`$E00000..$EFFFFF`:** 1 MiB upload window mapped to SPR DRAM (4 MiB in four 1 MiB banks via
  `$FF01A1`), PCM DRAM (1 MiB in two 512 KiB banks via `$FF01A3`), Z80 DRAM (64 KiB), or FIX DRAM
  (128 KiB), selected by `REG_TRANSAREA` (`$FF0105`). Neo Geo CD `.SPR` files and Sprite DRAM store
  each 8-pixel row's bitplanes in `[bp1, bp0, bp3, bp2]` order (16-bit byte-swapped relative to
  cartridge C-ROM `[bp0, bp1, bp2, bp3]`); `CdHardware` XORs Sprite DRAM offsets by `1` on
  upload/readback and incrementally re-packs affected tiles so LSPC2 decodes standard bitplane
  order directly.
- **`$800000..$803FFF` (odd bytes):** 8 KiB internal battery-backed save RAM.
- **`$FF0000..$FF01FF`:** Neo Geo CD system control registers:

| Address | Register | Purpose |
|---|---|---|
| `$FF0004` / `$FF000E` | `NEO-GRC` IRQ mask / ack | Routes vectored 68000 interrupts: `IPL 1` = LSPC2 VBlank (vector 26, `$000068`), `IPL 2` = CD decoder/drive IRQs (vectors 21 to 23, `$000054..$00005C`), `IPL 3` = LSPC2 Timer (vector 25, `$000064`) |
| `$FF0061` | `REG_STARTDMA` | Bit 6 triggers LC8953 / `NEO-GRC` DMA immediately |
| `$FF0064..$FF0073` | DMA parameters | Source address, destination address, fill value, and transfer length |
| `$FF007E` | `REG_DMAMODE` | Microcode word selecting 16/32-bit fill or copy (`$FFDD`, `$FDDD`/`$FE6D`, `$FFCD`, `$FFED`) |
| `$FF0101` / `$FF0103` | LC8951 CDC | CD-ROM decoder register index and data |
| `$FF0105` | `REG_TRANSAREA` | Upload window target: `0` = SPR, `1` = PCM, `4` = Z80, `5` = FIX |
| `$FF0111` | `REG_DISBLSPR` | Active-high sprite disable (`1` = sprites off, `0` = sprites on) |
| `$FF0115` | `REG_DISBLFIX` | Active-high fix layer disable (`1` = fix off, `0` = fix on) |
| `$FF0119` | `REG_ENVIDEO` | Active-high master video enable (`1` = video on, `0` = video off) |
| `$FF0161` / `$FF0163` | CDD serial | CD drive serial status and command nibbles |
| `$FF0183` | Z80 reset | `0` = Z80 held in reset (safe for Z80 RAM upload), `1` = Z80 running |
| `$FF01A1` / `$FF01A3` | Upload bank select | Active 1 MiB SPR bank (`0..3`) and 512 KiB PCM bank (`0..1`) |

## Walkthrough: booting a Neo Geo CD disc via `IPL.TXT` and `BIOSF_LOADFILE`

1. Disc images (`.cue`/`.bin`, `.chd`, and `.zip`-wrapped images) are opened through `forge-disc`,
   which exposes Mode 1 2,048-byte user sectors and Red Book CDDA audio tracks.
2. At reset, the built-in Neo Geo CD BIOS (`crates/ng-bios/src/cd.rs`) calls `BIOSF_LOAD_IPL`,
   which reads sector 16 (ISO-9660 Primary Volume Descriptor, verifying `"CD001"`), walks the root
   directory records, and opens `IPL.TXT`.
3. Each line of `IPL.TXT` names a file, target bank, and destination offset. Files are routed by
   extension into DRAM:
   - `.PRG`, `.A80`, `.ACM`, `.AAT`: loaded into 2 MiB PRG DRAM.
   - `.SPR`: loaded into 4 MiB Sprite DRAM (with byte-offset XOR 1 and packed tile refresh).
   - `.OBJ`: decompressed per-sector from zero-run RLE sprite streams into Sprite DRAM.
   - `.PCM`: loaded into 1 MiB ADPCM-A PCM DRAM.
   - `.FIX`: loaded into 128 KiB Fix DRAM (`fix_ram_nonempty` marks fix data ready).
   - `.Z80`: loaded into 64 KiB Z80 DRAM.
   - `.PAT`: parsed as 10-byte Z80 sound sample table patch records applied directly to Z80 RAM.
4. At runtime, games load new stages via `BIOSF_LOADFILE` / `BIOSF_LOADFILEX` (each entry is a
   NUL-terminated 8.3 filename immediately followed by a 1-byte bank, optional 1-byte even
   alignment pad, and 32-bit offset) or transfer RAM buffers via `BIOSF_UPLOAD` (reading
   `BIOS_UPZONE` at `$10FEDA` low nibble `0`/`8` = PRG, `1` = FIX, `2`/`7` = SPR/OBJ, `3` = Z80,
   `4` = PCM, `5` = PAT, `BIOS_UPBANK` at `$10FEDB`, `BIOS_UPDEST` at `$10FEF4`, `BIOS_UPSRC` at
   `$10FEF8`, and `BIOS_UPSIZE` at `$10FEFC`).
5. Background music tracks stream via `BIOSF_CDDACMD` (`$00xx` loop, `$01xx` play once, `$02xx`
   pause, `$03xx` resume, `$04xx`..`$07xx` stop) and mix at 44,100 Hz with YM2610 audio.

## Sources and known simplifications

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "NeoGeo CD", "CD-ROM", "IPL.TXT",
  "BIOSF_LOADFILE", "BIOSF_CDDACMD", "LC8951".
- ECMA-119 / ISO-9660 specification.
- Disc loading defaults to fast/instant high-level BIOS loading; cycle-accurate low-level
  LC8951/CDD sector streaming (needed for custom non-BIOS loaders, authentic 1x/2x drive pacing,
  and booting a developer's own CD BIOS dump) is simplified.
