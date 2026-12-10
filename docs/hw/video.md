# Video (LSPC / LSPC2)

The Neo Geo has no scrolling tilemap hardware; all backgrounds and foreground
objects are built from vertical sprite chains, overlaid by a fixed 8×8 tile HUD
layer ("fix layer"). Both are driven by the LSPC / LSPC2 video processor in
`crates/ng-video`.

## Display timing

- **Pixel clock:** 6 MHz (`24 MHz / 4`), 384 pixels (768 MC68000 cycles) per
  scanline.
- **Frame length:** 264 scanlines (NTSC, ≈ 59.1856 Hz).
- **Hardware raster counter (`REG_LSPCMODE` bits 15..7):**
  - `$0F8–$0FF`: Vertical sync (8 lines).
  - `$100–$10F`: Top border (16 lines; hidden in NTSC).
  - `$110–$1EF`: Active display (224 visible lines, `320 × 224` framebuffer).
  - `$1F0–$1FF`: Bottom border (16 lines; hidden in NTSC). VBlank IRQ triggers
    at the end of active display (`$1F0`).

## Registers (`$3C0000–$3C000F`)

| Address | Read | Write |
|---|---|---|
| `$3C0000` | Buffered VRAM word | `REG_VRAMADDR`: set VRAM address and prefetch read buffer |
| `$3C0002` | Buffered VRAM word | `REG_VRAMRW`: write word, advance address by `REG_VRAMMOD`, prefetch |
| `$3C0004` | `REG_VRAMMOD` | `REG_VRAMMOD`: signed 16-bit VRAM auto-increment |
| `$3C0006` | `(raster << 7) \| auto_anim` | `REG_LSPCMODE`: auto-anim speed (15..8), timer control (7..4), auto-anim disable (3) |
| `$3C0008` | — | `REG_TIMERHIGH`: upper 16 bits of 32-bit pixel timer reload |
| `$3C000A` | — | `REG_TIMERLOW`: lower 16 bits of reload (reloads counter if control bit 7 set) |
| `$3C000C` | — | `REG_IRQACK`: bit 2 acks VBlank, bit 1 acks timer IRQ, bit 0 acks cold-boot IRQ |

## VRAM layout

- **Lower 64 KiB (`$0000–$7FFF`, 32,768 words):**
  - `$0000–$6FFF`: `SCB1` — 384 sprites × 32 tiles × 2 words (20-bit tile index,
    8-bit palette, 2-bit/3-bit auto-animation enables, H/V flips).
  - `$7000–$74FF`: Fix tilemap — 40 columns × 32 rows (column-major), 4-bit
    palette (`0..15`) and 12-bit tile index. Visible NTSC lines cover rows 2..30.
- **Upper 4 KiB (`$8000–$85FF`):**
  - `$8000–$81FF`: `SCB2` — horizontal shrink (bits 11..8) and vertical shrink
    (bits 7..0).
  - `$8200–$83FF`: `SCB3` — Y position `(496 - Y) << 7` (bits 15..7), sticky
    horizontal-chaining bit (bit 6), and sprite height in tiles (bits 5..0;
    values `>= 33` wrap continuously over 512 lines).
  - `$8400–$85FF`: `SCB4` — X position (bits 15..7).

## Sprite shrinking and generated L0 table

Horizontal shrinking uses a 16-entry symmetric column-selection table
(`H_SHRINK_COLS`) keeping `1..=16` pixels per tile. Vertical shrinking uses a
64 KiB lookup table generated mathematically at initialization
(`generate_l0_table`) mapping lines `0..=v_shrink` uniformly across the 256
source rows of the top half and reading backwards with XOR 31 / XOR 15 for the
bottom half, without copying bytes from SNK's `000-lo.lo` mask ROM.

## Palettes (`$400000–$401FFF`)

Two 8 KiB banks (switched by `$3A000F` / `$3A001F`), each holding 256 palettes
of 16 colors (`color 0` transparent, entry `$0FFF` = backdrop). Each 16-bit
entry packs a shared dark bit (bit 15), RGB LSBs `R0/G0/B0` (bits 14..12), and
4-bit MSBs `R4..R1`, `G4..G1`, `B4..B1` (bits 11..0) into a 6-bit DAC per
channel. Global shadow mode (`$3A0001` / `$3A0011`) halves output brightness.

## Sources and known simplifications

- NeoGeo Development Wiki (`wiki.neogeodev.org`): "LSPC2", "Display timing",
  "Sprites", "Sprite shrinking", "Sprite graphics format", "Fix layer",
  "Fix graphics format", "Palettes", "L0 ROM".
- The mathematically generated L0 vertical shrink table may differ by a single
  scanline from SNK's mask ROM at rare intermediate shrink factors; full-size
  (`$FF`) sprites are an exact 1:1 identity.
- Scanlines are rendered whole once per line rather than mid-scanline per pixel.
