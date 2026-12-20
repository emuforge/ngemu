//! Match and load a Neo Geo MVS `.zip` archive against the static manifest by
//! entry CRC-32 and uncompressed size.

use std::collections::HashMap;

use forge_zip::Archive;

use crate::crypto::{DecryptSideData, decrypt_cartridge};
use crate::manifest::{CartScheme, ROM_SETS, meta_for};
use crate::rom_types::{RomEntry, RomFlags, RomSetDesc, place_rom};

/// Decrypted cartridge ROM buffers and metadata produced from a manifest match.
pub struct LoadedCart {
    /// MAME set shortname (e.g. `"kof2000"`, `"mslug3"`).
    pub shortname: &'static str,
    /// Human-readable set description.
    pub description: &'static str,
    /// Protection scheme active for this cartridge.
    pub scheme: CartScheme,
    /// Side data extracted during decryption for runtime protection devices.
    pub side: DecryptSideData,
    /// Fix-layer bankswitching mode (`0` = unbanked, `1` = line-based, `2` = tile-group).
    pub fix_bank_type: u8,
    /// Decrypted 68000 P-ROM (big-endian).
    pub p_rom: Vec<u8>,
    /// Decrypted fix-layer S-ROM.
    pub s_rom: Vec<u8>,
    /// Decrypted Z80 M-ROM.
    pub m_rom: Vec<u8>,
    /// Decrypted ADPCM-A sample ROM.
    pub v_rom_a: Vec<u8>,
    /// Decrypted ADPCM-B sample ROM (`v_shared == true` when empty and shared with `v_rom_a`).
    pub v_rom_b: Vec<u8>,
    /// True when ADPCM-B shares the unified `v_rom_a` buffer.
    pub v_shared: bool,
    /// Decrypted sprite C-ROM in `forge-ng-video` `[bp0, bp1, bp2, bp3]` plane order.
    pub c_rom: Vec<u8>,
}

/// Returns true if the ROM entry must be present in the archive to match a set.
#[inline]
fn is_required(entry: &RomEntry) -> bool {
    !entry.flags.contains(RomFlags::FILL)
        && !entry.flags.contains(RomFlags::NO_DUMP)
        && !entry.flags.contains(RomFlags::OPTIONAL)
        && entry.crc32 != 0
}

/// Find the best matching manifest entry for `archive` by CRC-32 and size.
///
/// Merged archives (parent ROMs at root, clone ROMs in `<clone>/`) match the
/// root parent set cleanly without mixing clone files into the parent buffers.
fn find_best_match(archive: &Archive<'_>) -> Option<&'static RomSetDesc> {
    // Map (crc32, size) -> (best_is_root, entry_index).
    let mut by_crc: HashMap<(u32, u64), (bool, usize)> = HashMap::new();
    for (idx, entry) in archive.entries().iter().enumerate() {
        if entry.is_dir() {
            continue;
        }
        let is_root = !entry.name().contains('/');
        let key = (entry.crc32(), entry.size());
        match by_crc.get(&key) {
            Some(&(prev_root, _)) if prev_root && !is_root => {}
            _ => {
                by_crc.insert(key, (is_root, idx));
            }
        }
    }

    let mut best: Option<((usize, bool, usize), &'static RomSetDesc)> = None;
    for desc in ROM_SETS {
        let mut required_count = 0usize;
        let mut root_hits = 0usize;
        let mut matched_all = true;
        for region in desc.regions {
            for rom in region.entries {
                if !is_required(rom) {
                    continue;
                }
                required_count += 1;
                let Some(&(is_root, _)) = by_crc.get(&(rom.crc32, rom.size as u64)) else {
                    matched_all = false;
                    break;
                };
                if is_root {
                    root_hits += 1;
                }
            }
            if !matched_all {
                break;
            }
        }
        if !matched_all || required_count == 0 {
            continue;
        }
        // Prefer sets whose required ROMs live at the archive root, then parents over clones,
        // then sets with more matched ROM chips.
        let score = (root_hits, desc.parent.is_none(), required_count);
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, desc));
        }
    }
    best.map(|(_, desc)| desc)
}

/// Attempt to identify `archive` against the static Neo Geo MVS manifest, load
/// its regions, run post-load rearrangements, and decrypt all protected ROMs.
///
/// Returns `Ok(None)` when no manifest set matches completely (so the caller can
/// fall back to generic filename-based loading for decrypted/homebrew/test ROMs).
pub fn match_and_load_zip(
    archive: &Archive<'_>,
    max_entry_bytes: u64,
) -> Result<Option<LoadedCart>, String> {
    let Some(desc) = find_best_match(archive) else {
        return Ok(None);
    };

    let mut by_crc: HashMap<(u32, u64), (bool, usize)> = HashMap::new();
    for (idx, entry) in archive.entries().iter().enumerate() {
        if entry.is_dir() {
            continue;
        }
        let is_root = !entry.name().contains('/');
        let key = (entry.crc32(), entry.size());
        match by_crc.get(&key) {
            Some(&(prev_root, _)) if prev_root && !is_root => {}
            _ => {
                by_crc.insert(key, (is_root, idx));
            }
        }
    }

    let mut p_rom = Vec::new();
    let mut s_rom = Vec::new();
    let mut m_rom = Vec::new();
    let mut audiocrypt = Vec::new();
    let mut v_rom_a = Vec::new();
    let mut v_rom_b = Vec::new();
    let mut c_rom = Vec::new();

    // Cache decompressed entry indices so shared ROM entries decompress once.
    let mut cache: HashMap<usize, Vec<u8>> = HashMap::new();

    for region_desc in desc.regions {
        let mut buf = vec![region_desc.fill_byte; region_desc.total_size];
        for rom in region_desc.entries {
            if rom.flags.contains(RomFlags::FILL) || rom.flags.contains(RomFlags::NO_DUMP) {
                continue;
            }
            let Some(&(_, entry_idx)) = by_crc.get(&(rom.crc32, rom.size as u64)) else {
                if rom.flags.contains(RomFlags::OPTIONAL) {
                    continue;
                }
                return Err(format!(
                    "manifest set '{}' missing required ROM '{}' (crc {:08x}, {} bytes)",
                    desc.shortname, rom.name, rom.crc32, rom.size
                ));
            };
            let data = if let Some(cached) = cache.get(&entry_idx) {
                cached.clone()
            } else {
                let raw = archive
                    .read_entry(entry_idx, max_entry_bytes)
                    .map_err(|e| format!("failed to decompress '{}': {e}", rom.name))?;
                cache.insert(entry_idx, raw.clone());
                raw
            };
            place_rom(&mut buf, rom, data)?;
        }
        match region_desc.name {
            "maincpu" => p_rom = buf,
            "fixed" => s_rom = buf,
            "audiocpu" => m_rom = buf,
            "audiocrypt" => audiocrypt = buf,
            "adpcma" => v_rom_a = buf,
            "adpcmb" => v_rom_b = buf,
            "sprites" => c_rom = buf,
            _ => {}
        }
    }

    let meta = meta_for(desc.shortname);
    let side = decrypt_cartridge(
        meta,
        &mut p_rom,
        &mut s_rom,
        &mut m_rom,
        &audiocrypt,
        &mut v_rom_a,
        &mut v_rom_b,
        &mut c_rom,
    );

    let v_shared = v_rom_b.is_empty();
    let fix_bank_type = side.fix_bank_type;

    Ok(Some(LoadedCart {
        shortname: desc.shortname,
        description: desc.description,
        scheme: meta.scheme,
        side,
        fix_bank_type,
        p_rom,
        s_rom,
        m_rom,
        v_rom_a,
        v_rom_b,
        v_shared,
        c_rom,
    }))
}
