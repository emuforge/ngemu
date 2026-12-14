# Processors (MC68000 and Z80)

The SNK Neo Geo uses two independent processors running off a shared 24 MHz master crystal:

- **Main CPU:** Motorola MC68000 at 12 MHz (`master / 2`), executing game logic, video updates,
  input handling, and BIOS calls (`crates/ng-m68000`).
- **Sound CPU:** Zilog Z80 at 4 MHz (`master / 6`), driving the Yamaha YM2610 sound chip
  (`forge-z80`).

## MC68000 (`ng-m68000`)

`crates/ng-m68000` is our own implementation of the Motorola MC68000 written from Motorola's
*M68000 Family Programmer's Reference Manual* and *MC68000 User's Manual*.

### Architectural details

- **Address bus:** 24-bit external bus (`addr & 0x00FF_FFFF`), big-endian word and long transfers,
  with MC68000 Address Error exceptions (vector 3, 7-word stack frame) on odd word/long accesses
  and odd instruction fetches.
- **Stack pointers:** Separate User Stack Pointer (`USP`) and Supervisor Stack Pointer (`SSP`)
  selected by `SR` bit 13 (`S`). Byte `(A7)+` and `-(A7)` accesses adjust `A7` by 2 to keep the
  stack word-aligned.
- **Interrupts:** 3-bit priority mask in `SR` bits 10..8 (`IPL`). Levels 1 to 6 are
  level-triggered and masked when `level <= IPL`; level 7 (NMI) is edge-triggered and unmasked.
  `Bus::next_interrupt` allows lazy polling so peripherals are not caught up on every instruction.
- **Neo Geo IRQ wiring:**
  - **MVS / AES (autovectored):** IPL 1 = VBlank (`LSPC2`, `$000064`), IPL 2 = Raster / Display
    Position Timer (`LSPC2`, `$000068`), IPL 3 = Cold Boot / Watchdog reset pending (`$00006C`).
  - **Neo Geo CD / CDZ (`NEO-GRC` vectored):** IPL 1 = LSPC2 VBlank (vector 26, `$000068`),
    IPL 2 = CD Decoder / Drive IRQs (vectors 21 to 23, `$000054..$00005C`), IPL 3 = LSPC2 Timer
    (vector 25, `$000064`). Note that VBlank and Timer vector slots are swapped relative to
    cartridge hardware.
- **Savestates:** Serialized in section `M68K` (version 1) inside `NGEM` via `forge-state`
  ([Savestates](../savestates.md)).

### MC68000 24-bit memory map (`crates/ngemu-core/src/console.rs`)

| Address range | MVS / AES | Neo Geo CD / CDZ |
|---|---|---|
| `$000000..$00007F` | BIOS vector table when `bios_vectors` is set (`REG_SWPBIOS`), otherwise fixed P1 ROM | BIOS vector table when `bios_vectors` is set, otherwise PRG DRAM |
| `$000080..$0FFFFF` | Fixed 1 MiB cartridge P1 ROM | Lower 1 MiB of 2 MiB PRG DRAM |
| `$100000..$1FFFFF` | 64 KiB work RAM (mirrored across 1 MiB) | Upper 1 MiB of 2 MiB PRG DRAM (BIOS work RAM at `$10F300..$10FFFF`) |
| `$200000..$2FFFFF` | Banked 1 MiB cartridge P2 ROM (`$2FFFF0..$2FFFFF` bank select; `$2FE000..$2FFFFF` `NEO-PVC` RAM/regs on PVC boards) | Unmapped (`$FF`) |
| `$300000..$30FFFF` | Even: `REG_P1CNT`; odd read: `REG_DIPSW`; odd write: `REG_WATCHDOG` | Even: `REG_P1CNT`; odd write: `REG_WATCHDOG` |
| `$320000..$32FFFF` | Even: `REG_SOUND` (68k/Z80 latch); odd read: `REG_STATUS_A` (coins, service, RTC) | Even: `REG_SOUND`; odd read: `REG_STATUS_A` |
| `$340000..$34FFFF` | Even: `REG_P2CNT` | Even: `REG_P2CNT` |
| `$380000..$38FFFF` | Even read: `REG_STATUS_B`; odd write: `$380011` `REG_CRDBANK`, `$380051` `REG_RTCCTRL` | Even read: `REG_STATUS_B` |
| `$3A0000..$3AFFFF` | Odd writes: 74HC259 addressable system latches (`$3A0001..$3A001F`) | Odd writes: 74HC259 latches (shadow, vectors, palette bank) |
| `$3C0000..$3CFFFF` | LSPC2 video/timer/IRQ registers (`$3C0000..$3C000F`, mirrored) | LSPC2 video/timer/IRQ registers |
| `$400000..$7FFFFF` | 8 KiB active palette RAM bank (mirrored; 2 banks switched by `$3A000F`/`$3A001F`) | 8 KiB active palette RAM bank (mirrored) |
| `$800000..$BFFFFF` | 2 KiB memory card SRAM on odd bytes (mirrored; gated by card locks) | 8 KiB internal CD backup RAM on odd bytes (mirrored) |
| `$C00000..$CFFFFF` | 128 KiB MVS/AES BIOS ROM (mirrored) | 512 KiB Neo Geo CD BIOS ROM (mirrored) |
| `$D00000..$DFFFFF` | 64 KiB MVS backup SRAM (MVS only; write-gated by `sram_locked`; unmapped on AES) | Unmapped (`$FF`) |
| `$E00000..$EFFFFF` | Unmapped (`$FF`) | 1 MiB CD DRAM upload window (`SPR`, `PCM`, `Z80`, or `FIX` via `REG_TRANSAREA`) |
| `$FF0000..$FF01FF` | Unmapped (`$FF`) | Neo Geo CD control, `NEO-GRC` IRQ, LC8953 DMA, LC8951 CDC, CDD, video/Z80 control |

## Z80 (`forge-z80`)

The sound CPU uses `forge`'s shared `forge-z80` crate at 4 MHz (`256` cycles per scanline):

- **Memory map (MVS / AES):**
  - `$0000..$7FFF`: Fixed 32 KiB ROM (`SM1` built-in sound ROM while `use_bios_fix` is active,
    otherwise cartridge M1 bank 0).
  - `$8000..$BFFF`: 16 KiB bankable M1 window (`in` port `$0B` selects bank from high address byte).
  - `$C000..$DFFF`: 8 KiB bankable M1 window (`in` port `$0A` selects bank).
  - `$E000..$EFFF`: 4 KiB bankable M1 window (`in` port `$09` selects bank).
  - `$F000..$F7FF`: 2 KiB bankable M1 window (`in` port `$08` selects bank).
  - `$F800..$FFFF`: 2 KiB Z80 work RAM.
- **Memory map (Neo Geo CD / CDZ):**
  - `$0000..$FFFF`: 64 KiB Z80 RAM (uploaded by the 68000 through `$E00000..$EFFFFF` while Z80 is
    held in reset via `$FF0183 = 0`; no M1 bankswitching).
- **I/O ports (decoded on low address byte):**
  - `$00` read: command byte written by the 68000 (`REG_SOUND`); `$00` write: clear NMI / acknowledge.
  - `$04..$07`: YM2610 register/data ports (`$04` addr A, `$05` data A, `$06` addr B, `$07` data B).
  - `$08..$0B` read: upper byte of port address selects the M1 ROM bank for the `2K`, `4K`, `8K`,
    or `16K` window (cartridge mode only).
  - `$08` write: enable Z80 NMI (`$18` write: disable Z80 NMI).
  - `$0C` write: reply byte readable by the 68000 at `REG_SOUND` (`$320000`).
- **Interrupts:** YM2610 Timer A / Timer B drive Z80 `/INT` (IM 1); a 68000 write to `$320000`
  drives Z80 `/NMI` when NMI is enabled.

## Walkthrough: 68000-to-Z80 sound command handshake

1. The 68000 writes a sound command byte (for example `$03` for soft reset, or a music track code)
   to `REG_SOUND` (`$320000`).
2. `Console` stores the byte in `sound_cmd`. If `z80_nmi_enabled` is true, `z80_nmi_pending` is
   set.
3. At the end of the current 768-cycle scanline (`finish_scanline`), `forge-z80` runs 256 cycles.
   `Z80View::next_nmi` reports `at`, so the Z80 vectors immediately to `$0066` (NMI handler).
4. The Z80 NMI handler reads `IN A, ($00)` to fetch `sound_cmd`, optionally writes `OUT ($00), A`
   to clear the latch, queues the track on YM2610 ports `$04..$07`, and writes an acknowledgement
   byte (`OUT ($0C), A`) into `sound_reply`.
5. The 68000 reads `REG_SOUND` (`$320000`) on a subsequent frame or poll loop and sees `sound_reply`
   confirming the Z80 accepted the command.

## Sources and known simplifications

- Motorola *M68000 Family Programmer's Reference Manual* and *MC68000 User's Manual* (Section 8
  instruction timing tables).
- Zilog *Z80 CPU User Manual*.
- NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map", "Z80 memory map",
  "Z80 port map", "Interrupts".
- Instruction timings in `ng-m68000` use Motorola's per-instruction cycle counts rather than
  sub-instruction prefetch micro-cycles; bus accesses within an instruction occur at instruction
  start cycle `at`.
- The Z80 catches up once per scanline (256 cycles) rather than interleaving cycle-by-cycle with
  the 68000.
