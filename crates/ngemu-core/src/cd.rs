//! SNK Neo Geo CD / CDZ hardware: 7 MiB DRAM, upload window, DMA controller,
//! LC8951 / CDD register interface, ISO-9660 reader, `IPL.TXT` & `BIOSF_*`
//! loaders, CDDA stereo playback, and 8 KiB internal backup RAM.
//!
//! # Sources
//!
//! - NeoGeo Development Wiki (`wiki.neogeodev.org`): "NeoGeo CD", "CD-ROM",
//!   "IPL.TXT", "BIOSF_LOADFILE", "BIOSF_CDDACMD", "LC8951", "Memory mapped
//!   registers".
//! - ECMA-119 / ISO-9660 filesystem specification (Primary Volume Descriptor
//!   at LBA 16, directory records).

use std::sync::{Arc, Mutex};

use forge_disc::{Disc, SECTOR, TrackKind};
use forge_state::{StateIo, Stateful};
use sha1::{Digest, Sha1};

/// 2 MiB PRG DRAM size (`$000000–$1FFFFF`).
pub const PRG_RAM_SIZE: usize = 2 * 1024 * 1024;
/// 4 MiB Sprite DRAM size (4 × 1 MiB banks).
pub const SPR_RAM_SIZE: usize = 4 * 1024 * 1024;
/// 1 MiB ADPCM-A PCM DRAM size (2 × 512 KiB banks).
pub const PCM_RAM_SIZE: usize = 1024 * 1024;
/// 128 KiB Fix DRAM size.
pub const FIX_RAM_SIZE: usize = 128 * 1024;
/// 64 KiB Z80 RAM size.
pub const Z80_RAM_SIZE: usize = 64 * 1024;
/// 8 KiB internal Neo Geo CD backup RAM (`$800000–$803FFF` odd bytes).
pub const CD_SRAM_SIZE: usize = 8 * 1024;

/// Neo Geo CD / CDZ hardware state and loaded disc image.
#[derive(Clone)]
pub struct CdHardware {
    /// Mounted disc image (`forge-disc`), wrapped for cloneability in dev tools.
    pub disc: Arc<Mutex<Disc>>,
    /// Lowercase hex SHA-1 title ID (hashed from ISO-9660 PVD + `IPL.TXT`).
    pub title_id: String,
    /// 2 MiB 68000 Program DRAM (`$000000–$1FFFFF`).
    pub prg_ram: Vec<u8>,
    /// 4 MiB Sprite Tile DRAM.
    pub spr_ram: Vec<u8>,
    /// Pre-packed 4bpp sprite tile cache mirroring `spr_ram` (32 `u32` per 16x16 tile).
    pub spr_tiles_packed: Vec<u32>,
    /// 1 MiB ADPCM-A PCM DRAM.
    pub pcm_ram: Vec<u8>,
    /// 128 KiB Fix Tile DRAM.
    pub fix_ram: Vec<u8>,
    /// Cached flag: true if `fix_ram` contains at least one non-zero byte.
    pub fix_ram_nonempty: bool,
    /// 64 KiB Z80 Sound DRAM.
    pub z80_ram: Vec<u8>,
    /// 8 KiB battery-backed internal save RAM.
    pub backup_ram: Vec<u8>,
    /// Upload area selector (`$FF0105`: 0=SPR, 1=PCM, 4=Z80, 5=FIX).
    pub upload_zone: u8,
    /// SPR bank index for `$E00000` window (`$FF01A1`, 0..=3).
    pub spr_bank: u8,
    /// PCM bank index for `$E00000` window (`$FF01A3`, 0..=1).
    pub pcm_bank: u8,
    /// True while Z80 is held in reset (`$FF0183` == 0).
    pub z80_reset: bool,
    /// True when 68k has bus access to Z80 RAM (`$FF0149` / `$FF0129`).
    pub z80_bus_disabled: bool,
    /// CD IRQ mask (`$FF0004`).
    pub irq_mask: u16,
    /// CD IRQ pending flags (bit 5 = CD Decoder IRQ1, bit 4 = CDD IRQ3).
    pub irq_pending: u16,
    /// DMA configuration word (`$FF0061`..`$FF007F`).
    pub dma_mode: u16,
    /// DMA source address (`$FF0064`).
    pub dma_src: u32,
    /// DMA destination address (`$FF0068`).
    pub dma_dst: u32,
    /// DMA fill value (`$FF006C`).
    pub dma_val: u32,
    /// DMA transfer length in words/longs (`$FF0070`).
    pub dma_len: u32,
    /// LC8951 CDC register pointer (`$FF0101`).
    pub cdc_reg: u8,
    /// LC8951 CDC registers (`0..16`).
    pub cdc_regs: [u8; 16],
    /// CDD serial status nibbles (`$FF0161`).
    pub cdd_status: [u8; 10],
    /// CDD serial command nibbles (`$FF0163`).
    pub cdd_cmd: [u8; 10],
    /// CDD nibble index (0..10).
    pub cdd_idx: u8,
    /// CDDA playback state: currently playing audio track?
    pub cdda_playing: bool,
    /// CDDA paused flag.
    pub cdda_paused: bool,
    /// CDDA loop track flag.
    pub cdda_loop: bool,
    /// Current CDDA track number (1..=99).
    pub cdda_track: u8,
    /// Current CDDA sector LBA.
    pub cdda_lba: u32,
    /// Current CDDA byte offset within the 2352-byte sector (4 bytes per stereo 44.1 kHz sample).
    pub cdda_sector_off: usize,
    /// Cached current 2352-byte CDDA audio sector.
    cdda_buf: [u8; SECTOR],
    /// True if `cdda_buf` matches `cdda_lba`.
    cdda_buf_valid: bool,
}

impl CdHardware {
    /// Mount a Neo Geo CD `Disc` and compute its deterministic SHA-1 title ID.
    pub fn new(mut disc: Disc) -> Result<Self, String> {
        // Read ISO-9660 Primary Volume Descriptor (sector 16) to verify data track
        // and build a deterministic title ID from PVD + IPL.TXT.
        let pvd = read_iso_sector(&mut disc, 16)
            .ok_or_else(|| "disc does not contain a readable ISO-9660 sector 16".to_string())?;
        let mut hasher = Sha1::new();
        hasher.update(pvd);
        if let Some(ipl) = read_iso_file(&mut disc, "IPL.TXT") {
            hasher.update(&ipl);
        }
        let digest = hasher.finalize();
        let mut title_id = String::with_capacity(40);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut title_id, "{b:02x}");
        }

        Ok(Self {
            disc: Arc::new(Mutex::new(disc)),
            title_id,
            prg_ram: vec![0u8; PRG_RAM_SIZE],
            spr_ram: vec![0u8; SPR_RAM_SIZE],
            spr_tiles_packed: vec![0u32; SPR_RAM_SIZE / 4],
            pcm_ram: vec![0u8; PCM_RAM_SIZE],
            fix_ram: vec![0u8; FIX_RAM_SIZE],
            fix_ram_nonempty: false,
            z80_ram: vec![0u8; Z80_RAM_SIZE],
            backup_ram: vec![0u8; CD_SRAM_SIZE],
            upload_zone: 0,
            spr_bank: 0,
            pcm_bank: 0,
            z80_reset: true,
            z80_bus_disabled: false,
            irq_mask: 0,
            irq_pending: 0,
            dma_mode: 0,
            dma_src: 0,
            dma_dst: 0,
            dma_val: 0,
            dma_len: 0,
            cdc_reg: 0,
            cdc_regs: [0; 16],
            cdd_status: [0; 10],
            cdd_cmd: [0; 10],
            cdd_idx: 0,
            cdda_playing: false,
            cdda_paused: false,
            cdda_loop: false,
            cdda_track: 0,
            cdda_lba: 0,
            cdda_sector_off: 0,
            cdda_buf: [0; SECTOR],
            cdda_buf_valid: false,
        })
    }

    /// Reset transient CD DRAM and registers (preserves internal backup RAM and disc).
    pub fn reset(&mut self) {
        self.prg_ram.fill(0);
        self.spr_ram.fill(0);
        self.spr_tiles_packed.fill(0);
        self.pcm_ram.fill(0);
        self.fix_ram.fill(0);
        self.fix_ram_nonempty = false;
        self.z80_ram.fill(0);
        self.upload_zone = 0;
        self.spr_bank = 0;
        self.pcm_bank = 0;
        self.z80_reset = true;
        self.z80_bus_disabled = false;
        self.irq_mask = 0;
        self.irq_pending = 0;
        self.dma_mode = 0;
        self.dma_src = 0;
        self.dma_dst = 0;
        self.dma_val = 0;
        self.dma_len = 0;
        self.cdc_reg = 0;
        self.cdc_regs = [0; 16];
        self.cdd_status = [0; 10];
        self.cdd_cmd = [0; 10];
        self.cdd_idx = 0;
        self.cdda_playing = false;
        self.cdda_paused = false;
        self.cdda_loop = false;
        self.cdda_track = 0;
        self.cdda_lba = 0;
        self.cdda_sector_off = 0;
        self.cdda_buf_valid = false;
    }

    /// Read from the `$E00000–$EFFFFF` DRAM upload window.
    ///
    /// Neo Geo CD sprite DRAM stores bitplanes in `[bp1, bp0, bp3, bp2]` byte
    /// order (`wiki.neogeodev.org`, "Sprite graphics format"), whereas LSPC2
    /// expects `[bp0, bp1, bp2, bp3]`. XORing sprite DRAM addresses by `1`
    /// keeps both 68k uploads/readbacks and LSPC2 rendering exact.
    pub fn read_upload_byte(&self, off: u32) -> u8 {
        let o = (off as usize) & 0xF_FFFF;
        match self.upload_zone {
            0 => self.spr_ram[(usize::from(self.spr_bank & 3) * 0x10_0000 + o) ^ 1],
            1 => self.pcm_ram[usize::from(self.pcm_bank & 1) * 0x8_0000 + ((o >> 1) & 0x7_FFFF)],
            4 => self.z80_ram[(o >> 1) & 0xFFFF],
            5 => self.fix_ram[o & 0x1_FFFF],
            _ => 0xFF,
        }
    }

    /// Write to the `$E00000–$EFFFFF` DRAM upload window.
    pub fn write_upload_byte(&mut self, off: u32, val: u8) {
        let o = (off as usize) & 0xF_FFFF;
        match self.upload_zone {
            0 => {
                let idx = (usize::from(self.spr_bank & 3) * 0x10_0000 + o) ^ 1;
                self.spr_ram[idx] = val;
                forge_ng_video::pack_sprite_row_at(&self.spr_ram, &mut self.spr_tiles_packed, idx);
            }
            1 => {
                if o & 1 != 0 {
                    self.pcm_ram
                        [usize::from(self.pcm_bank & 1) * 0x8_0000 + ((o >> 1) & 0x7_FFFF)] = val;
                }
            }
            4 => {
                if o & 1 != 0 {
                    self.z80_ram[(o >> 1) & 0xFFFF] = val;
                }
            }
            5 => {
                self.fix_ram[o & 0x1_FFFF] = val;
                if val != 0 {
                    self.fix_ram_nonempty = true;
                }
            }
            _ => {}
        }
    }

    /// Parse `IPL.TXT` from the disc root and load all listed files into DRAM.
    pub fn load_ipl(&mut self) -> Result<(), String> {
        let ipl_bytes = {
            let mut disc = self.disc.lock().expect("disc mutex");
            read_iso_file(&mut disc, "IPL.TXT")
        }
        .ok_or_else(|| "IPL.TXT not found on Neo Geo CD".to_string())?;
        let text = String::from_utf8_lossy(&ipl_bytes);
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(char::from(0x1A)) {
                break;
            }
            // Format: FILENAME.EXT,BANK,OFFSET (hex)
            let mut parts = line.split(',');
            let Some(fname) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let bank =
                parts.next().and_then(|s| u8::from_str_radix(s.trim(), 16).ok()).unwrap_or(0);
            let offset =
                parts.next().and_then(|s| u32::from_str_radix(s.trim(), 16).ok()).unwrap_or(0);
            self.load_named_file(fname, bank, offset)?;
        }
        Ok(())
    }

    /// Load a single named file from the ISO-9660 disc into the DRAM region
    /// determined by its extension (`.PRG`, `.SPR`, `.PCM`, `.FIX`, `.Z80`,
    /// `.PAT`, `.OBJ`).
    pub fn load_named_file(&mut self, name: &str, bank: u8, offset: u32) -> Result<(), String> {
        let upper = name.trim().to_ascii_uppercase();
        let data = {
            let mut disc = self.disc.lock().expect("disc mutex");
            read_iso_file(&mut disc, &upper)
        }
        .ok_or_else(|| format!("CD file not found: {upper}"))?;
        let ext = upper.rsplit('.').next().unwrap_or("");
        let off = offset as usize;

        match ext {
            "PRG" => {
                let end = (off + data.len()).min(self.prg_ram.len());
                if off < end {
                    self.prg_ram[off..end].copy_from_slice(&data[..end - off]);
                }
            }
            "SPR" => {
                self.write_spr_bytes(bank, offset, &data);
            }
            "OBJ" => {
                let decompressed = decompress_obj(&data);
                self.write_spr_bytes(bank, offset, &decompressed);
            }
            "PCM" => {
                let base = usize::from(bank & 1) * 0x8_0000 + off;
                let end = (base + data.len()).min(self.pcm_ram.len());
                if base < end {
                    self.pcm_ram[base..end].copy_from_slice(&data[..end - base]);
                }
            }
            "FIX" => {
                let end = (off + data.len()).min(self.fix_ram.len());
                if off < end {
                    let slice = &data[..end - off];
                    self.fix_ram[off..end].copy_from_slice(slice);
                    if !self.fix_ram_nonempty && slice.iter().any(|&b| b != 0) {
                        self.fix_ram_nonempty = true;
                    }
                }
            }
            "Z80" => {
                let end = (off + data.len()).min(self.z80_ram.len());
                if off < end {
                    self.z80_ram[off..end].copy_from_slice(&data[..end - off]);
                }
            }
            "PAT" => {
                self.apply_pat(&data, bank, offset);
            }
            _ => {
                // Fallback: load into PRG RAM at offset.
                let end = (off + data.len()).min(self.prg_ram.len());
                if off < end {
                    self.prg_ram[off..end].copy_from_slice(&data[..end - off]);
                }
            }
        }
        Ok(())
    }

    /// Write Neo Geo CD `.SPR` bytes into Sprite DRAM, swapping each 16-bit
    /// byte pair (`[bp1, bp0, bp3, bp2]` → `[bp0, bp1, bp2, bp3]`).
    pub fn write_spr_bytes(&mut self, bank: u8, offset: u32, data: &[u8]) {
        let base = usize::from(bank & 3) * 0x10_0000 + offset as usize;
        write_spr_swapped(&mut self.spr_ram, base, data);
        forge_ng_video::pack_sprite_tile_range(
            &self.spr_ram,
            &mut self.spr_tiles_packed,
            base,
            data.len(),
        );
    }

    /// Apply a Neo Geo CD `.PAT` sound sample table patch to Z80 RAM.
    ///
    /// Format (NeoGeo Development Wiki, `PAT files`): 5-word (10-byte)
    /// big-endian records terminated by `zaddr == 0`.
    pub fn apply_pat(&mut self, data: &[u8], bank: u8, offset: u32) {
        patch_z80_ram_from_pat(&mut self.z80_ram, data, bank, offset);
    }

    /// Handle `BIOSF_CDDACMD` (`D0.W` = `(cmd << 8) | bcd_track`).
    ///
    /// Commands (NeoGeo Development Wiki, `Playing CDDA` / `BIOSF_CDDACMD`):
    /// - `$00xx`: play track `xx` (BCD) looping
    /// - `$01xx`: play track `xx` (BCD) once
    /// - `$02xx`: pause CDDA
    /// - `$03xx`: resume CDDA
    /// - `$04xx`..=`$07xx`: stop CDDA (`> $07` ignored)
    pub fn cdda_command(&mut self, word: u16) {
        let cmd = (word >> 8) as u8;
        let bcd_track = (word & 0xFF) as u8;
        let track = ((bcd_track >> 4) * 10) + (bcd_track & 0x0F);

        match cmd {
            0x00 | 0x01 => {
                let found = {
                    let disc = self.disc.lock().expect("disc mutex");
                    disc.tracks()
                        .iter()
                        .find(|t| t.number == track && t.kind == TrackKind::Audio)
                        .map(|t| t.start)
                };
                if let Some(start) = found {
                    self.cdda_track = track;
                    self.cdda_lba = start;
                    self.cdda_sector_off = 0;
                    self.cdda_buf_valid = false;
                    self.cdda_playing = true;
                    self.cdda_paused = false;
                    self.cdda_loop = cmd == 0x00;
                }
            }
            0x02 => self.cdda_paused = true,
            0x03 => self.cdda_paused = false,
            0x04..=0x07 => {
                self.cdda_playing = false;
                self.cdda_paused = false;
            }
            _ => {}
        }
    }

    /// Produce one stereo 44,100 Hz CDDA sample `(left, right)`.
    pub fn next_cdda_sample(&mut self) -> (i16, i16) {
        if !self.cdda_playing || self.cdda_paused {
            return (0, 0);
        }
        if !self.cdda_buf_valid {
            let mut disc = self.disc.lock().expect("disc mutex");
            let track_end = disc
                .tracks()
                .iter()
                .find(|t| t.number == self.cdda_track)
                .map(|t| (t.start, t.end));
            let Some((start, end)) = track_end else {
                self.cdda_playing = false;
                return (0, 0);
            };
            if self.cdda_lba >= end {
                if self.cdda_loop {
                    self.cdda_lba = start;
                } else {
                    self.cdda_playing = false;
                    return (0, 0);
                }
            }
            if disc.read(self.cdda_lba, &mut self.cdda_buf).is_err() {
                self.cdda_playing = false;
                return (0, 0);
            }
            self.cdda_buf_valid = true;
            self.cdda_sector_off = 0;
        }

        let off = self.cdda_sector_off;
        let l = i16::from_le_bytes([self.cdda_buf[off], self.cdda_buf[off + 1]]);
        let r = i16::from_le_bytes([self.cdda_buf[off + 2], self.cdda_buf[off + 3]]);
        self.cdda_sector_off += 4;
        if self.cdda_sector_off >= SECTOR {
            self.cdda_sector_off = 0;
            self.cdda_lba += 1;
            self.cdda_buf_valid = false;
        }
        (l, r)
    }

    /// Execute an LC8953 / NEO-GRC DMA transfer triggered by `$FF0061` bit 6
    /// using the mode word written to `$FF007E` (`wiki.neogeodev.org/index.php/DMA`).
    pub fn run_dma(&mut self, work_ram: &mut [u8], palette_ram: &mut [u16; 0x1000]) {
        let count = (self.dma_len as usize).min(0x20_0000);
        if count == 0 || self.dma_mode == 0 {
            return;
        }
        let mut src = self.dma_src & 0x00FF_FFFF;
        let mut dst = self.dma_dst & 0x00FF_FFFF;

        match self.dma_mode {
            // $FFDD: 16-bit word fill (dma_val low 16 bits, dst += 2)
            0xFFDD => {
                let w = self.dma_val as u16;
                for _ in 0..count {
                    self.dma_write_word(dst, w, work_ram, palette_ram);
                    dst = dst.wrapping_add(2);
                }
            }
            // $FE6D / $FDDD: 32-bit long fill (dma_val 32 bits, dst += 4)
            0xFE6D | 0xFDDD => {
                let hi = (self.dma_val >> 16) as u16;
                let lo = self.dma_val as u16;
                for _ in 0..count {
                    self.dma_write_word(dst, hi, work_ram, palette_ram);
                    self.dma_write_word(dst.wrapping_add(2), lo, work_ram, palette_ram);
                    dst = dst.wrapping_add(4);
                }
            }
            // $FFCD / $FECD / $FDCD: 16-bit word copy (src += 2, dst += 2)
            0xFFCD | 0xFECD | 0xFDCD => {
                for _ in 0..count {
                    let w = self.dma_read_word(src, work_ram, palette_ram);
                    self.dma_write_word(dst, w, work_ram, palette_ram);
                    src = src.wrapping_add(2);
                    dst = dst.wrapping_add(2);
                }
            }
            // $FFED / $FE3D / $FFFD: 32-bit long copy (src += 4, dst += 4)
            0xFFED | 0xFE3D | 0xFFFD => {
                for _ in 0..count {
                    let hi = self.dma_read_word(src, work_ram, palette_ram);
                    let lo = self.dma_read_word(src.wrapping_add(2), work_ram, palette_ram);
                    self.dma_write_word(dst, hi, work_ram, palette_ram);
                    self.dma_write_word(dst.wrapping_add(2), lo, work_ram, palette_ram);
                    src = src.wrapping_add(4);
                    dst = dst.wrapping_add(4);
                }
            }
            // Fallback for other documented microcode variants: bit 4 = fill vs copy.
            mode => {
                let is_fill = (mode & 0x0010) != 0 && (mode & 0x0020) == 0;
                for _ in 0..count {
                    let word = if is_fill {
                        self.dma_val as u16
                    } else {
                        let w = self.dma_read_word(src, work_ram, palette_ram);
                        src = src.wrapping_add(2);
                        w
                    };
                    self.dma_write_word(dst, word, work_ram, palette_ram);
                    dst = dst.wrapping_add(2);
                }
            }
        }
    }

    fn dma_read_word(&self, addr: u32, work_ram: &[u8], palette_ram: &[u16; 0x1000]) -> u16 {
        match addr {
            0x000000..=0x1FFFFF => {
                let o = (addr as usize) & 0x1F_FFFE;
                u16::from_be_bytes([self.prg_ram[o], self.prg_ram[o + 1]])
            }
            0x400000..=0x401FFF => palette_ram[((addr as usize) >> 1) & 0x0FFF],
            0xE00000..=0xEFFFFF => {
                u16::from_be_bytes([self.read_upload_byte(addr), self.read_upload_byte(addr + 1)])
            }
            _ => {
                let o = (addr as usize) & 0xFFFE;
                if o + 1 < work_ram.len() {
                    u16::from_be_bytes([work_ram[o], work_ram[o + 1]])
                } else {
                    0
                }
            }
        }
    }

    fn dma_write_word(
        &mut self,
        addr: u32,
        val: u16,
        work_ram: &mut [u8],
        palette_ram: &mut [u16; 0x1000],
    ) {
        let [hi, lo] = val.to_be_bytes();
        match addr {
            0x000000..=0x1FFFFF => {
                let o = (addr as usize) & 0x1F_FFFE;
                self.prg_ram[o] = hi;
                self.prg_ram[o + 1] = lo;
            }
            0x400000..=0x401FFF => {
                palette_ram[((addr as usize) >> 1) & 0x0FFF] = val;
            }
            0xE00000..=0xEFFFFF => {
                self.write_upload_byte(addr, hi);
                self.write_upload_byte(addr + 1, lo);
            }
            _ => {
                let o = (addr as usize) & 0xFFFE;
                if o + 1 < work_ram.len() {
                    work_ram[o] = hi;
                    work_ram[o + 1] = lo;
                }
            }
        }
    }
}

impl Stateful for CdHardware {
    fn state(&mut self, io: &mut StateIo) {
        io.section(*b"NGCD", 1, |io, _| {
            self.prg_ram.state(io);
            self.spr_ram.state(io);
            self.pcm_ram.state(io);
            self.fix_ram.state(io);
            self.z80_ram.state(io);
            self.backup_ram.state(io);
            self.upload_zone.state(io);
            self.spr_bank.state(io);
            self.pcm_bank.state(io);
            self.z80_reset.state(io);
            self.z80_bus_disabled.state(io);
            self.irq_mask.state(io);
            self.irq_pending.state(io);
            self.dma_mode.state(io);
            self.dma_src.state(io);
            self.dma_dst.state(io);
            self.dma_val.state(io);
            self.dma_len.state(io);
            self.cdc_reg.state(io);
            self.cdc_regs.state(io);
            self.cdd_status.state(io);
            self.cdd_cmd.state(io);
            self.cdd_idx.state(io);
            self.cdda_playing.state(io);
            self.cdda_paused.state(io);
            self.cdda_loop.state(io);
            self.cdda_track.state(io);
            self.cdda_lba.state(io);
            let mut off = self.cdda_sector_off as u32;
            off.state(io);
            if io.loading() {
                self.cdda_sector_off = (off as usize).min(SECTOR - 4);
                self.cdda_buf_valid = false;
                self.fix_ram_nonempty = self.fix_ram.iter().any(|&b| b != 0);
                forge_ng_video::pack_sprite_tile_range(
                    &self.spr_ram,
                    &mut self.spr_tiles_packed,
                    0,
                    self.spr_ram.len(),
                );
            }
        });
    }
}

/// Read the 2,048-byte Mode 1 user payload of ISO-9660 sector `lba`.
fn read_iso_sector(disc: &mut Disc, lba: u32) -> Option<[u8; 2048]> {
    let mut raw = [0u8; SECTOR];
    disc.read(lba, &mut raw).ok()?;
    let mut out = [0u8; 2048];
    // Mode 1 sector has 16-byte sync+header before the 2,048-byte payload.
    out.copy_from_slice(&raw[16..16 + 2048]);
    Some(out)
}

/// Find and read a file from the ISO-9660 root directory (case-insensitive,
/// strips optional `;1` version suffix).
pub fn read_iso_file(disc: &mut Disc, filename: &str) -> Option<Vec<u8>> {
    let target = filename.trim().to_ascii_uppercase();
    let pvd = read_iso_sector(disc, 16)?;
    if &pvd[1..6] != b"CD001" {
        return None;
    }
    // Root directory record starts at offset 156 of the Primary Volume Descriptor.
    let root_lba = u32::from_le_bytes(pvd[156 + 2..156 + 6].try_into().ok()?);
    let root_size = u32::from_le_bytes(pvd[156 + 10..156 + 14].try_into().ok()?);
    let dir_sectors = root_size.div_ceil(2048);

    for s in 0..dir_sectors {
        let sec = read_iso_sector(disc, root_lba + s)?;
        let mut pos = 0usize;
        while pos < 2048 {
            let rec_len = usize::from(sec[pos]);
            if rec_len == 0 {
                break;
            }
            if pos + rec_len > 2048 || rec_len < 33 {
                break;
            }
            let name_len = usize::from(sec[pos + 32]);
            if pos + 33 + name_len <= 2048 {
                let raw_name = &sec[pos + 33..pos + 33 + name_len];
                let entry_name = String::from_utf8_lossy(raw_name);
                let clean =
                    entry_name.split(';').next().unwrap_or(&entry_name).to_ascii_uppercase();
                if clean == target {
                    let file_lba = u32::from_le_bytes(sec[pos + 2..pos + 6].try_into().ok()?);
                    let file_size = u32::from_le_bytes(sec[pos + 10..pos + 14].try_into().ok()?);
                    let mut out = Vec::with_capacity(file_size as usize);
                    let mut remaining = file_size as usize;
                    let mut cur_lba = file_lba;
                    while remaining > 0 {
                        let data_sec = read_iso_sector(disc, cur_lba)?;
                        let take = remaining.min(2048);
                        out.extend_from_slice(&data_sec[..take]);
                        remaining -= take;
                        cur_lba += 1;
                    }
                    return Some(out);
                }
            }
            pos += rec_len;
        }
    }
    None
}

/// Write Neo Geo CD `.SPR` bytes into Sprite DRAM at `base`, swapping each
/// 16-bit pair (`[bp1, bp0, bp3, bp2]` → `[bp0, bp1, bp2, bp3]`) so LSPC2 sees
/// standard cartridge C-ROM bitplane order.
pub(crate) fn write_spr_swapped(spr_ram: &mut [u8], base: usize, data: &[u8]) {
    for (i, &b) in data.iter().enumerate() {
        let dst = (base + i) ^ 1;
        if dst < spr_ram.len() {
            spr_ram[dst] = b;
        }
    }
}

/// Decompress a Neo Geo CD `.OBJ` RLE sprite file into raw `.SPR` bytes.
///
/// Each 2,048-byte CD sector begins with a 32-bit big-endian header whose low
/// 16 bits hold `token_count - 1`. Each token is a 32-bit big-endian longword:
/// non-zero values emit literally; `0x0000_0000` is followed by a 32-bit repeat
/// count `cnt` and emits `cnt + 1` zero longwords.
pub(crate) fn decompress_obj(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len().saturating_mul(2));
    for sec in data.chunks(2048) {
        if sec.len() < 4 {
            break;
        }
        let tokens = usize::from(u16::from_be_bytes([sec[2], sec[3]])) + 1;
        let mut pos = 4usize;
        for _ in 0..tokens {
            if pos + 4 > sec.len() {
                break;
            }
            let v = u32::from_be_bytes([sec[pos], sec[pos + 1], sec[pos + 2], sec[pos + 3]]);
            pos += 4;
            if v == 0 && pos + 4 <= sec.len() {
                let cnt = u32::from_be_bytes([sec[pos], sec[pos + 1], sec[pos + 2], sec[pos + 3]])
                    as usize;
                pos += 4;
                // Cap per-run output so malformed inputs cannot allocate beyond 1 MiB bank.
                let zeros = cnt.saturating_add(1).min(0x4_0000) * 4;
                out.resize(out.len() + zeros, 0);
            } else {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
    out
}

/// Apply 10-byte Neo Geo CD `.PAT` records to `z80_ram` (stopping at `zaddr == 0`).
pub(crate) fn patch_z80_ram_from_pat(z80_ram: &mut [u8], data: &[u8], bank: u8, offset: u32) {
    let pcm_offset_words = ((usize::from(bank & 1) * 0x8_0000 + offset as usize) >> 8) as u16;
    let mut pos = 0usize;
    while pos + 10 <= data.len() {
        let zaddr = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if zaddr == 0 {
            break;
        }
        let w1 = u16::from_be_bytes([data[pos + 2], data[pos + 3]]);
        let w2 = u16::from_be_bytes([data[pos + 4], data[pos + 5]]);
        let w3 = u16::from_be_bytes([data[pos + 6], data[pos + 7]]);
        let w4 = u16::from_be_bytes([data[pos + 8], data[pos + 9]]);
        let start1 = (w1 >> 1).wrapping_add(pcm_offset_words);
        let end1 = (w2 >> 1).wrapping_sub(1).wrapping_add(pcm_offset_words);
        if zaddr + 4 <= z80_ram.len() {
            let [s_lo, s_hi] = start1.to_le_bytes();
            let [e_lo, e_hi] = end1.to_le_bytes();
            z80_ram[zaddr] = s_lo;
            z80_ram[zaddr + 1] = s_hi;
            z80_ram[zaddr + 2] = e_lo;
            z80_ram[zaddr + 3] = e_hi;
        }
        if w3 != 0 && zaddr + 9 <= z80_ram.len() {
            let start2 = (w3 >> 1).wrapping_add(pcm_offset_words);
            let end2 = (w4 >> 1).wrapping_sub(1).wrapping_add(pcm_offset_words);
            let [s_lo, s_hi] = start2.to_le_bytes();
            let [e_lo, e_hi] = end2.to_le_bytes();
            z80_ram[zaddr + 5] = s_lo;
            z80_ram[zaddr + 6] = s_hi;
            z80_ram[zaddr + 7] = e_lo;
            z80_ram[zaddr + 8] = e_hi;
        }
        pos += 10;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_pat_patches_z80_ram_records_and_stops_at_zero_address() {
        let mut z80 = vec![0u8; 0x10000];
        let pat: [u8; 20] = [
            0x02, 0x00, // zaddr = $0200
            0x00, 0x20, // w1 = $0020 -> start1 = $0010 + $0810 = $0820
            0x00, 0x40, // w2 = $0040 -> end1   = $001F + $0810 = $082F
            0x00, 0x60, // w3 = $0060 -> start2 = $0030 + $0810 = $0840
            0x00, 0x80, // w4 = $0080 -> end2   = $003F + $0810 = $084F
            0x00, 0x00, // terminator
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ];
        patch_z80_ram_from_pat(&mut z80, &pat, 1, 0x1000);
        assert_eq!(u16::from_le_bytes([z80[0x0200], z80[0x0201]]), 0x0820);
        assert_eq!(u16::from_le_bytes([z80[0x0202], z80[0x0203]]), 0x082F);
        assert_eq!(u16::from_le_bytes([z80[0x0205], z80[0x0206]]), 0x0840);
        assert_eq!(u16::from_le_bytes([z80[0x0207], z80[0x0208]]), 0x084F);
    }

    #[test]
    fn spr_upload_swaps_bitplane_byte_pairs_to_lspc2_order() {
        let mut spr_ram = vec![0u8; 16];
        // Neo Geo CD .SPR stores [bp1, bp0, bp3, bp2] per 8-pixel row.
        let cd_row = [0xB1, 0xB0, 0xB3, 0xB2];
        write_spr_swapped(&mut spr_ram, 4, &cd_row);
        assert_eq!(&spr_ram[4..8], &[0xB0, 0xB1, 0xB2, 0xB3]);
    }

    #[test]
    fn obj_rle_decompresses_sector_zero_runs_and_literals() {
        let mut sec = vec![0u8; 2048];
        // Header: 0x0001_0002 -> 3 tokens: zero-run(2 -> 3 zero longs), 0x11223344, 0x55667788
        sec[0..4].copy_from_slice(&0x0001_0002u32.to_be_bytes());
        sec[4..8].copy_from_slice(&0u32.to_be_bytes());
        sec[8..12].copy_from_slice(&2u32.to_be_bytes());
        sec[12..16].copy_from_slice(&0x1122_3344u32.to_be_bytes());
        sec[16..20].copy_from_slice(&0x5566_7788u32.to_be_bytes());
        let out = decompress_obj(&sec);
        assert_eq!(out.len(), 20);
        assert_eq!(&out[0..12], &[0u8; 12]);
        assert_eq!(&out[12..20], &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    }

    #[test]
    fn cd_dma_dispatches_mode_register_word_and_long_ops() {
        let cue = "FILE \"t.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
        let disc = forge_disc::Disc::from_cue(cue, |_| {
            Ok(Box::new(std::io::Cursor::new(vec![0u8; 2352 * 20])))
        })
        .unwrap();
        let mut cd = CdHardware::new(disc).unwrap();
        let mut work_ram = vec![0u8; 0x10000];
        let mut pal = [0u16; 0x1000];

        // $FFDD: 16-bit word fill into PRG RAM
        cd.dma_mode = 0xFFDD;
        cd.dma_dst = 0x0000_1000;
        cd.dma_val = 0x1234_ABCD;
        cd.dma_len = 2;
        cd.run_dma(&mut work_ram, &mut pal);
        assert_eq!(&cd.prg_ram[0x1000..0x1004], &[0xAB, 0xCD, 0xAB, 0xCD]);

        // $FDDD: 32-bit long fill into PRG RAM
        cd.dma_mode = 0xFDDD;
        cd.dma_dst = 0x0000_1010;
        cd.dma_val = 0xDEAD_BEEF;
        cd.dma_len = 2;
        cd.run_dma(&mut work_ram, &mut pal);
        assert_eq!(&cd.prg_ram[0x1010..0x1018], &[0xDE, 0xAD, 0xBE, 0xEF, 0xDE, 0xAD, 0xBE, 0xEF]);

        // $FFED: 32-bit long copy from PRG RAM to palette RAM
        cd.dma_mode = 0xFFED;
        cd.dma_src = 0x0000_1010;
        cd.dma_dst = 0x0040_0000;
        cd.dma_len = 1;
        cd.run_dma(&mut work_ram, &mut pal);
        assert_eq!(pal[0], 0xDEAD);
        assert_eq!(pal[1], 0xBEEF);
    }
}
