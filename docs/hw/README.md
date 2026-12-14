# The hardware

How the SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) hardware and game formats work, and how ngemu
emulates them in pure Rust. Each page documents what the code implements, its register or memory
map, step-by-step hardware flows, its public sources, and any known gaps or approximations.

## Hardware map

```text
                       24 MHz Master Crystal
                                 |
         +-----------------------+-----------------------+
         |                       |                       |
   12 MHz (/2)              6 MHz (/4)              8 MHz (/3) & 4 MHz (/6)
         |                       |                       |
  +------+--------+       +------+--------+       +------+---------------+
  |   MC68000     |<----->|    LSPC2      |       | Z80 (4 MHz)          |
  |   Main CPU    | $3C.. | Video & Timer |       | $04-$07 -> YM2610    |
  |  [hw/cpu.md]  | $40.. | [hw/video.md] |       | (FM + SSG + ADPCM)   |
  +--+----+----+--+       +-------+-------+       | [hw/audio.md]        |
     |    |    |                  |               +----------+-----------+
     |    |    |  $320000 Latch   |                          |
     |    |    +------------------+--------------------------+
     |    |                       |                          |
     |    |          +------------+------------+             |
     |    |          |   Cartridge (MVS/AES)   |             |
     |    |          | P, S, M, V1/V2, C ROMs  |-------------+
     |    +--------->| NEO-273 / NEO-PVC       |
     |               |   [hw/cartridges.md]    |
     |               +-------------------------+
     |               |  or Neo Geo CD / CDZ    |
     |               | 7 MiB DRAM, LC8953 DMA, |
     |               | LC8951/CDD, NEO-GRC,    |
     |               | Red Book CDDA           |
     |               |       [hw/cd.md]        |
     |               +-------------------------+
     |
     +-----> Built-in BIOS / SFIX / SM1 ($C00000) [hw/bios.md]
     +-----> I/O, 74HC259 Latches, SRAM, Card, uPD4990A RTC [hw/io.md]
```

## Subsystems

- **[Processors (MC68000 and Z80)](cpu.md):** 12 MHz MC68000 (`ng-m68000`) and 4 MHz Z80
  (`forge-z80`), full 24-bit 68000 and 16-bit Z80 memory maps, interrupt routing on MVS/AES vs
  Neo Geo CD, and the 68k-to-Z80 sound command handshake.
- **[Video (LSPC / LSPC2)](video.md):** Scanline timing, `$3C0000..$3C000F` registers, lower/upper
  VRAM layout (`SCB1..SCB4` and fix tilemap), horizontal and vertical sprite shrinking with the
  mathematically generated L0 table, dual-bank 16-bit palettes, and scanline render walkthrough.
- **[Audio (YM2610 OPNB and CDDA)](audio.md):** 4 FM channels, 3 SSG channels (`forge-ym2149`),
  6 ADPCM-A channels, 1 ADPCM-B channel, Z80 port interface, Timers A/B, 55.5 kHz to 44.1 kHz
  resampling, and Neo Geo CD Red Book CDDA mixing.
- **[Cartridges and Formats (MVS / AES)](cartridges.md):** MAME `.zip` and TerraOnion `.neo`
  loaders, P/S/M/V/C bus wiring, split-bus `V1x`/`V2x` ROMs, `NEO-273` `!C_A20` and `PROG42G-COM`
  `A21` normalization, `$2FFFF0` banking, and `NEO-PVC` RAM/color-pack hardware.
- **[Neo Geo CD / CDZ Hardware](cd.md):** 7 MiB DRAM layout, `$FF0000..$FF01FF` control registers,
  `NEO-GRC` vectored interrupts, LC8953 DMA modes, ISO-9660 `IPL.TXT` / `BIOSF_LOADFILE` /
  `BIOSF_UPLOAD` / `.OBJ` RLE / `.PAT` loading walkthrough, and CDDA playback.
- **[I/O, Controllers, Saves, and RTC](io.md):** Active-low controller ports, MVS hardware DIPs,
  8-frame watchdog, 74HC259 addressable system latches (`$3A0000..$3A001F`), MVS/CD/Card save RAM,
  and the NEC uPD4990A serial BCD calendar protocol.
- **[Built-in BIOS, SFIX, and SM1 Replacements](bios.md):** Open-source MVS/AES and Neo Geo CD
  68000 BIOSes, Soft DIPs, System ROM math tables, 8x8 SFIX font, SM1 Z80 sound driver, boot and
  `SYSTEM_IO` walkthrough, and `forge-firmware` boundary observations.
