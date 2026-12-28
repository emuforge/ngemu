//! SNK Neo Geo cartridge loading (MAME `.zip` sets and TerraOnion `.neo`
//! single-file images), ROM interleaving, banking, and `NEO-PVC` runtime hardware.
//!
//! # Sources
//!
//! - NeoGeo Development Wiki (`wiki.neogeodev.org`): "68k memory map",
//!   "Bankswitching", "Sprite graphics format", "NEO-PVC", "Cartridge header".
//! - TerraOnion `.neo` container specification (4 KiB header starting with `"NEO"`).

use ngemu_cart_prot::{CartScheme, DecryptSideData, match_and_load_zip};
use sha1::{Digest, Sha1};

/// Maximum single ROM chip size accepted from a `.zip` archive (128 MiB).
const MAX_ROM_ENTRY: u64 = 128 << 20;

/// Runtime cartridge board hardware type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    /// Standard Neo Geo cartridge (1 MiB fixed P-ROM + `$2FFFF0` banked window).
    Standard,
    /// `NEO-PVC` cartridge (8 KiB RAM at `$2FE000–$2FFFFF`, color pack/unpack
    /// registers at `$2FFFE0–$2FFFEC`, and PVC bank registers at `$2FFFF0–$2FFFF7`).
    Pvc,
}

/// Loaded Neo Geo cartridge ROMs and metadata.
#[derive(Clone)]
pub struct Cartridge {
    /// 68000 program ROM (big-endian bytes, fixed bank at `0..0x100000`,
    /// switchable 1 MiB banks from `0x100000` onward).
    pub p_rom: Vec<u8>,
    /// Fix layer 8×8 tile ROM (32 bytes/tile).
    pub s_rom: Vec<u8>,
    /// Z80 sound program ROM (banked in 2K/4K/8K/16K windows).
    pub m_rom: Vec<u8>,
    /// ADPCM-A sample ROM (V-ROM 1 / combined V-ROM).
    pub v_rom_a: Vec<u8>,
    /// ADPCM-B sample ROM (separate V2 ROM if present, otherwise shared with `v_rom_a`).
    pub v_rom_b: Vec<u8>,
    /// Pre-packed 4bpp 16×16 sprite tiles (32 `u32` = 128 bytes/tile: `[left, right]` per row).
    pub c_tiles: Vec<u32>,
    /// Cartridge board hardware (used for unlisted/decrypted `.neo`/`.zip` fallback sets).
    pub board: Board,
    /// Manifest cartridge protection scheme (`CartScheme::Standard` for unlisted sets).
    pub scheme: CartScheme,
    /// Side data extracted during decryption for runtime protection devices.
    pub side: DecryptSideData,
    /// Fix-layer bankswitching mode (`0` = unbanked, `1` = line-based, `2` = tile-group).
    pub fix_bank_type: u8,
    /// Matched MAME set shortname when loaded through `ngemu-cart-prot`.
    pub shortname: Option<&'static str>,
    /// Neo Geo Hardware (NGH) ID from the 68k header (`$000108`).
    pub ngh_id: u16,
    /// Lowercase hex SHA-1 title identifier computed over canonical ROM buffers.
    pub title_id: String,
}

impl Cartridge {
    /// Load a cartridge from raw file bytes (auto-detects `.neo` vs MAME `.zip`).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() >= 0x1000 && &bytes[0..3] == b"NEO" {
            Self::from_neo(bytes)
        } else if bytes.len() >= 4 && &bytes[0..2] == b"PK" {
            Self::from_zip(bytes)
        } else {
            Err("unrecognized Neo Geo cartridge format (expected .zip or .neo)".into())
        }
    }

    /// Parse a TerraOnion `.neo` single-file cartridge image.
    fn from_neo(bytes: &[u8]) -> Result<Self, String> {
        let read_u32 = |off: usize| -> u32 {
            u32::from_le_bytes(bytes[off..off + 4].try_into().expect("4 bytes"))
        };
        let p_size = read_u32(0x04) as usize;
        let s_size = read_u32(0x08) as usize;
        let m_size = read_u32(0x0C) as usize;
        let v1_size = read_u32(0x10) as usize;
        let v2_size = read_u32(0x14) as usize;
        let c_size = read_u32(0x18) as usize;

        let needed = 0x1000usize
            .checked_add(p_size)
            .and_then(|v| v.checked_add(s_size))
            .and_then(|v| v.checked_add(m_size))
            .and_then(|v| v.checked_add(v1_size))
            .and_then(|v| v.checked_add(v2_size))
            .and_then(|v| v.checked_add(c_size))
            .ok_or("invalid .neo header sizes")?;
        if bytes.len() < needed {
            return Err(format!(".neo file truncated: need {needed} bytes, got {}", bytes.len()));
        }

        let mut off = 0x1000;
        let mut take = |len: usize| -> Vec<u8> {
            let slice = bytes[off..off + len].to_vec();
            off += len;
            slice
        };

        let mut p_rom = take(p_size);
        let s_rom = take(s_size);
        let m_rom = take(m_size);
        let v1 = take(v1_size);
        let v2 = take(v2_size);
        let c_rom = take(c_size);

        normalize_p_rom(&mut p_rom);
        let (v_rom_a, v_rom_b, v_shared) =
            if v2.is_empty() { (v1.clone(), v1, true) } else { (v1, v2, false) };

        Ok(Self::finalize(p_rom, s_rom, m_rom, v_rom_a, v_rom_b, v_shared, c_rom))
    }

    /// Parse a MAME-style Neo Geo `.zip` ROM set (or a `.zip` containing a `.neo` image).
    fn from_zip(bytes: &[u8]) -> Result<Self, String> {
        let archive = forge_zip::Archive::open(bytes)
            .map_err(|e| format!("failed to open zip archive: {e}"))?;

        // First try exact CRC-32 + size matching against the Neo Geo MVS manifest
        // (handles encrypted sets, merged parent+clone archives, and renamed zips).
        if let Some(loaded) = match_and_load_zip(&archive, MAX_ROM_ENTRY)? {
            let v_rom_b = if loaded.v_shared { loaded.v_rom_a.clone() } else { loaded.v_rom_b };
            return Ok(Self::finalize_with_prot(
                loaded.p_rom,
                loaded.s_rom,
                loaded.m_rom,
                loaded.v_rom_a,
                v_rom_b,
                loaded.v_shared,
                loaded.c_rom,
                loaded.scheme,
                loaded.side,
                loaded.fix_bank_type,
                Some(loaded.shortname),
            ));
        }

        // Generic fallback for unlisted/decrypted `.zip` sets, homebrew, and test ROMs.
        // Avoid mixing clone subdirectories (e.g. `kof2000n/`) into root parent sets.
        let has_root_rom = archive.entries().iter().any(|entry| {
            if entry.is_dir() {
                return false;
            }
            let name = entry.name().to_ascii_lowercase();
            !name.contains('/') && (name.ends_with(".neo") || classify_mame_rom(&name).is_some())
        });
        let fallback_prefix: Option<String> = if has_root_rom {
            None
        } else {
            archive.entries().iter().find_map(|entry| {
                if entry.is_dir() {
                    return None;
                }
                let name = entry.name().to_ascii_lowercase();
                let (prefix, base) = name.rsplit_once('/')?;
                if base.ends_with(".neo") || classify_mame_rom(base).is_some() {
                    Some(format!("{prefix}/"))
                } else {
                    None
                }
            })
        };

        let mut p_parts: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut s_parts: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut m_parts: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut v_parts: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut c_parts: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut neo_idx: Option<usize> = None;

        for (i, entry) in archive.entries().iter().enumerate() {
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_ascii_lowercase();
            if let Some(ref prefix) = fallback_prefix {
                if !name.starts_with(prefix) {
                    continue;
                }
            } else if name.contains('/') {
                continue;
            }
            let base = name.rsplit('/').next().unwrap_or(&name);
            if base.ends_with(".neo") {
                neo_idx = Some(i);
                continue;
            }
            let Some((kind, idx)) = classify_mame_rom(base) else {
                continue;
            };
            let data = archive
                .read_entry(i, MAX_ROM_ENTRY)
                .map_err(|e| format!("failed to decompress {base}: {e}"))?;
            match kind {
                RomKind::P => p_parts.push((idx, data)),
                RomKind::S => s_parts.push((idx, data)),
                RomKind::M => m_parts.push((idx, data)),
                RomKind::V => v_parts.push((idx, data)),
                RomKind::C => c_parts.push((idx, data)),
            }
        }

        if p_parts.is_empty() {
            if let Some(idx) = neo_idx {
                let data = archive
                    .read_entry(idx, MAX_ROM_ENTRY)
                    .map_err(|e| format!("failed to decompress .neo entry: {e}"))?;
                return Self::from_neo(&data);
            }
            return Err("zip archive contains no Neo Geo P-ROM files".into());
        }

        p_parts.sort_by_key(|(idx, _)| *idx);
        s_parts.sort_by_key(|(idx, _)| *idx);
        m_parts.sort_by_key(|(idx, _)| *idx);
        v_parts.sort_by_key(|(idx, _)| *idx);
        c_parts.sort_by_key(|(idx, _)| *idx);

        // Concatenate P-ROMs; handle classic 2 MiB P1 where upper and lower 1 MiB are swapped.
        let mut p_rom = Vec::new();
        for (idx, mut part) in p_parts {
            normalize_p_part(&mut part, idx == 1 && p_rom.is_empty());
            p_rom.extend_from_slice(&part);
        }
        // Final normalization check in case P1+P2 needed global byte-swap.
        normalize_p_rom(&mut p_rom);

        let s_rom: Vec<u8> = s_parts.into_iter().flat_map(|(_, d)| d).collect();
        let m_rom: Vec<u8> = m_parts.into_iter().flat_map(|(_, d)| d).collect();
        let (v_rom_a, v_rom_b, v_shared) = split_v_roms(v_parts);
        let c_rom = interleave_c_roms(c_parts);

        Ok(Self::finalize(p_rom, s_rom, m_rom, v_rom_a, v_rom_b, v_shared, c_rom))
    }

    fn finalize(
        p_rom: Vec<u8>,
        s_rom: Vec<u8>,
        m_rom: Vec<u8>,
        v_rom_a: Vec<u8>,
        v_rom_b: Vec<u8>,
        v_shared: bool,
        c_rom: Vec<u8>,
    ) -> Self {
        Self::finalize_with_prot(
            p_rom,
            s_rom,
            m_rom,
            v_rom_a,
            v_rom_b,
            v_shared,
            c_rom,
            CartScheme::Standard,
            DecryptSideData::default(),
            0,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_with_prot(
        p_rom: Vec<u8>,
        mut s_rom: Vec<u8>,
        m_rom: Vec<u8>,
        v_rom_a: Vec<u8>,
        v_rom_b: Vec<u8>,
        v_shared: bool,
        c_rom: Vec<u8>,
        scheme: CartScheme,
        side: DecryptSideData,
        fix_bank_type: u8,
        shortname: Option<&'static str>,
    ) -> Self {
        let ngh_id =
            if p_rom.len() >= 0x10A { u16::from_be_bytes([p_rom[0x108], p_rom[0x109]]) } else { 0 };

        // Manifest-matched sets route PVC and all other cartridge protections through
        // `ngemu_cart_prot::CartProt`. Unlisted decrypted `.neo`/`.zip` sets with 2003-era
        // NGH IDs ($0268, $0269, $0271) use the built-in `PvcState` fallback.
        let board = if shortname.is_none() {
            match ngh_id {
                0x0268 | 0x0269 | 0x0271 => Board::Pvc,
                _ => Board::Standard,
            }
        } else {
            Board::Standard
        };

        // Unlisted decrypted `.neo`/`.zip` sets with banked S-ROM (> 128 KiB) carry no
        // manifest entry, so infer NEO-CMC fix-layer bankswitching mode from the NGH ID.
        // Source: NeoGeo Development Wiki (`wiki.neogeodev.org`), "Fix layer bankswitching".
        let fix_bank_type = if shortname.is_none() && fix_bank_type == 0 && s_rom.len() > 0x2_0000 {
            match ngh_id {
                0x0257 => 2, // KOF 2000 (CMC50 type-2 tile-group banking)
                _ => 0,
            }
        } else {
            fix_bank_type
        };

        // Legacy pre-decrypted KOF 2000 (`257d-s1.rom`, CRC-32 0x8d1f51fd) stores its four
        // 128 KiB fix banks in pre-inverted logical order [3, 2, 1, 0] rather than the
        // hardware order [0, 1, 2, 3] expected by NEO-CMC's inverted (`^ 3`) VRAM bank bits.
        if shortname.is_none() {
            normalize_fallback_s_rom(ngh_id, &mut s_rom);
        }

        // Compute deterministic SHA-1 title ID over canonical ROM buffers.
        // Split ADPCM-A / ADPCM-B cartridges hash V-A followed by V-B as one
        // combined V buffer so `.zip` and `.neo` sets produce the same title ID.
        let mut hasher = Sha1::new();
        for buf in [&p_rom, &s_rom, &m_rom] {
            hasher.update((buf.len() as u64).to_le_bytes());
            hasher.update(buf);
        }
        if v_shared {
            hasher.update((v_rom_a.len() as u64).to_le_bytes());
            hasher.update(&v_rom_a);
        } else {
            let v_len = (v_rom_a.len() + v_rom_b.len()) as u64;
            hasher.update(v_len.to_le_bytes());
            hasher.update(&v_rom_a);
            hasher.update(&v_rom_b);
        }
        hasher.update((c_rom.len() as u64).to_le_bytes());
        hasher.update(&c_rom);
        let digest = hasher.finalize();
        let mut title_id = String::with_capacity(40);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut title_id, "{b:02x}");
        }

        let c_tiles = forge_ng_video::pack_sprite_tiles(&c_rom);
        Self {
            p_rom,
            s_rom,
            m_rom,
            v_rom_a,
            v_rom_b,
            c_tiles,
            board,
            scheme,
            side,
            fix_bank_type,
            shortname,
            ngh_id,
            title_id,
        }
    }

    #[cold]
    #[inline(never)]
    fn read_p_fixed_byte_wrap(&self, addr: u32) -> u8 {
        let len = self.p_rom.len().min(0x10_0000);
        if len == 0 { 0xFF } else { self.p_rom[(addr as usize) % len] }
    }

    #[cold]
    #[inline(never)]
    fn read_p_fixed_word_wrap(&self, addr: u32) -> u16 {
        let len = self.p_rom.len().min(0x10_0000);
        if len < 2 {
            return 0xFFFF;
        }
        let off = (addr as usize) % len;
        if off + 1 < len {
            u16::from_be_bytes([self.p_rom[off], self.p_rom[off + 1]])
        } else {
            u16::from_be_bytes([self.p_rom[off], self.p_rom[0]])
        }
    }

    #[cold]
    #[inline(never)]
    fn read_p_bank_byte_wrap(&self, raw: usize) -> u8 {
        let len = self.p_rom.len();
        if len == 0 { 0xFF } else { self.p_rom[raw % len] }
    }

    #[cold]
    #[inline(never)]
    fn read_p_bank_word_wrap(&self, raw: usize) -> u16 {
        let len = self.p_rom.len();
        if len < 2 {
            return 0xFFFF;
        }
        let off = raw % len;
        if off + 1 < len {
            u16::from_be_bytes([self.p_rom[off], self.p_rom[off + 1]])
        } else {
            u16::from_be_bytes([self.p_rom[off], self.p_rom[0]])
        }
    }

    /// Read a byte from the fixed 1 MiB P-ROM region (`$000000..$0FFFFF`).
    #[inline(always)]
    pub fn read_p_fixed_byte(&self, addr: u32) -> u8 {
        let o = addr as usize;
        if o < 0x10_0000
            && let Some(&b) = self.p_rom.get(o)
        {
            return b;
        }
        self.read_p_fixed_byte_wrap(addr)
    }

    /// Read a big-endian word from the fixed 1 MiB P-ROM region (`$000000..$0FFFFF`).
    #[inline(always)]
    pub fn read_p_fixed_word(&self, addr: u32) -> u16 {
        let o = addr as usize;
        if o + 1 < 0x10_0000
            && let Some(pair) = self.p_rom.get(o..o + 2)
        {
            return u16::from_be_bytes([pair[0], pair[1]]);
        }
        self.read_p_fixed_word_wrap(addr)
    }

    /// Read a byte from the banked 1 MiB P-ROM window (`$200000..$2FFFFF`).
    #[inline(always)]
    pub fn read_p_bank_byte(&self, bank_offset: usize, offset_in_bank: u32) -> u8 {
        let raw = bank_offset + (offset_in_bank as usize & 0xF_FFFF);
        if let Some(&b) = self.p_rom.get(raw) {
            return b;
        }
        self.read_p_bank_byte_wrap(raw)
    }

    /// Read a big-endian long from the fixed 1 MiB P-ROM region (`$000000..$0FFFFF`).
    #[inline(always)]
    pub fn read_p_fixed_long(&self, addr: u32) -> u32 {
        let o = addr as usize;
        if o + 3 < 0x10_0000
            && let Some(quad) = self.p_rom.get(o..o + 4)
        {
            return u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]);
        }
        let hi = self.read_p_fixed_word(addr);
        let lo = self.read_p_fixed_word(addr.wrapping_add(2));
        (u32::from(hi) << 16) | u32::from(lo)
    }

    /// Read a big-endian word from the banked 1 MiB P-ROM window (`$200000..$2FFFFF`).
    #[inline(always)]
    pub fn read_p_bank_word(&self, bank_offset: usize, offset_in_bank: u32) -> u16 {
        let raw = bank_offset + (offset_in_bank as usize & 0xF_FFFF);
        if let Some(pair) = self.p_rom.get(raw..raw + 2) {
            return u16::from_be_bytes([pair[0], pair[1]]);
        }
        self.read_p_bank_word_wrap(raw)
    }

    /// Read a big-endian long from the banked 1 MiB P-ROM window (`$200000..$2FFFFF`).
    #[inline(always)]
    pub fn read_p_bank_long(&self, bank_offset: usize, offset_in_bank: u32) -> u32 {
        let off = offset_in_bank as usize & 0xF_FFFF;
        let raw = bank_offset + off;
        if off + 3 < 0x10_0000
            && let Some(quad) = self.p_rom.get(raw..raw + 4)
        {
            return u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]);
        }
        let hi = self.read_p_bank_word(bank_offset, offset_in_bank);
        let lo = self.read_p_bank_word(bank_offset, offset_in_bank.wrapping_add(2));
        (u32::from(hi) << 16) | u32::from(lo)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RomKind {
    P,
    S,
    M,
    V,
    C,
}

/// Classify a MAME Neo Geo ROM filename into `(RomKind, index)`.
/// Handles conventions such as `044-p1.rom`, `251d-c3.rom`, `202-p1.p1`,
/// `052-m1.m1`, `001-sp1.sp1`, `068-ep1.ep1`, `000-v1.v1`, etc.
fn classify_mame_rom(name: &str) -> Option<(RomKind, u32)> {
    // Check extension first if it explicitly encodes the ROM type (e.g. `.p1`, `.c2`, `.v1`, `.m1`, `.s1`).
    if let Some((_, ext)) = name.rsplit_once('.')
        && let Some(res) = parse_rom_tag(ext)
    {
        return Some(res);
    }
    // Otherwise check the stem portion after `-` or `_` (e.g. `044-p1.rom` -> `p1`, `251d-c8.rom` -> `c8`).
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let tail = stem.rsplit(['-', '_']).next().unwrap_or(stem);
    parse_rom_tag(tail)
}

fn parse_rom_tag(tag: &str) -> Option<(RomKind, u32)> {
    // Strip optional leading 'e'/'s' prefix on program ROMs like `sp1`, `ep1`, `p1s`.
    let t = tag.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(rest) = t.strip_prefix("sp").or_else(|| t.strip_prefix("ep"))
        && let Ok(n) = rest.parse::<u32>()
    {
        return Some((RomKind::P, n));
    }
    let first = t.as_bytes()[0];
    let rest = &t[1..];
    // Allow trailing non-digit tag like `p1d` or `c1a`, parse leading digits.
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let idx = digits.parse::<u32>().ok()?;
    match first {
        b'p' => Some((RomKind::P, idx)),
        b's' => Some((RomKind::S, idx)),
        b'm' => Some((RomKind::M, idx)),
        b'v' => Some((RomKind::V, idx)),
        b'c' => Some((RomKind::C, idx)),
        _ => None,
    }
}

/// Separate V-ROM chips into `(v_rom_a, v_rom_b, v_shared)`.
///
/// Early pre-`NEO-PCM` Neo Geo PROG boards (`PROG-HERO`, `PROG-8MB`, `PROG-G2`,
/// `PROG42G-1`, `PROG-EP`, etc.) wire ADPCM-A (`SDRAD`) and ADPCM-B (`SDPAD`)
/// to physically separate ROM chips labeled `V1x` (`v11`, `v12`, ...) for
/// ADPCM-A and `V2x` (`v21`, `v22`, ...) for ADPCM-B. Later `NEO-PCM` boards
/// multiplex both channels onto a single unified V-ROM space (`v1`, `v2`, ...).
///
/// Source: NeoGeo Development Wiki (`wiki.neogeodev.org`), "V ROM", "PCM".
fn split_v_roms(v_parts: Vec<(u32, Vec<u8>)>) -> (Vec<u8>, Vec<u8>, bool) {
    let has_v1x = v_parts.iter().any(|(idx, _)| (10..=19).contains(idx));
    let has_v2x = v_parts.iter().any(|(idx, _)| (20..=29).contains(idx));
    let all_split_bus = v_parts.iter().all(|(idx, _)| (10..=29).contains(idx));

    if all_split_bus && has_v1x && has_v2x {
        let mut v_rom_a = Vec::new();
        let mut v_rom_b = Vec::new();
        for (idx, data) in v_parts {
            if idx < 20 {
                v_rom_a.extend_from_slice(&data);
            } else {
                v_rom_b.extend_from_slice(&data);
            }
        }
        (v_rom_a, v_rom_b, false)
    } else {
        let v_rom: Vec<u8> = v_parts.into_iter().flat_map(|(_, d)| d).collect();
        let v_rom_b = v_rom.clone();
        (v_rom, v_rom_b, true)
    }
}

/// Normalize a single P-ROM chip (handles 2 MiB P1 where the fixed 1 MiB bank
/// sits in the second half of the ROM chip, as in several 1994-1998 MAME dumps).
fn normalize_p_part(part: &mut [u8], is_first_p: bool) {
    if is_first_p && part.len() == 0x20_0000 {
        let has_hdr_0 = is_neogeo_magic(&part[0x100..0x108]);
        let has_hdr_1m = is_neogeo_magic(&part[0x10_0100..0x10_0108]);
        if !has_hdr_0 && has_hdr_1m {
            // Swap first 1 MiB and second 1 MiB so fixed bank is at $000000.
            let (lo, hi) = part.split_at_mut(0x10_0000);
            lo.swap_with_slice(hi);
        }
    }
}

/// Detect byte-swapped (little-endian) P-ROMs using the `"NEO-GEO"` 7-byte header
/// at `$000100` (byte 7 is the version byte, `$00`/`$01`/...) and convert to
/// big-endian 68000 byte order if needed. Also normalizes 4 MiB banked `P2` ROMs
/// whose two 2 MiB halves are swapped on the PCB (inverted `A21`, evidenced by
/// bank-ID words `[2, 3, 0, 1]` at `$0FFFF0` of each 1 MiB bank, e.g. `PROG42G-COM`).
fn normalize_p_rom(p_rom: &mut [u8]) {
    if p_rom.len() >= 0x108 && is_neogeo_magic_swapped(&p_rom[0x100..0x108]) {
        for pair in p_rom.as_chunks_mut::<2>().0 {
            pair.swap(0, 1);
        }
    }
    if p_rom.len() == 0x50_0000 {
        let swapped_at = |stamp: usize| -> bool {
            let bank_id = |b: usize| -> u16 {
                let off = 0x10_0000 + b * 0x10_0000 + stamp;
                u16::from_be_bytes([p_rom[off], p_rom[off + 1]])
            };
            [bank_id(0), bank_id(1), bank_id(2), bank_id(3)] == [2, 3, 0, 1]
        };
        if swapped_at(0x0F_FFF0) || swapped_at(0x0F_FFE0) {
            let p2 = &mut p_rom[0x10_0000..0x50_0000];
            let (lo, hi) = p2.split_at_mut(0x20_0000);
            lo.swap_with_slice(hi);
        }
    }
}

fn is_neogeo_magic_swapped(slice: &[u8]) -> bool {
    slice.len() >= 8 && &slice[0..6] == b"EN-OEG" && slice[7] == b'O'
}

fn is_neogeo_magic(slice: &[u8]) -> bool {
    (slice.len() >= 7 && &slice[0..7] == b"NEO-GEO") || is_neogeo_magic_swapped(slice)
}

/// Compute IEEE CRC-32 for cartridge fallback normalization checks.
fn crc32_ieee(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(c & 1)));
        }
    }
    !c
}

/// Reverse 128 KiB banks inside a banked fix-layer `S`-ROM (`[3, 2, 1, 0]` <-> `[0, 1, 2, 3]`).
fn reverse_s_rom_banks(s_rom: &mut [u8]) {
    const BANK_SIZE: usize = 0x2_0000;
    let banks = s_rom.len() / BANK_SIZE;
    if banks < 2 || !s_rom.len().is_multiple_of(BANK_SIZE) {
        return;
    }
    for i in 0..(banks / 2) {
        let j = banks - 1 - i;
        let lo_start = i * BANK_SIZE;
        let hi_start = j * BANK_SIZE;
        let (left, right) = s_rom.split_at_mut(hi_start);
        left[lo_start..lo_start + BANK_SIZE].swap_with_slice(&mut right[..BANK_SIZE]);
    }
}

/// Convert known legacy pre-decrypted `S`-ROMs whose 128 KiB fix banks are stored
/// in pre-inverted logical order into standard hardware order.
fn normalize_fallback_s_rom(ngh_id: u16, s_rom: &mut [u8]) {
    // Legacy `257d-s1.rom` (KOF 2000 decrypted dump, 512 KiB, CRC-32 0x8d1f51fd).
    const KOF2000_DEC_S1_CRC32: u32 = 0x8D1F_51FD;
    if ngh_id == 0x0257 && s_rom.len() == 0x8_0000 && crc32_ieee(s_rom) == KOF2000_DEC_S1_CRC32 {
        reverse_s_rom_banks(s_rom);
    }
}

/// Interleave MAME odd/even C-ROM pairs (`c1`+`c2`, `c3`+`c4`, ...) into linear
/// 128-byte Neo Geo 16×16 tiles (`[bp0, bp1, bp2, bp3]` per 8-pixel row).
///
/// Handles 4 MiB (32 Mbit) C-ROM mask dumps wired to `NEO-273`'s inverted
/// `!C_A20` line (pin 47), where each 4 MiB chip's lower and upper 2 MiB halves
/// are swapped relative to linear tile order (detectable because Neo Geo games
/// place a blank tile at tile `$0000`, which lands at `$8000` when `C_A20` is
/// inverted).
fn interleave_c_roms(mut c_parts: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
    if c_parts.is_empty() {
        return Vec::new();
    }
    // Check if the cartridge uses inverted C_A20 across its 4 MiB C-ROMs.
    let invert_a20 = c_parts.len() >= 2
        && c_parts[0].1.len() == 0x40_0000
        && c_parts[1].1.len() == 0x40_0000
        && !(c_parts[0].1[..64].iter().all(|&b| b == 0)
            && c_parts[1].1[..64].iter().all(|&b| b == 0))
        && c_parts[0].1[0x20_0000..0x20_0040].iter().all(|&b| b == 0)
        && c_parts[1].1[0x20_0000..0x20_0040].iter().all(|&b| b == 0);
    if invert_a20 {
        for (_, rom) in &mut c_parts {
            if rom.len() == 0x40_0000 {
                let (lo, hi) = rom.split_at_mut(0x20_0000);
                lo.swap_with_slice(hi);
            }
        }
    }

    let mut out = Vec::new();
    let mut iter = c_parts.into_iter();
    while let Some((_, odd)) = iter.next() {
        let Some((_, even)) = iter.next() else {
            // Unpaired single C-ROM: pass through as already interleaved.
            out.extend_from_slice(&odd);
            break;
        };
        let half_len = odd.len().max(even.len());
        let rows = half_len / 2;
        out.reserve(rows * 4);
        for r in 0..rows {
            let o0 = odd.get(r * 2).copied().unwrap_or(0);
            let o1 = odd.get(r * 2 + 1).copied().unwrap_or(0);
            let e0 = even.get(r * 2).copied().unwrap_or(0);
            let e1 = even.get(r * 2 + 1).copied().unwrap_or(0);
            out.extend_from_slice(&[o0, o1, e0, e1]);
        }
    }
    out
}

/// Runtime state of the `NEO-PVC` cartridge ASIC (`$2FE000–$2FFFFF`).
///
/// Source: NeoGeo Development Wiki (`wiki.neogeodev.org`), "NEO-PVC".
#[derive(Clone)]
pub struct PvcState {
    /// 8 KiB internal RAM mapped at `$2FE000–$2FFFFF`.
    pub ram: Box<[u8; 0x2000]>,
}

impl Default for PvcState {
    fn default() -> Self {
        Self::new()
    }
}

impl PvcState {
    /// Create zeroed `NEO-PVC` internal RAM.
    pub fn new() -> Self {
        Self { ram: vec![0u8; 0x2000].into_boxed_slice().try_into().expect("8 KiB") }
    }

    /// Read a byte from `$2FE000–$2FFFFF` (`off = addr & 0x1FFF`).
    #[inline(always)]
    pub fn read_byte(&self, off: usize) -> u8 {
        self.ram[off & 0x1FFF]
    }

    /// Read a big-endian word from `$2FE000–$2FFFFF`.
    #[inline(always)]
    pub fn read_word(&self, off: usize) -> u16 {
        let o = off & 0x1FFE;
        u16::from_be_bytes([self.ram[o], self.ram[o + 1]])
    }

    /// Write a byte to `$2FE000–$2FFFFF` and execute PVC color pack/unpack when
    /// `$2FFFE0–$2FFFEC` are written; returns `Some(bank_offset)` if the PVC
    /// bank registers (`$2FFFF0–$2FFFF7`) changed.
    pub fn write_byte(&mut self, off: usize, val: u8) -> Option<usize> {
        let o = off & 0x1FFF;
        self.ram[o] = val;
        self.on_write(o)
    }

    /// Write a big-endian word to `$2FE000–$2FFFFF`.
    pub fn write_word(&mut self, off: usize, val: u16) -> Option<usize> {
        let o = off & 0x1FFE;
        let [hi, lo] = val.to_be_bytes();
        self.ram[o] = hi;
        self.ram[o + 1] = lo;
        self.on_write(o + 1)
    }

    fn on_write(&mut self, off: usize) -> Option<usize> {
        match off {
            // Unpack 16-bit Neo Geo color at $2FFFE0..$2FFFE1 into:
            //   $2FFFE2 = 000GGGGg, $2FFFE3 = 000BBBBb
            //   $2FFFE4 = 0000000D, $2FFFE5 = 000RRRRr
            // Source: wiki.neogeodev.org "NEO-PVC".
            0x1FE0 | 0x1FE1 => {
                let c = u16::from_be_bytes([self.ram[0x1FE0], self.ram[0x1FE1]]);
                let r = (((c >> 8) & 0xF) << 1) | ((c >> 14) & 1);
                let g = (((c >> 4) & 0xF) << 1) | ((c >> 13) & 1);
                let b = ((c & 0xF) << 1) | ((c >> 12) & 1);
                let dark = (c >> 15) & 1;
                self.ram[0x1FE2] = g as u8;
                self.ram[0x1FE3] = b as u8;
                self.ram[0x1FE4] = dark as u8;
                self.ram[0x1FE5] = r as u8;
                None
            }
            // Pack $2FFFE8..$2FFFEB (G, B, D, R) into 16-bit Neo Geo color at $2FFFEC..$2FFFED.
            0x1FE8..=0x1FEB => {
                let g = u16::from(self.ram[0x1FE8] & 0x1F);
                let b = u16::from(self.ram[0x1FE9] & 0x1F);
                let dark = u16::from(self.ram[0x1FEA] & 1);
                let r = u16::from(self.ram[0x1FEB] & 0x1F);
                let packed = (dark << 15)
                    | ((r & 1) << 14)
                    | ((g & 1) << 13)
                    | ((b & 1) << 12)
                    | ((r >> 1) << 8)
                    | ((g >> 1) << 4)
                    | (b >> 1);
                let [hi, lo] = packed.to_be_bytes();
                self.ram[0x1FEC] = hi;
                self.ram[0x1FED] = lo;
                None
            }
            // PVC P-ROM bankswap registers at $2FFFF0..$2FFFF3:
            //   NEO-PVC: ROM address = (($2FFFF2 << 8) | $2FFFF0_MSB) + $100000
            //   Decrypted sets writing standard 1 MiB bank index to $2FFFF0 LSB
            //   with $2FFFF2 == 0 and $2FFFF0 MSB == 0 map to (idx + 1) * $100000.
            // Source: wiki.neogeodev.org "NEO-PVC".
            0x1FF0..=0x1FF3 => {
                if self.ram[0x1FF0] == 0 && self.ram[0x1FF2] == 0 && self.ram[0x1FF3] == 0 {
                    let idx = usize::from(self.ram[0x1FF1]);
                    Some((idx + 1) * 0x10_0000)
                } else {
                    let bank = (u32::from(self.ram[0x1FF2]) << 16)
                        | (u32::from(self.ram[0x1FF3]) << 8)
                        | u32::from(self.ram[0x1FF0]);
                    let offset = (bank as usize & !1) + 0x10_0000;
                    Some(offset)
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_recognizes_mame_standard_and_decrypted_names() {
        assert_eq!(classify_mame_rom("044-p1.rom"), Some((RomKind::P, 1)));
        assert_eq!(classify_mame_rom("251d-c8.rom"), Some((RomKind::C, 8)));
        assert_eq!(classify_mame_rom("268d-v1.rom"), Some((RomKind::V, 1)));
        assert_eq!(classify_mame_rom("269d-m1.rom"), Some((RomKind::M, 1)));
        assert_eq!(classify_mame_rom("272d-s1.rom"), Some((RomKind::S, 1)));
        assert_eq!(classify_mame_rom("202-p1.p1"), Some((RomKind::P, 1)));
        assert_eq!(classify_mame_rom("001-sp1.sp1"), Some((RomKind::P, 1)));
    }

    #[test]
    fn pvc_unpack_and_pack_roundtrips_16bit_neo_color() {
        let mut pvc = PvcState::new();
        pvc.write_word(0x1FE0, 0xD3A7);
        let g = pvc.read_byte(0x1FE2);
        let b = pvc.read_byte(0x1FE3);
        let d = pvc.read_byte(0x1FE4);
        let r = pvc.read_byte(0x1FE5);
        pvc.write_byte(0x1FE8, g);
        pvc.write_byte(0x1FE9, b);
        pvc.write_byte(0x1FEA, d);
        pvc.write_byte(0x1FEB, r);
        assert_eq!(pvc.read_word(0x1FEC), 0xD3A7);
    }

    #[test]
    fn pvc_bankswitch_handles_pvc_formula_and_standard_bank_index() {
        let mut pvc = PvcState::new();
        // Standard decrypted 1 MiB bank index in $2FFFF0 LSB when upper bytes are zero.
        assert_eq!(pvc.write_word(0x1FF0, 0x0003), Some(0x40_0000));
        // NEO-PVC bank formula: (($2FFFF2 << 8) | $2FFFF0_MSB) + $100000.
        pvc.write_word(0x1FF2, 0x1000);
        assert_eq!(pvc.write_word(0x1FF0, 0x0000), Some(0x10_0000 + 0x0010_0000));
    }

    #[test]
    fn normalize_p_rom_byte_swaps_regardless_of_header_version_byte() {
        let mut rom = vec![0u8; 0x200];
        // Byte-swapped "NEO-GEO\x01" header ("EN-OEG\x01O"):
        rom[0x100..0x108].copy_from_slice(b"EN-OEG\x01O");
        normalize_p_rom(&mut rom);
        assert_eq!(&rom[0x100..0x108], b"NEO-GEO\x01");
    }

    #[test]
    fn interleave_c_roms_swaps_halves_when_neo_273_a20_is_inverted() {
        // Two 4 MiB C-ROMs (8 MiB pair) with tile 0 non-zero and tile $8000 zero
        // (characteristic of NEO-273 inverted !C_A20 mask dumps).
        let mut c1 = vec![0u8; 0x40_0000];
        let mut c2 = vec![0u8; 0x40_0000];
        c1[0] = 0xAA; // Non-zero in lower 2 MiB (tile $0000 before swap)
        c2[0] = 0x55;
        let out = interleave_c_roms(vec![(1, c1), (2, c2)]);
        assert_eq!(out.len(), 0x80_0000);
        // After swapping 2 MiB halves per ROM, tile $0000 is blank and tile $8000 carries the data.
        assert!(out[0..128].iter().all(|&b| b == 0));
        assert!(out[0x40_0000..0x40_0080].iter().any(|&b| b != 0));
    }

    fn make_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data) in entries {
            let off = out.len() as u32;
            let crc = crc32_ieee(data);
            let len = data.len() as u32;
            let nlen = name.len() as u16;
            out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&nlen.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            cd.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&nlen.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&off.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn from_bytes_loads_mame_zip_archive_with_p_and_c_roms() {
        let mut p1 = vec![0u8; 0x200];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0201u16.to_be_bytes());
        let s1 = vec![0x11u8; 0x100];
        let c1 = vec![0xAAu8; 64];
        let c2 = vec![0x55u8; 64];
        let zip_bytes = make_stored_zip(&[
            ("201-p1.rom", &p1),
            ("201-s1.rom", &s1),
            ("201-c1.rom", &c1),
            ("201-c2.rom", &c2),
        ]);
        let cart = Cartridge::from_bytes(&zip_bytes).unwrap();
        assert_eq!(cart.ngh_id, 0x0201);
        assert_eq!(cart.p_rom.len(), 0x200);
        assert_eq!(cart.s_rom.len(), 0x100);
        assert_eq!(cart.c_tiles.len(), 32);
    }

    #[test]
    fn from_bytes_splits_v1x_and_v2x_roms_for_adpcm_a_and_b_and_matches_neo_title_id() {
        let mut p1 = vec![0u8; 0x200];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0019u16.to_be_bytes());
        let s1 = vec![0x11u8; 0x100];
        let m1 = vec![0x22u8; 0x100];
        let v11 = vec![0xA1u8; 0x100];
        let v12 = vec![0xA2u8; 0x100];
        let v21 = vec![0xB1u8; 0x100];
        let c1 = vec![0xAAu8; 64];
        let c2 = vec![0x55u8; 64];

        let zip_bytes = make_stored_zip(&[
            ("019-p1.rom", &p1),
            ("019-s1.rom", &s1),
            ("019-m1.rom", &m1),
            ("019-v21.rom", &v21),
            ("019-v11.rom", &v11),
            ("019-v12.rom", &v12),
            ("019-c1.rom", &c1),
            ("019-c2.rom", &c2),
        ]);
        let zip_cart = Cartridge::from_bytes(&zip_bytes).unwrap();
        assert_eq!(zip_cart.v_rom_a.len(), 0x200);
        assert_eq!(&zip_cart.v_rom_a[..0x100], v11.as_slice());
        assert_eq!(&zip_cart.v_rom_a[0x100..], v12.as_slice());
        assert_eq!(zip_cart.v_rom_b, v21);

        // Equivalent `.neo` image with V1 = v11 + v12 and V2 = v21 must match title_id.
        let c_interleaved = interleave_c_roms(vec![(1, c1), (2, c2)]);
        let mut neo = vec![0u8; 0x1000];
        neo[0..3].copy_from_slice(b"NEO");
        neo[0x04..0x08].copy_from_slice(&(p1.len() as u32).to_le_bytes());
        neo[0x08..0x0C].copy_from_slice(&(s1.len() as u32).to_le_bytes());
        neo[0x0C..0x10].copy_from_slice(&(m1.len() as u32).to_le_bytes());
        neo[0x10..0x14].copy_from_slice(&((v11.len() + v12.len()) as u32).to_le_bytes());
        neo[0x14..0x18].copy_from_slice(&(v21.len() as u32).to_le_bytes());
        neo[0x18..0x1C].copy_from_slice(&(c_interleaved.len() as u32).to_le_bytes());
        neo.extend_from_slice(&p1);
        neo.extend_from_slice(&s1);
        neo.extend_from_slice(&m1);
        neo.extend_from_slice(&v11);
        neo.extend_from_slice(&v12);
        neo.extend_from_slice(&v21);
        neo.extend_from_slice(&c_interleaved);

        let neo_cart = Cartridge::from_bytes(&neo).unwrap();
        assert_eq!(neo_cart.v_rom_a, zip_cart.v_rom_a);
        assert_eq!(neo_cart.v_rom_b, zip_cart.v_rom_b);
        assert_eq!(neo_cart.title_id, zip_cart.title_id);
    }

    #[test]
    fn split_v_roms_keeps_unified_single_digit_and_multi_bank_sets_shared() {
        let (a, b, shared) = split_v_roms(vec![(1, vec![1, 2]), (2, vec![3, 4])]);
        assert!(shared);
        assert_eq!(a, vec![1, 2, 3, 4]);
        assert_eq!(b, vec![1, 2, 3, 4]);

        // Sets containing V3x/V4x chips (e.g. PROG-NAM) are not split as V1x/V2x.
        let (a, b, shared) =
            split_v_roms(vec![(11, vec![1]), (21, vec![2]), (31, vec![3]), (41, vec![4])]);
        assert!(shared);
        assert_eq!(a, vec![1, 2, 3, 4]);
        assert_eq!(b, vec![1, 2, 3, 4]);
    }

    #[test]
    fn normalize_p_rom_swaps_4mib_p2_halves_when_bank_ids_are_inverted() {
        for stamp in [0x0F_FFF0usize, 0x0F_FFE0usize] {
            let mut p = vec![0u8; 0x50_0000];
            p[0x100..0x107].copy_from_slice(b"NEO-GEO");
            for (b, id) in [2u16, 3, 0, 1].into_iter().enumerate() {
                let off = 0x10_0000 + b * 0x10_0000 + stamp;
                p[off..off + 2].copy_from_slice(&id.to_be_bytes());
            }
            normalize_p_rom(&mut p);
            for (b, expected) in [0u16, 1, 2, 3].into_iter().enumerate() {
                let off = 0x10_0000 + b * 0x10_0000 + stamp;
                assert_eq!(u16::from_be_bytes([p[off], p[off + 1]]), expected);
            }
        }
    }

    #[test]
    fn from_zip_fallback_ignores_clone_subdirectories_when_root_roms_exist() {
        let mut p1 = vec![0u8; 0x200];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0042u16.to_be_bytes());
        let mut clone_p1 = vec![0xEEu8; 0x200];
        clone_p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        let zip_bytes = make_stored_zip(&[("042-p1.p1", &p1), ("clone/042-pg1.p1", &clone_p1)]);
        let cart = Cartridge::from_bytes(&zip_bytes).unwrap();
        assert_eq!(cart.p_rom.len(), 0x200);
        assert_eq!(cart.ngh_id, 0x0042);
    }

    #[test]
    fn finalize_enables_type_2_fix_banking_for_unlisted_kof2000_with_banked_s_rom() {
        let mut p1 = vec![0u8; 0x200];
        p1[0x100..0x107].copy_from_slice(b"NEO-GEO");
        p1[0x108..0x10A].copy_from_slice(&0x0257u16.to_be_bytes());
        let cart_banked = Cartridge::finalize(
            p1.clone(),
            vec![0u8; 0x8_0000],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            true,
            Vec::new(),
        );
        assert_eq!(cart_banked.fix_bank_type, 2);

        let cart_unbanked = Cartridge::finalize(
            p1,
            vec![0u8; 0x2_0000],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            true,
            Vec::new(),
        );
        assert_eq!(cart_unbanked.fix_bank_type, 0);
    }

    #[test]
    fn reverse_s_rom_banks_reorders_four_128k_banks_into_hardware_order() {
        let mut s_rom = vec![0u8; 0x8_0000];
        for b in 0..4usize {
            s_rom[b * 0x2_0000..(b + 1) * 0x2_0000].fill(b as u8);
        }
        reverse_s_rom_banks(&mut s_rom);
        assert_eq!(s_rom[0], 3);
        assert_eq!(s_rom[0x2_0000], 2);
        assert_eq!(s_rom[0x4_0000], 1);
        assert_eq!(s_rom[0x6_0000], 0);
    }

    #[test]
    fn normalize_fallback_s_rom_leaves_arbitrary_512k_s_rom_unchanged() {
        let mut s_rom = vec![0u8; 0x8_0000];
        for b in 0..4usize {
            s_rom[b * 0x2_0000..(b + 1) * 0x2_0000].fill((b + 1) as u8);
        }
        normalize_fallback_s_rom(0x0257, &mut s_rom);
        assert_eq!(s_rom[0], 1);
        assert_eq!(s_rom[0x6_0000], 4);
    }
}
