# Processors (MC68000 and Z80)

The SNK Neo Geo uses two independent processors running off a shared 24 MHz
master clock:

- **Main CPU:** Motorola MC68000 at 12 MHz (`master / 2`), executing game logic,
  video updates, input handling, and system/BIOS calls.
- **Sound CPU:** Zilog Z80 at 4 MHz (`master / 6`), driving the Yamaha YM2610
  sound chip (`forge-z80`).

## MC68000 (`ng-m68000`)

`crates/ng-m68000` is our own implementation of the Motorola MC68000 written
from Motorola's *M68000 Family Programmer's Reference Manual* and *MC68000
User's Manual*.

### Architectural details

- **Address bus:** 24-bit external bus (`addr & 0x00FF_FFFF`), big-endian word
  and long transfers, with MC68000 Address Error exceptions (vector 3, 7-word
  stack frame) on odd word/long accesses and odd instruction fetches.
- **Stack pointers:** Separate User Stack Pointer (`USP`) and Supervisor Stack
  Pointer (`SSP`) selected by `SR` bit 13 (`S`). Byte `(A7)+` and `-(A7)`
  accesses adjust `A7` by 2 to keep the stack word-aligned.
- **Interrupts:** 3-bit priority mask in `SR` bits 10..8 (`IPL`). Levels 1–6 are
  level-triggered and masked when `level <= IPL`; level 7 (NMI) is
  edge-triggered and unmasked. `Bus::next_interrupt` allows lazy polling so
  peripherals are not caught up on every instruction.
- **Neo Geo IRQ wiring:**
  - **MVS / AES:** IPL 1 = VBlank (`LSPC2`), IPL 2 = Raster / Display Position
    Timer (`LSPC2`), IPL 3 = Cold Boot / Watchdog reset pending.
  - **Neo Geo CD / CDZ:** IPL 1 = CD Decoder IRQ, IPL 2 = VBlank (`LSPC2`),
    IPL 3 = CD Drive communication / HBlank. (Note the swapped VBlank priority
    relative to cartridge hardware.)
- **Savestates:** Serialized in section `M68K` (version 1) via `forge-state`.

## Z80 (`forge-z80`)

The sound CPU uses `forge`'s shared `forge-z80` crate at 4 MHz:

- **Memory map (MVS / AES):**
  - `$0000–$7FFF`: Fixed 32 KiB ROM (SM1 BIOS sound ROM when `REG_BIOSFIX` is
    active, or cartridge M1 bank 0).
  - `$8000–$BFFF`: 16 KiB bankable M1 window (`in` port `$0B` selects bank).
  - `$C000–$DFFF`: 8 KiB bankable M1 window (`in` port `$0A` selects bank).
  - `$E000–$EFFF`: 4 KiB bankable M1 window (`in` port `$09` selects bank).
  - `$F000–$F7FF`: 2 KiB bankable M1 window (`in` port `$08` selects bank).
  - `$F800–$FFFF`: 2 KiB Z80 work RAM.
- **Memory map (Neo Geo CD / CDZ):**
  - `$0000–$FFFF`: 64 KiB Z80 RAM (loaded by the 68000 via CD upload area; no
    M1 bankswitching).
- **I/O ports (low byte):**
  - `$00` read: command byte written by the 68000 (`REG_SOUND`); `$00` write:
    clear NMI / acknowledge.
  - `$04–$07`: YM2610 register/data ports (`$04` addr A, `$05` data A, `$06`
    addr B, `$07` data B).
  - `$08–$0B` read: upper byte of port address selects the M1 ROM bank for the
    corresponding window (`2K`, `4K`, `8K`, `16K`).
  - `$08` write: enable Z80 NMI (`$18` write: disable Z80 NMI).
  - `$0C` write: reply byte readable by the 68000 at `REG_SOUND` (`$320000`).
- **Interrupts:** YM2610 Timer A / Timer B drive Z80 `/INT` (IM 1); a 68000
  write to `$320000` drives Z80 `/NMI` when NMI is enabled.

## Sources and known simplifications

- Motorola *M68000 Family Programmer's Reference Manual* and *MC68000 User's
  Manual* (Section 8 instruction timing tables).
- NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map", "Z80 memory
  map", "Z80 port map", "Interrupts".
- Instruction timings in `ng-m68000` use Motorola's per-instruction cycle counts
  rather than sub-instruction prefetch micro-cycles; bus accesses within an
  instruction occur at instruction start cycle `at`.
