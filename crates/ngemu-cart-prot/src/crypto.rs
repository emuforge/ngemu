//! Static Neo Geo MVS cartridge ROM decryption and post-load layout helpers.
//!
//! Ported from audited MAME `mame0289` (`BSD-3-Clause`) sources:
//! - `src/devices/bus/neogeo/prot_pcm2.cpp`
//! - `src/devices/bus/neogeo/prot_sma.cpp`
//! - `src/devices/bus/neogeo/prot_kof2k2.cpp`
//! - `src/devices/bus/neogeo/prot_pvc.cpp`
//! - `src/devices/bus/neogeo/prot_kof98.cpp`
//! - `src/devices/bus/neogeo/sbp.cpp`
//! - `src/devices/bus/neogeo/prot_misc.cpp`
//! - `src/devices/bus/neogeo/prot_cthd.cpp`
//! - `src/devices/bus/neogeo/prot_kof2k3bl.cpp`
//! - `src/mame/snk/neopcb.cpp`

use crate::cmc::{bitswap, cmc42_gfx_decrypt, cmc50_gfx_decrypt, cmc50_m1_decrypt, sfix_decrypt};
use crate::manifest::{
    BootVariant, CartScheme, Kof2k2Variant, NeoGeoMeta, Pcm2Variant, PostLoadOp, PvcVariant,
    SmaVariant,
};

// CMC42 / CMC50 sprite decryption keys (from MAME prot_cmc.h).
const KOF99_GFX_KEY: u8 = 0x00;
const GAROU_GFX_KEY: u8 = 0x06;
const MSLUG3_GFX_KEY: u8 = 0xAD;
const KOF2000_GFX_KEY: u8 = 0x00;
const MSLUG4_GFX_KEY: u8 = 0x31;
const ROTD_GFX_KEY: u8 = 0x3F;
const PNYAA_GFX_KEY: u8 = 0x2E;
const KOF2002_GFX_KEY: u8 = 0xEC;
const MATRIM_GFX_KEY: u8 = 0x6A;
const SAMSHO5_GFX_KEY: u8 = 0x0F;
const SAMSHO5SP_GFX_KEY: u8 = 0x0D;
const MSLUG5_GFX_KEY: u8 = 0x19;
const SVC_GFX_KEY: u8 = 0x57;
const KOF2003_GFX_KEY: u8 = 0x9D;

/// Extra state extracted during cartridge decryption for runtime protection devices.
#[derive(Clone, Debug, Default)]
pub struct DecryptSideData {
    /// Original decrypted P-ROM words at `$000100..$000103` for KOF '98 overlay protection.
    pub kof98_default: [u16; 2],
    /// Initial overlay word at `$058196` for KOF 2003 bootleg protection.
    pub kf2k3bl_overlay: u16,
    /// Initial 128 KiB cart RAM2 snapshot for KOF 10th Anniversary bootleg.
    pub kof10th_ram2: Vec<u8>,
    /// Fix-layer bankswitching mode (`0` = unbanked, `1` = Garou/CMC42, `2` = KOF2000/CMC50).
    pub fix_bank_type: u8,
}

#[inline]
fn read_be16(buf: &[u8], word_idx: usize) -> u16 {
    let o = word_idx * 2;
    u16::from_be_bytes([buf[o], buf[o + 1]])
}

#[inline]
fn write_be16(buf: &mut [u8], word_idx: usize, val: u16) {
    let o = word_idx * 2;
    let bytes = val.to_be_bytes();
    buf[o] = bytes[0];
    buf[o + 1] = bytes[1];
}

#[inline]
fn swap_bytes_16(buf: &mut [u8]) {
    for pair in buf.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
}

/// Apply structural post-load ROM rearrangements matching MAME `ROM_CONTINUE` / `ROM_COPY` / `ROM_IGNORE`.
pub fn apply_post_load(
    op: PostLoadOp,
    p_rom: &mut Vec<u8>,
    s_rom: &mut Vec<u8>,
    m_rom: &mut [u8],
    v_rom_a: &[u8],
    v_rom_b: &mut Vec<u8>,
    c_rom: &mut [u8],
) {
    match op {
        PostLoadOp::None => {}
        PostLoadOp::SwapP1Halves => {
            if p_rom.len() >= 0x20_0000 {
                let (lo, hi) = p_rom.split_at_mut(0x10_0000);
                lo.swap_with_slice(&mut hi[..0x10_0000]);
            }
        }
        PostLoadOp::SwapCChunks8M | PostLoadOp::SwapCChunks6M => {
            if c_rom.len() >= 0x60_0000 {
                let (_, rest) = c_rom.split_at_mut(0x20_0000);
                let (a, b) = rest.split_at_mut(0x20_0000);
                a.swap_with_slice(&mut b[..0x20_0000]);
            }
        }
        PostLoadOp::SbpFixTruncate => {
            if s_rom.len() > 0x2_0000 {
                s_rom.truncate(0x2_0000);
            }
        }
        PostLoadOp::Kof97oroP => {
            if p_rom.len() >= 0x50_0000 {
                let (_, r1) = p_rom.split_at_mut(0x10_0000);
                let (a, r2) = r1.split_at_mut(0x10_0000);
                let (b, r3) = r2.split_at_mut(0x10_0000);
                let (c, d) = r3.split_at_mut(0x10_0000);
                a.swap_with_slice(b);
                c.swap_with_slice(&mut d[..0x10_0000]);
            }
        }
        PostLoadOp::Kf2k3blP => {
            if p_rom.len() >= 0x90_0000 {
                p_rom.copy_within(0x80_0000..0x90_0000, 0x00_0000);
                p_rom[0x70_0000..0x80_0000].fill(0);
                p_rom.truncate(0x80_0000);
            }
        }
        PostLoadOp::SwapM1Halves => {
            if m_rom.len() >= 0x2_0000 {
                let (lo, hi) = m_rom.split_at_mut(0x1_0000);
                lo.swap_with_slice(&mut hi[..0x1_0000]);
            }
        }
        PostLoadOp::SwapS1AndM1Halves => {
            if s_rom.len() >= 0x2_0000 {
                let (lo, hi) = s_rom.split_at_mut(0x1_0000);
                lo.swap_with_slice(&mut hi[..0x1_0000]);
            }
            if m_rom.len() >= 0x2_0000 {
                let (lo, hi) = m_rom.split_at_mut(0x1_0000);
                lo.swap_with_slice(&mut hi[..0x1_0000]);
            }
        }
        PostLoadOp::CopyAdpcmB { offset, len } => {
            if v_rom_b.is_empty() && offset + len <= v_rom_a.len() {
                v_rom_b.extend_from_slice(&v_rom_a[offset..offset + len]);
            }
        }
    }
}

/// Run cartridge-specific ROM decryption for `meta` on all loaded ROM regions.
///
/// Note: C-ROM decryption runs on MAME's `[bp0, bp2, bp1, bp3]` interleaved layout.
/// After decryption completes, this function converts `c_rom` to `forge-ng-video`'s
/// `[bp0, bp1, bp2, bp3]` plane order so `pack_sprite_tiles` produces exact tiles.
#[allow(clippy::too_many_arguments)]
pub fn decrypt_cartridge(
    meta: NeoGeoMeta,
    p_rom: &mut Vec<u8>,
    s_rom: &mut Vec<u8>,
    m_rom: &mut Vec<u8>,
    audiocrypt: &[u8],
    v_rom_a: &mut [u8],
    v_rom_b: &mut Vec<u8>,
    c_rom: &mut [u8],
) -> DecryptSideData {
    apply_post_load(meta.post_load, p_rom, s_rom, m_rom, v_rom_a, v_rom_b, c_rom);

    let mut side = DecryptSideData::default();

    match meta.scheme {
        CartScheme::Standard | CartScheme::Vliner | CartScheme::FatFury2 | CartScheme::MslugX => {}

        CartScheme::Kof98 => {
            side.kof98_default = kof98_decrypt_68k(p_rom);
        }

        CartScheme::Sbp => {
            sbp_patch_68k(p_rom);
        }

        CartScheme::Kog => {
            kog_px_decrypt(p_rom);
            sx_decrypt(s_rom, 1);
            cx_decrypt(c_rom);
        }

        CartScheme::Cmc42 { key, fix_bank } => {
            cmc42_gfx_decrypt(c_rom, key);
            sfix_decrypt(c_rom, s_rom);
            side.fix_bank_type = fix_bank;
        }

        CartScheme::Cmc50 { key, fix_bank, .. } => {
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            cmc50_gfx_decrypt(c_rom, key);
            sfix_decrypt(c_rom, s_rom);
            side.fix_bank_type = fix_bank;
        }

        CartScheme::Sma(variant) => match variant {
            SmaVariant::Kof99 => {
                sma_kof99_decrypt_68k(p_rom);
                cmc42_gfx_decrypt(c_rom, KOF99_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 1;
            }
            SmaVariant::Garou => {
                sma_garou_decrypt_68k(p_rom);
                cmc42_gfx_decrypt(c_rom, GAROU_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 1;
            }
            SmaVariant::GarouH => {
                sma_garouh_decrypt_68k(p_rom);
                cmc42_gfx_decrypt(c_rom, GAROU_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 1;
            }
            SmaVariant::Mslug3 => {
                sma_mslug3_decrypt_68k(p_rom);
                cmc42_gfx_decrypt(c_rom, MSLUG3_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 1;
            }
            SmaVariant::Mslug3a => {
                sma_mslug3a_decrypt_68k(p_rom);
                cmc42_gfx_decrypt(c_rom, MSLUG3_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 1;
            }
            SmaVariant::Kof2000 => {
                sma_kof2000_decrypt_68k(p_rom);
                if !audiocrypt.is_empty() {
                    *m_rom = cmc50_m1_decrypt(audiocrypt);
                }
                cmc50_gfx_decrypt(c_rom, KOF2000_GFX_KEY);
                sfix_decrypt(c_rom, s_rom);
                side.fix_bank_type = 2;
            }
        },

        CartScheme::Pcm2(variant) => {
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            match variant {
                Pcm2Variant::Mslug4 => {
                    cmc50_gfx_decrypt(c_rom, MSLUG4_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_decrypt(v_rom_a, 8);
                    side.fix_bank_type = 1;
                }
                Pcm2Variant::Ms4Plus => {
                    cmc50_gfx_decrypt(c_rom, MSLUG4_GFX_KEY);
                    pcm2_decrypt(v_rom_a, 8);
                    side.fix_bank_type = 0;
                }
                Pcm2Variant::Rotd => {
                    cmc50_gfx_decrypt(c_rom, ROTD_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_decrypt(v_rom_a, 16);
                    side.fix_bank_type = 1;
                }
                Pcm2Variant::Pnyaa => {
                    cmc50_gfx_decrypt(c_rom, PNYAA_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_decrypt(v_rom_a, 4);
                    side.fix_bank_type = 1;
                }
            }
        }

        CartScheme::Kof2002(variant) => {
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            match variant {
                Kof2k2Variant::Kof2002 => {
                    kof2002_decrypt_68k(p_rom);
                    cmc50_gfx_decrypt(c_rom, KOF2002_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_swap(v_rom_a, 0);
                    side.fix_bank_type = 0;
                }
                Kof2k2Variant::Kf2k2Pls => {
                    kof2002_decrypt_68k(p_rom);
                    cmc50_gfx_decrypt(c_rom, KOF2002_GFX_KEY);
                    pcm2_swap(v_rom_a, 0);
                    side.fix_bank_type = 0;
                }
                Kof2k2Variant::Matrim => {
                    kof2002_decrypt_68k(p_rom);
                    cmc50_gfx_decrypt(c_rom, MATRIM_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_swap(v_rom_a, 1);
                    side.fix_bank_type = 2;
                }
                Kof2k2Variant::Samsho5 => {
                    samsho5_decrypt_68k(p_rom);
                    cmc50_gfx_decrypt(c_rom, SAMSHO5_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_swap(v_rom_a, 4);
                    side.fix_bank_type = 1;
                }
                Kof2k2Variant::Samsh5sp => {
                    samsh5sp_decrypt_68k(p_rom);
                    cmc50_gfx_decrypt(c_rom, SAMSHO5SP_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    pcm2_swap(v_rom_a, 6);
                    side.fix_bank_type = 1;
                }
            }
        }

        CartScheme::Pvc(variant) => {
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            match variant {
                PvcVariant::Mslug5 => {
                    pvc_mslug5_decrypt_68k(p_rom);
                    pcm2_swap(v_rom_a, 2);
                    cmc50_gfx_decrypt(c_rom, MSLUG5_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    side.fix_bank_type = 1;
                }
                PvcVariant::Svc => {
                    pvc_svc_decrypt_68k(p_rom);
                    pcm2_swap(v_rom_a, 3);
                    cmc50_gfx_decrypt(c_rom, SVC_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    side.fix_bank_type = 2;
                }
                PvcVariant::Kof2003 => {
                    pvc_kof2003_decrypt_68k(p_rom);
                    pcm2_swap(v_rom_a, 5);
                    cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    side.fix_bank_type = 2;
                }
                PvcVariant::Kof2003h => {
                    pvc_kof2003h_decrypt_68k(p_rom);
                    pcm2_swap(v_rom_a, 5);
                    cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
                    sfix_decrypt(c_rom, s_rom);
                    side.fix_bank_type = 2;
                }
            }
        }

        CartScheme::NeoPcbMs5 => {
            pvc_mslug5_decrypt_68k(p_rom);
            pcm2_swap(v_rom_a, 2);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            svcpcb_gfx_decrypt(c_rom);
            cmc50_gfx_decrypt(c_rom, MSLUG5_GFX_KEY);
            sfix_decrypt(c_rom, s_rom);
            svcpcb_s1data_decrypt(s_rom);
            side.fix_bank_type = 2;
        }

        CartScheme::NeoPcbSvc => {
            pvc_svc_decrypt_68k(p_rom);
            pcm2_swap(v_rom_a, 3);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            svcpcb_gfx_decrypt(c_rom);
            cmc50_gfx_decrypt(c_rom, SVC_GFX_KEY);
            sfix_decrypt(c_rom, s_rom);
            svcpcb_s1data_decrypt(s_rom);
            side.fix_bank_type = 2;
        }

        CartScheme::NeoPcbKf2k3 => {
            pvc_kf2k3pcb_decrypt_68k(p_rom);
            pcm2_swap(v_rom_a, 5);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            for b in m_rom.iter_mut() {
                *b = bitswap(*b as u32, &[5, 6, 1, 4, 3, 0, 7, 2]) as u8;
            }
            kf2k3pcb_gfx_decrypt(c_rom);
            cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
            sfix_decrypt(c_rom, s_rom);
            kf2k3pcb_decrypt_s1data(c_rom, s_rom);
            side.fix_bank_type = 2;
        }

        CartScheme::Boot(variant) => {
            decrypt_boot(variant, p_rom, s_rom, m_rom, audiocrypt, v_rom_a, c_rom, &mut side);
        }
    }

    // Convert MAME C-ROM plane byte order [bp0, bp2, bp1, bp3] to forge-ng-video
    // order [bp0, bp1, bp2, bp3].
    for chunk in c_rom.as_chunks_mut::<4>().0 {
        chunk.swap(1, 2);
    }

    side
}

#[allow(clippy::too_many_arguments)]
fn decrypt_boot(
    variant: BootVariant,
    p_rom: &mut [u8],
    s_rom: &mut [u8],
    m_rom: &mut Vec<u8>,
    audiocrypt: &[u8],
    v_rom_a: &mut [u8],
    c_rom: &mut [u8],
    side: &mut DecryptSideData,
) {
    match variant {
        BootVariant::Garoubl => {
            sx_decrypt(s_rom, 2);
            cx_decrypt(c_rom);
        }
        BootVariant::Kof97oro => {
            kof97oro_px_decode(p_rom);
            sx_decrypt(s_rom, 1);
            cx_decrypt(c_rom);
        }
        BootVariant::Kf10thep => {
            kf10thep_px_decrypt(p_rom);
            sx_decrypt(s_rom, 1);
        }
        BootVariant::Kf2k5uni => {
            kf2k5uni_px_decrypt(p_rom);
            kf2k5uni_sx_decrypt(s_rom);
            kf2k5uni_mx_decrypt(m_rom);
        }
        BootVariant::Kof2k4se => {
            kof2k4se_decrypt_68k(p_rom);
        }
        BootVariant::Lans2004 => {
            lans2004_decrypt_68k(p_rom);
            lans2004_vx_decrypt(v_rom_a);
            sx_decrypt(s_rom, 1);
            cx_decrypt(c_rom);
        }
        BootVariant::Samsho5b => {
            samsho5b_px_decrypt(p_rom);
            samsho5b_vx_decrypt(v_rom_a);
            sx_decrypt(s_rom, 1);
            cx_decrypt(c_rom);
        }
        BootVariant::Mslug3b6 => {
            sx_decrypt(s_rom, 2);
            cmc42_gfx_decrypt(c_rom, MSLUG3_GFX_KEY);
        }
        BootVariant::Ms5plus => {
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            cmc50_gfx_decrypt(c_rom, MSLUG5_GFX_KEY);
            pcm2_swap(v_rom_a, 2);
            sx_decrypt(s_rom, 1);
        }
        BootVariant::Mslug5b => {
            mslug5b_vx_decrypt(v_rom_a);
            sx_decrypt(s_rom, 2);
            mslug5b_cx_decrypt(c_rom);
        }
        BootVariant::Kof2002b => {
            kof2002_decrypt_68k(p_rom);
            pcm2_swap(v_rom_a, 0);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            kof2002b_gfx_decrypt(c_rom, 0x400_0000);
            kof2002b_gfx_decrypt(s_rom, 0x2_0000);
        }
        BootVariant::Kf2k2mp => {
            kf2k2mp_decrypt(p_rom);
            pcm2_swap(v_rom_a, 0);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            sx_decrypt(s_rom, 2);
            cmc50_gfx_decrypt(c_rom, KOF2002_GFX_KEY);
        }
        BootVariant::Kf2k2mp2 => {
            kf2k2mp2_px_decrypt(p_rom);
            pcm2_swap(v_rom_a, 0);
            if !audiocrypt.is_empty() {
                *m_rom = cmc50_m1_decrypt(audiocrypt);
            }
            sx_decrypt(s_rom, 1);
            cmc50_gfx_decrypt(c_rom, KOF2002_GFX_KEY);
        }
        BootVariant::Kof10th => {
            kof10th_decrypt(p_rom);
            if p_rom.len() >= 0x10_0000 {
                side.kof10th_ram2 = p_rom[0x0E_0000..0x10_0000].to_vec();
            }
        }
        BootVariant::Svcboot => {
            svcboot_px_decrypt(p_rom);
            svcboot_cx_decrypt(c_rom);
        }
        BootVariant::Svcplus => {
            svcplus_px_decrypt(p_rom);
            svcboot_cx_decrypt(c_rom);
            sx_decrypt(s_rom, 1);
            svcplus_px_hack(p_rom);
        }
        BootVariant::Svcplusa => {
            svcplusa_px_decrypt(p_rom);
            svcboot_cx_decrypt(c_rom);
            svcplus_px_hack(p_rom);
        }
        BootVariant::Svcsplus => {
            svcsplus_px_decrypt(p_rom);
            sx_decrypt(s_rom, 2);
            svcboot_cx_decrypt(c_rom);
            svcsplus_px_hack(p_rom);
        }
        BootVariant::Cthd2k3 => {
            decrypt_cthd2003(c_rom, m_rom, s_rom);
            patch_cthd2003(p_rom);
        }
        BootVariant::Ct2k3sp => {
            decrypt_ct2k3sp(c_rom, m_rom, s_rom);
            patch_cthd2003(p_rom);
        }
        BootVariant::Ct2k3sa => {
            decrypt_ct2k3sa(c_rom, m_rom);
            patch_cthd2003(p_rom);
        }
        BootVariant::Matrimbl => {
            kof2002_decrypt_68k(p_rom);
            sfix_decrypt(c_rom, s_rom);
            matrimbl_decrypt(c_rom, m_rom);
            side.fix_bank_type = 2;
        }
        BootVariant::Kf2k3bl => {
            cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
            pcm2_swap(v_rom_a, 5);
            sx_decrypt(s_rom, 1);
        }
        BootVariant::Kf2k3pl => {
            cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
            pcm2_swap(v_rom_a, 5);
            side.kf2k3bl_overlay = kf2k3pl_px_decrypt(p_rom);
            sx_decrypt(s_rom, 1);
        }
        BootVariant::Kf2k3upl => {
            cmc50_gfx_decrypt(c_rom, KOF2003_GFX_KEY);
            pcm2_swap(v_rom_a, 5);
            side.kf2k3bl_overlay = kf2k3upl_px_decrypt(p_rom);
            sx_decrypt(s_rom, 2);
        }
    }
}

// ============================================================================
// NEO-PCM2 ADPCM V-ROM Decryption (prot_pcm2.cpp)
// ============================================================================

/// NEO-PCM2 early address-line swap (`mslug4`, `ms4plus`, `rotd`, `pnyaa`).
pub fn pcm2_decrypt(ymrom: &mut [u8], value: usize) {
    if ymrom.len() < value || value < 4 {
        return;
    }
    let words = value / 2;
    let xor_mask = value / 4;
    let mut buf = vec![0u8; value];
    let limit = (ymrom.len() / value) * value;
    for chunk in ymrom[..limit].chunks_exact_mut(value) {
        buf.copy_from_slice(chunk);
        for j in 0..words {
            let src = (j ^ xor_mask) * 2;
            let dst = j * 2;
            chunk[dst] = buf[src];
            chunk[dst + 1] = buf[src + 1];
        }
    }
}

/// NEO-PCM2 late scrambling (`kof2002`, `matrim`, `mslug5`, `svc`, `samsho5`, `kof2003`, `samsh5sp`).
pub fn pcm2_swap(ymrom: &mut [u8], value: usize) {
    const ADDRS: [[u32; 2]; 7] = [
        [0x00_0000, 0x0A_5000],
        [0xFF_CE20, 0x00_1000],
        [0xFE_2CF6, 0x04_E001],
        [0xFF_AC28, 0x0C_2000],
        [0xFE_B2C0, 0x00_A000],
        [0xFF_14EA, 0x0A_7001],
        [0xFF_B440, 0x00_2000],
    ];
    const XORDATA: [[u8; 8]; 7] = [
        [0xF9, 0xE0, 0x5D, 0xF3, 0xEA, 0x92, 0xBE, 0xEF],
        [0xC4, 0x83, 0xA8, 0x5F, 0x21, 0x27, 0x64, 0xAF],
        [0xC3, 0xFD, 0x81, 0xAC, 0x6D, 0xE7, 0xBF, 0x9E],
        [0xC3, 0xFD, 0x81, 0xAC, 0x6D, 0xE7, 0xBF, 0x9E],
        [0xCB, 0x29, 0x7D, 0x43, 0xD2, 0x3A, 0xC2, 0xB4],
        [0x4B, 0xA4, 0x63, 0x46, 0xF0, 0x91, 0xEA, 0x62],
        [0x4B, 0xA4, 0x63, 0x46, 0xF0, 0x91, 0xEA, 0x62],
    ];

    if value >= ADDRS.len() || ymrom.len() < 0x100_0000 {
        return;
    }
    let buf = ymrom[..0x100_0000].to_vec();
    let add = ADDRS[value][0];
    let xor_addr = ADDRS[value][1];
    let xors = XORDATA[value];

    for i in 0..0x100_0000u32 {
        // Swaps bit 16 and bit 0 of the 24-bit address.
        let j = ((i & 0xFE_FFFE) | ((i & 1) << 16) | ((i >> 16) & 1)) ^ xor_addr;
        let d = i.wrapping_add(add) & 0xFF_FFFF;
        ymrom[j as usize] = buf[d as usize] ^ xors[(j & 7) as usize];
    }
}

// ============================================================================
// SMA 68000 P-ROM Decryption (prot_sma.cpp)
// ============================================================================

fn sma_swap_data(rom: &mut [u8], bits: &[u8; 16]) {
    let words = rom.len() / 2;
    for i in 0..words {
        let w = read_be16(rom, i);
        write_be16(rom, i, bitswap(u32::from(w), bits) as u16);
    }
}

fn sma_swap_banked(rom: &mut [u8], byte_len: usize, block_bytes: usize, bits: &[u8]) {
    let block_words = block_bytes / 2;
    let mut buf = vec![0u16; block_words];
    let mut offset = 0;
    while offset + block_bytes <= byte_len && offset + block_bytes <= rom.len() {
        let base_w = offset / 2;
        for (j, slot) in buf.iter_mut().enumerate() {
            *slot = read_be16(rom, base_w + j);
        }
        for j in 0..block_words {
            let src = bitswap(j as u32, bits) as usize;
            write_be16(rom, base_w + j, buf[src]);
        }
        offset += block_bytes;
    }
}

fn sma_relocate_fixed(base: &mut [u8], src_byte_offset: usize, bits: &[u8; 19]) {
    let src_w = src_byte_offset / 2;
    for i in 0..(0x0C_0000 / 2) {
        let w = read_be16(base, src_w + bitswap(i as u32, bits) as usize);
        write_be16(base, i, w);
    }
}

fn sma_kof99_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[13, 7, 3, 0, 9, 4, 5, 6, 1, 12, 8, 14, 10, 11, 2, 15],
    );
    sma_swap_banked(&mut base[0x10_0000..], 0x60_0000, 0x800, &[6, 2, 4, 9, 8, 3, 1, 7, 0, 5]);
    sma_relocate_fixed(
        base,
        0x70_0000,
        &[18, 11, 6, 14, 17, 16, 5, 8, 10, 12, 0, 4, 3, 2, 7, 9, 15, 13, 1],
    );
}

fn sma_garou_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[13, 12, 14, 10, 8, 2, 3, 1, 5, 9, 11, 4, 15, 0, 6, 7],
    );
    sma_relocate_fixed(
        base,
        0x71_0000,
        &[18, 4, 5, 16, 14, 7, 9, 6, 13, 17, 15, 3, 1, 2, 12, 11, 8, 10, 0],
    );
    sma_swap_banked(
        &mut base[0x10_0000..],
        0x80_0000,
        0x8000,
        &[9, 4, 8, 3, 13, 6, 2, 7, 0, 12, 1, 11, 10, 5],
    );
}

fn sma_garouh_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[14, 5, 1, 11, 7, 4, 10, 15, 3, 12, 8, 13, 0, 2, 9, 6],
    );
    sma_relocate_fixed(
        base,
        0x7F_8000,
        &[18, 5, 16, 11, 2, 6, 7, 17, 3, 12, 8, 14, 4, 0, 9, 1, 10, 15, 13],
    );
    sma_swap_banked(
        &mut base[0x10_0000..],
        0x80_0000,
        0x8000,
        &[12, 8, 1, 7, 11, 3, 13, 10, 6, 9, 5, 4, 0, 2],
    );
}

fn sma_mslug3_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[4, 11, 14, 3, 1, 13, 0, 7, 2, 8, 12, 15, 10, 9, 5, 6],
    );
    sma_relocate_fixed(
        base,
        0x5D_0000,
        &[18, 15, 2, 1, 13, 3, 0, 9, 6, 16, 4, 11, 5, 7, 12, 17, 14, 10, 8],
    );
    sma_swap_banked(
        &mut base[0x10_0000..],
        0x80_0000,
        0x1_0000,
        &[2, 11, 0, 14, 6, 4, 13, 8, 9, 3, 10, 7, 5, 12, 1],
    );
}

fn sma_mslug3a_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[2, 11, 12, 14, 9, 3, 1, 4, 13, 7, 6, 8, 10, 15, 0, 5],
    );
    sma_relocate_fixed(
        base,
        0x5D_0000,
        &[18, 1, 16, 14, 7, 17, 5, 8, 4, 15, 6, 3, 2, 0, 13, 10, 12, 9, 11],
    );
    sma_swap_banked(
        &mut base[0x10_0000..],
        0x80_0000,
        0x1_0000,
        &[12, 0, 11, 3, 4, 13, 6, 8, 14, 7, 5, 2, 10, 9, 1],
    );
}

fn sma_kof2000_decrypt_68k(base: &mut [u8]) {
    if base.len() < 0x90_0000 {
        return;
    }
    sma_swap_data(
        &mut base[0x10_0000..0x90_0000],
        &[12, 8, 11, 3, 15, 14, 7, 0, 10, 13, 6, 5, 9, 2, 1, 4],
    );
    sma_swap_banked(&mut base[0x10_0000..], 0x63_A000, 0x800, &[4, 1, 3, 8, 6, 2, 7, 0, 9, 5]);
    sma_relocate_fixed(
        base,
        0x73_A000,
        &[18, 8, 4, 15, 13, 3, 14, 16, 2, 6, 17, 7, 12, 10, 0, 5, 11, 1, 9],
    );
}

// ============================================================================
// KOF2002 / Matrimelee / SamSho5 P-ROM Block Swap (prot_kof2k2.cpp)
// ============================================================================

fn kof2002_decrypt_68k(cpurom: &mut [u8]) {
    const SEC: [usize; 8] =
        [0x10_0000, 0x28_0000, 0x30_0000, 0x18_0000, 0x00_0000, 0x38_0000, 0x20_0000, 0x08_0000];
    if cpurom.len() < 0x50_0000 {
        return;
    }
    let src = &mut cpurom[0x10_0000..0x50_0000];
    let copy = src.to_vec();
    for (i, &off) in SEC.iter().enumerate() {
        src[i * 0x8_0000..(i + 1) * 0x8_0000].copy_from_slice(&copy[off..off + 0x8_0000]);
    }
}

fn samsho5_decrypt_68k(cpurom: &mut [u8]) {
    const SEC: [usize; 16] = [
        0x00_0000, 0x08_0000, 0x70_0000, 0x68_0000, 0x50_0000, 0x18_0000, 0x20_0000, 0x48_0000,
        0x30_0000, 0x78_0000, 0x60_0000, 0x28_0000, 0x10_0000, 0x58_0000, 0x40_0000, 0x38_0000,
    ];
    if cpurom.len() < 0x80_0000 {
        return;
    }
    let copy = cpurom[..0x80_0000].to_vec();
    for (i, &off) in SEC.iter().enumerate() {
        cpurom[i * 0x8_0000..(i + 1) * 0x8_0000].copy_from_slice(&copy[off..off + 0x8_0000]);
    }
}

fn samsh5sp_decrypt_68k(cpurom: &mut [u8]) {
    const SEC: [usize; 16] = [
        0x00_0000, 0x08_0000, 0x50_0000, 0x48_0000, 0x60_0000, 0x58_0000, 0x70_0000, 0x28_0000,
        0x10_0000, 0x68_0000, 0x40_0000, 0x78_0000, 0x20_0000, 0x38_0000, 0x30_0000, 0x18_0000,
    ];
    if cpurom.len() < 0x80_0000 {
        return;
    }
    let copy = cpurom[..0x80_0000].to_vec();
    for (i, &off) in SEC.iter().enumerate() {
        cpurom[i * 0x8_0000..(i + 1) * 0x8_0000].copy_from_slice(&copy[off..off + 0x8_0000]);
    }
}

// ============================================================================
// NEO-PVC P-ROM Decryption (prot_pvc.cpp)
//
// MAME's PVC decryptors operate on host-little-endian 16-bit word buffers
// (`BYTE_XOR_LE(a) == a` on LE). Converting BE -> LE before running and
// LE -> BE afterwards keeps the byte-level XOR and middle-word bitswap
// 100% identical to MAME.
// ============================================================================

fn pvc_mslug5_decrypt_68k(rom: &mut [u8]) {
    const XOR1: [u8; 0x20] = [
        0xC2, 0x4B, 0x74, 0xFD, 0x0B, 0x34, 0xEB, 0xD7, 0x10, 0x6D, 0xF9, 0xCE, 0x5D, 0xD5, 0x61,
        0x29, 0xF5, 0xBE, 0x0D, 0x82, 0x72, 0x45, 0x0F, 0x24, 0xB3, 0x34, 0x1B, 0x99, 0xEA, 0x09,
        0xF3, 0x03,
    ];
    const XOR2: [u8; 0x20] = [
        0x36, 0x09, 0xB0, 0x64, 0x95, 0x0F, 0x90, 0x42, 0x6E, 0x0F, 0x30, 0xF6, 0xE5, 0x08, 0x30,
        0x64, 0x08, 0x04, 0x00, 0x2F, 0x72, 0x09, 0xA0, 0x13, 0xC9, 0x0B, 0xA0, 0x3E, 0xC2, 0x00,
        0x40, 0x2B,
    ];
    if rom.len() < 0x80_0000 {
        return;
    }
    let rom = &mut rom[..0x80_0000];
    swap_bytes_16(rom);

    for (i, b) in rom[..0x10_0000].iter_mut().enumerate() {
        *b ^= XOR1[i & 0x1F];
    }
    for (i, b) in rom[0x10_0000..0x80_0000].iter_mut().enumerate() {
        *b ^= XOR2[i & 0x1F];
    }
    for chunk in rom[0x10_0000..0x80_0000].as_chunks_mut::<4>().0 {
        let mut rom16 = u16::from(chunk[1]) | (u16::from(chunk[2]) << 8);
        rom16 = bitswap(u32::from(rom16), &[15, 14, 13, 12, 10, 11, 8, 9, 6, 7, 4, 5, 3, 2, 1, 0])
            as u16;
        chunk[1] = (rom16 & 0xFF) as u8;
        chunk[2] = (rom16 >> 8) as u8;
    }

    let mut buf = rom.to_vec();
    for i in 0..16usize {
        let ofst = bitswap(i as u32, &[7, 6, 5, 4, 1, 0, 3, 2]) as usize;
        rom[i * 0x1_0000..(i + 1) * 0x1_0000]
            .copy_from_slice(&buf[ofst * 0x1_0000..(ofst + 1) * 0x1_0000]);
    }
    for i in (0x10_0000..0x80_0000).step_by(0x100) {
        let ofst = (i & 0xF0_00FF)
            + ((i & 0x00_0F00) ^ 0x00_0700)
            + ((bitswap(((i & 0x0F_F000) >> 12) as u32, &[5, 4, 7, 6, 1, 0, 3, 2]) as usize) << 12);
        rom[i..i + 0x100].copy_from_slice(&buf[ofst..ofst + 0x100]);
    }

    buf.copy_from_slice(rom);
    rom[0x10_0000..0x20_0000].copy_from_slice(&buf[0x70_0000..0x80_0000]);
    rom[0x20_0000..0x80_0000].copy_from_slice(&buf[0x10_0000..0x70_0000]);

    swap_bytes_16(rom);
}

fn pvc_svc_decrypt_68k(rom: &mut [u8]) {
    const XOR1: [u8; 0x20] = [
        0x3B, 0x6A, 0xF7, 0xB7, 0xE8, 0xA9, 0x20, 0x99, 0x9F, 0x39, 0x34, 0x0C, 0xC3, 0x9A, 0xA5,
        0xC8, 0xB8, 0x18, 0xCE, 0x56, 0x94, 0x44, 0xE3, 0x7A, 0xF7, 0xDD, 0x42, 0xF0, 0x18, 0x60,
        0x92, 0x9F,
    ];
    const XOR2: [u8; 0x20] = [
        0x69, 0x0B, 0x60, 0xD6, 0x4F, 0x01, 0x40, 0x1A, 0x9F, 0x0B, 0xF0, 0x75, 0x58, 0x0E, 0x60,
        0xB4, 0x14, 0x04, 0x20, 0xE4, 0xB9, 0x0D, 0x10, 0x89, 0xEB, 0x07, 0x30, 0x90, 0x50, 0x0E,
        0x20, 0x26,
    ];
    if rom.len() < 0x80_0000 {
        return;
    }
    let rom = &mut rom[..0x80_0000];
    swap_bytes_16(rom);

    for (i, b) in rom[..0x10_0000].iter_mut().enumerate() {
        *b ^= XOR1[i & 0x1F];
    }
    for (i, b) in rom[0x10_0000..0x80_0000].iter_mut().enumerate() {
        *b ^= XOR2[i & 0x1F];
    }
    for chunk in rom[0x10_0000..0x80_0000].as_chunks_mut::<4>().0 {
        let mut rom16 = u16::from(chunk[1]) | (u16::from(chunk[2]) << 8);
        rom16 = bitswap(u32::from(rom16), &[15, 14, 13, 12, 10, 11, 8, 9, 6, 7, 4, 5, 3, 2, 1, 0])
            as u16;
        chunk[1] = (rom16 & 0xFF) as u8;
        chunk[2] = (rom16 >> 8) as u8;
    }

    let mut buf = rom.to_vec();
    for i in 0..16usize {
        let ofst = bitswap(i as u32, &[7, 6, 5, 4, 2, 3, 0, 1]) as usize;
        rom[i * 0x1_0000..(i + 1) * 0x1_0000]
            .copy_from_slice(&buf[ofst * 0x1_0000..(ofst + 1) * 0x1_0000]);
    }
    for i in (0x10_0000..0x80_0000).step_by(0x100) {
        let ofst = (i & 0xF0_00FF)
            + ((i & 0x00_0F00) ^ 0x00_0A00)
            + ((bitswap(((i & 0x0F_F000) >> 12) as u32, &[4, 5, 6, 7, 1, 0, 3, 2]) as usize) << 12);
        rom[i..i + 0x100].copy_from_slice(&buf[ofst..ofst + 0x100]);
    }

    buf.copy_from_slice(rom);
    rom[0x10_0000..0x20_0000].copy_from_slice(&buf[0x70_0000..0x80_0000]);
    rom[0x20_0000..0x80_0000].copy_from_slice(&buf[0x10_0000..0x70_0000]);

    swap_bytes_16(rom);
}

fn pvc_kf2k3pcb_decrypt_68k(rom: &mut [u8]) {
    const XOR2: [u8; 0x20] = [
        0xB4, 0x0F, 0x40, 0x6C, 0x38, 0x07, 0xD0, 0x3F, 0x53, 0x08, 0x80, 0xAA, 0xBE, 0x07, 0xC0,
        0xFA, 0xD0, 0x08, 0x10, 0xD2, 0xF1, 0x03, 0x70, 0x7E, 0x87, 0x0B, 0x40, 0xF6, 0x2A, 0x0A,
        0xE0, 0xF9,
    ];
    if rom.len() < 0x90_0000 {
        return;
    }
    let rom = &mut rom[..0x90_0000];
    swap_bytes_16(rom);

    for i in 0..0x10_0000 {
        rom[0x80_0000 + i] ^= rom[0x10_0002 | i];
    }
    for (i, b) in rom[0x10_0000..0x80_0000].iter_mut().enumerate() {
        *b ^= XOR2[i & 0x1F];
    }
    for chunk in rom[0x10_0000..0x80_0000].as_chunks_mut::<4>().0 {
        let mut rom16 = u16::from(chunk[1]) | (u16::from(chunk[2]) << 8);
        rom16 = bitswap(u32::from(rom16), &[15, 14, 13, 12, 4, 5, 6, 7, 8, 9, 10, 11, 3, 2, 1, 0])
            as u16;
        chunk[1] = (rom16 & 0xFF) as u8;
        chunk[2] = (rom16 >> 8) as u8;
    }

    let mut buf = vec![0u8; 0x90_0000];
    for i in 0..16usize {
        let ofst = bitswap(i as u32, &[7, 6, 5, 4, 1, 0, 3, 2]) as usize;
        buf[i * 0x1_0000..(i + 1) * 0x1_0000]
            .copy_from_slice(&rom[ofst * 0x1_0000..(ofst + 1) * 0x1_0000]);
    }
    for i in (0x10_0000..0x90_0000).step_by(0x100) {
        let ofst = (i & 0xF0_00FF)
            + ((i & 0x00_0F00) ^ 0x00_0300)
            + ((bitswap(((i & 0x0F_F000) >> 12) as u32, &[4, 5, 6, 7, 1, 0, 3, 2]) as usize) << 12);
        buf[i..i + 0x100].copy_from_slice(&rom[ofst..ofst + 0x100]);
    }

    rom[0x00_0000..0x10_0000].copy_from_slice(&buf[0x00_0000..0x10_0000]);
    rom[0x10_0000..0x20_0000].copy_from_slice(&buf[0x80_0000..0x90_0000]);
    rom[0x20_0000..0x90_0000].copy_from_slice(&buf[0x10_0000..0x80_0000]);

    swap_bytes_16(rom);
}

fn pvc_kof2003_decrypt_68k(rom: &mut [u8]) {
    const XOR1: [u8; 0x20] = [
        0x3B, 0x6A, 0xF7, 0xB7, 0xE8, 0xA9, 0x20, 0x99, 0x9F, 0x39, 0x34, 0x0C, 0xC3, 0x9A, 0xA5,
        0xC8, 0xB8, 0x18, 0xCE, 0x56, 0x94, 0x44, 0xE3, 0x7A, 0xF7, 0xDD, 0x42, 0xF0, 0x18, 0x60,
        0x92, 0x9F,
    ];
    const XOR2: [u8; 0x20] = [
        0x2F, 0x02, 0x60, 0xBB, 0x77, 0x01, 0x30, 0x08, 0xD8, 0x01, 0xA0, 0xDF, 0x37, 0x0A, 0xF0,
        0x65, 0x28, 0x03, 0xD0, 0x23, 0xD3, 0x03, 0x70, 0x42, 0xBB, 0x06, 0xF0, 0x28, 0xBA, 0x0F,
        0xF0, 0x7A,
    ];
    if rom.len() < 0x90_0000 {
        return;
    }
    let rom = &mut rom[..0x90_0000];
    swap_bytes_16(rom);

    for i in 0..0x10_0000 {
        rom[0x80_0000 + i] ^= rom[0x10_0002 | i];
    }
    for (i, b) in rom[..0x10_0000].iter_mut().enumerate() {
        *b ^= XOR1[i & 0x1F];
    }
    for (i, b) in rom[0x10_0000..0x80_0000].iter_mut().enumerate() {
        *b ^= XOR2[i & 0x1F];
    }
    for chunk in rom[0x10_0000..0x80_0000].as_chunks_mut::<4>().0 {
        let mut rom16 = u16::from(chunk[1]) | (u16::from(chunk[2]) << 8);
        rom16 = bitswap(u32::from(rom16), &[15, 14, 13, 12, 5, 4, 7, 6, 9, 8, 11, 10, 3, 2, 1, 0])
            as u16;
        chunk[1] = (rom16 & 0xFF) as u8;
        chunk[2] = (rom16 >> 8) as u8;
    }

    let mut buf = vec![0u8; 0x90_0000];
    for i in 0..16usize {
        let ofst = bitswap(i as u32, &[7, 6, 5, 4, 0, 1, 2, 3]) as usize;
        buf[i * 0x1_0000..(i + 1) * 0x1_0000]
            .copy_from_slice(&rom[ofst * 0x1_0000..(ofst + 1) * 0x1_0000]);
    }
    for i in (0x10_0000..0x90_0000).step_by(0x100) {
        let ofst = (i & 0xF0_00FF)
            + ((i & 0x00_0F00) ^ 0x00_0800)
            + ((bitswap(((i & 0x0F_F000) >> 12) as u32, &[4, 5, 6, 7, 1, 0, 3, 2]) as usize) << 12);
        buf[i..i + 0x100].copy_from_slice(&rom[ofst..ofst + 0x100]);
    }

    rom[0x00_0000..0x10_0000].copy_from_slice(&buf[0x00_0000..0x10_0000]);
    rom[0x10_0000..0x20_0000].copy_from_slice(&buf[0x80_0000..0x90_0000]);
    rom[0x20_0000..0x90_0000].copy_from_slice(&buf[0x10_0000..0x80_0000]);

    swap_bytes_16(rom);
}

fn pvc_kof2003h_decrypt_68k(rom: &mut [u8]) {
    const XOR1: [u8; 0x20] = [
        0xC2, 0x4B, 0x74, 0xFD, 0x0B, 0x34, 0xEB, 0xD7, 0x10, 0x6D, 0xF9, 0xCE, 0x5D, 0xD5, 0x61,
        0x29, 0xF5, 0xBE, 0x0D, 0x82, 0x72, 0x45, 0x0F, 0x24, 0xB3, 0x34, 0x1B, 0x99, 0xEA, 0x09,
        0xF3, 0x03,
    ];
    const XOR2: [u8; 0x20] = [
        0x2B, 0x09, 0xD0, 0x7F, 0x51, 0x0B, 0x10, 0x4C, 0x5B, 0x07, 0x70, 0x9D, 0x3E, 0x0B, 0xB0,
        0xB6, 0x54, 0x09, 0xE0, 0xCC, 0x3D, 0x0D, 0x80, 0x99, 0x87, 0x03, 0x90, 0x82, 0xFE, 0x04,
        0x20, 0x18,
    ];
    if rom.len() < 0x90_0000 {
        return;
    }
    let rom = &mut rom[..0x90_0000];
    swap_bytes_16(rom);

    for i in 0..0x10_0000 {
        rom[0x80_0000 + i] ^= rom[0x10_0002 | i];
    }
    for (i, b) in rom[..0x10_0000].iter_mut().enumerate() {
        *b ^= XOR1[i & 0x1F];
    }
    for (i, b) in rom[0x10_0000..0x80_0000].iter_mut().enumerate() {
        *b ^= XOR2[i & 0x1F];
    }
    for chunk in rom[0x10_0000..0x80_0000].as_chunks_mut::<4>().0 {
        let mut rom16 = u16::from(chunk[1]) | (u16::from(chunk[2]) << 8);
        rom16 = bitswap(u32::from(rom16), &[15, 14, 13, 12, 10, 11, 8, 9, 6, 7, 4, 5, 3, 2, 1, 0])
            as u16;
        chunk[1] = (rom16 & 0xFF) as u8;
        chunk[2] = (rom16 >> 8) as u8;
    }

    let mut buf = vec![0u8; 0x90_0000];
    for i in 0..16usize {
        let ofst = bitswap(i as u32, &[7, 6, 5, 4, 1, 0, 3, 2]) as usize;
        buf[i * 0x1_0000..(i + 1) * 0x1_0000]
            .copy_from_slice(&rom[ofst * 0x1_0000..(ofst + 1) * 0x1_0000]);
    }
    for i in (0x10_0000..0x90_0000).step_by(0x100) {
        let ofst = (i & 0xF0_00FF)
            + ((i & 0x00_0F00) ^ 0x00_0400)
            + ((bitswap(((i & 0x0F_F000) >> 12) as u32, &[6, 7, 4, 5, 0, 1, 2, 3]) as usize) << 12);
        buf[i..i + 0x100].copy_from_slice(&rom[ofst..ofst + 0x100]);
    }

    rom[0x00_0000..0x10_0000].copy_from_slice(&buf[0x00_0000..0x10_0000]);
    rom[0x10_0000..0x20_0000].copy_from_slice(&buf[0x80_0000..0x90_0000]);
    rom[0x20_0000..0x90_0000].copy_from_slice(&buf[0x10_0000..0x80_0000]);

    swap_bytes_16(rom);
}

// ============================================================================
// KOF '98 P-ROM Decryption (prot_kof98.cpp) and Super Bubble Pop patch (sbp.cpp)
// ============================================================================

fn kof98_decrypt_68k(cpurom: &mut [u8]) -> [u16; 2] {
    const SEC: [usize; 8] =
        [0x00_0000, 0x10_0000, 0x00_0004, 0x10_0004, 0x10_000A, 0x00_000A, 0x10_000E, 0x00_000E];
    const POS: [usize; 4] = [0x000, 0x004, 0x00A, 0x00E];

    if cpurom.len() < 0x60_0000 {
        return [0, 0];
    }
    let dst = cpurom[..0x20_0000].to_vec();

    for i in (0x800..0x10_0000).step_by(0x200) {
        for j in (0..0x100).step_by(0x10) {
            for k in (0..16).step_by(2) {
                let s = i + j + SEC[k / 2];
                cpurom[i + j + k..i + j + k + 2].copy_from_slice(&dst[s + 0x100..s + 0x102]);
                cpurom[i + j + k + 0x100..i + j + k + 0x102].copy_from_slice(&dst[s..s + 2]);
            }
            if (0x08_0000..0x0C_0000).contains(&i) {
                for &p in &POS {
                    let s = i + j + p;
                    cpurom[s..s + 2].copy_from_slice(&dst[s..s + 2]);
                    cpurom[s + 0x100..s + 0x102].copy_from_slice(&dst[s + 0x100..s + 0x102]);
                }
            } else if i >= 0x0C_0000 {
                for &p in &POS {
                    let s = i + j + p;
                    cpurom[s..s + 2].copy_from_slice(&dst[s + 0x100..s + 0x102]);
                    cpurom[s + 0x100..s + 0x102].copy_from_slice(&dst[s..s + 2]);
                }
            }
        }
        cpurom[i..i + 2].copy_from_slice(&dst[i..i + 2]);
        cpurom[i + 2..i + 4].copy_from_slice(&dst[i + 0x10_0000..i + 0x10_0002]);
        cpurom[i + 0x100..i + 0x102].copy_from_slice(&dst[i + 0x100..i + 0x102]);
        cpurom[i + 0x102..i + 0x104].copy_from_slice(&dst[i + 0x10_0100..i + 0x10_0102]);
    }
    cpurom.copy_within(0x20_0000..0x60_0000, 0x10_0000);

    [read_be16(cpurom, 0x100 / 2), read_be16(cpurom, 0x102 / 2)]
}

fn sbp_patch_68k(cpurom: &mut [u8]) {
    if cpurom.len() < 0x4_0000 {
        return;
    }
    write_be16(cpurom, 0x2_A6F8 / 2, 0x4E71);
    write_be16(cpurom, 0x2_A6FA / 2, 0x4E71);
    write_be16(cpurom, 0x2_A6FC / 2, 0x4E71);
    write_be16(cpurom, 0x3_FF2D / 2, 0x7001);
}

// ============================================================================
// NEO-MVH JAMMA PCB Additional Decryption (neopcb.cpp)
// ============================================================================

fn svcpcb_gfx_decrypt(rom: &mut [u8]) {
    const XORVAL: [u8; 4] = [0x34, 0x21, 0xC4, 0xE9];
    const BITS32: [u8; 32] = [
        0x09, 0x0D, 0x13, 0x00, 0x17, 0x0F, 0x03, 0x05, 0x04, 0x0C, 0x11, 0x1E, 0x12, 0x15, 0x0B,
        0x06, 0x1B, 0x0A, 0x1A, 0x1C, 0x14, 0x02, 0x0E, 0x1D, 0x18, 0x08, 0x01, 0x10, 0x19, 0x1F,
        0x07, 0x16,
    ];
    const BITS24: [u8; 24] = [
        0x17, 0x16, 0x15, 0x04, 0x0B, 0x0E, 0x08, 0x0C, 0x10, 0x00, 0x0A, 0x13, 0x03, 0x06, 0x02,
        0x07, 0x0D, 0x01, 0x11, 0x09, 0x14, 0x0F, 0x12, 0x05,
    ];
    let rom_size = rom.len();
    let mut buf = vec![0u8; rom_size];

    for (i, b) in rom.iter_mut().enumerate() {
        *b ^= XORVAL[i & 3];
    }
    for (src, dst) in rom.as_chunks::<4>().0.iter().zip(buf.as_chunks_mut::<4>().0.iter_mut()) {
        let w = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
        dst.copy_from_slice(&bitswap(w, &BITS32).to_le_bytes());
    }
    for i in 0..(rom_size / 4) {
        let mut ofst = bitswap((i & 0x1F_FFFF) as u32, &BITS24) as usize;
        ofst ^= 0x0C_8923;
        ofst += i & !0x1F_FFFF;
        if ofst * 4 + 4 <= buf.len() {
            rom[i * 4..i * 4 + 4].copy_from_slice(&buf[ofst * 4..ofst * 4 + 4]);
        }
    }
}

fn svcpcb_s1data_decrypt(s1: &mut [u8]) {
    for b in s1.iter_mut() {
        *b = bitswap(u32::from(*b ^ 0xD2), &[4, 0, 7, 2, 5, 1, 6, 3]) as u8;
    }
}

fn kf2k3pcb_gfx_decrypt(rom: &mut [u8]) {
    const XORVAL: [u8; 4] = [0x34, 0x21, 0xC4, 0xE9];
    const BITS32: [u8; 32] = [
        0x09, 0x0D, 0x13, 0x00, 0x17, 0x0F, 0x03, 0x05, 0x04, 0x0C, 0x11, 0x1E, 0x12, 0x15, 0x0B,
        0x06, 0x1B, 0x0A, 0x1A, 0x1C, 0x14, 0x02, 0x0E, 0x1D, 0x18, 0x08, 0x01, 0x10, 0x19, 0x1F,
        0x07, 0x16,
    ];
    const BITS24: [u8; 24] = [
        0x17, 0x15, 0x0A, 0x14, 0x13, 0x16, 0x12, 0x11, 0x10, 0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x09,
        0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x00,
    ];
    let rom_size = rom.len();
    let mut buf = vec![0u8; rom_size];

    for (i, b) in rom.iter_mut().enumerate() {
        *b ^= XORVAL[i & 3];
    }
    for (src, dst) in rom.as_chunks::<4>().0.iter().zip(buf.as_chunks_mut::<4>().0.iter_mut()) {
        let w = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
        dst.copy_from_slice(&bitswap(w, &BITS32).to_le_bytes());
    }
    for i in (0..rom_size).step_by(4) {
        let ofst = (bitswap((i & 0x7F_FFFF) as u32, &BITS24) as usize) + (i & !0x7F_FFFF);
        if ofst + 4 <= rom.len() {
            rom[ofst..ofst + 4].copy_from_slice(&buf[i..i + 4]);
        }
    }
}

fn kf2k3pcb_decrypt_s1data(c_rom: &[u8], s_rom: &mut [u8]) {
    let tx_size = s_rom.len();
    let half = tx_size / 2;
    if c_rom.len() < 0x108_0000 || tx_size < 0x10_0000 {
        return;
    }
    let src1 = &c_rom[c_rom.len() - 0x100_0000 - 0x8_0000..];
    for (i, slot) in s_rom[..half].iter_mut().enumerate() {
        let idx = (i & !0x1F) + ((i & 7) << 2) + ((!i & 8) >> 2) + ((i & 0x10) >> 4);
        *slot = src1[idx];
    }
    let src2 = &c_rom[c_rom.len() - 0x8_0000..];
    for (i, slot) in s_rom[0x8_0000..0x8_0000 + half].iter_mut().enumerate() {
        let idx = (i & !0x1F) + ((i & 7) << 2) + ((!i & 8) >> 2) + ((i & 0x10) >> 4);
        *slot = src2[idx];
    }
    svcpcb_s1data_decrypt(s_rom);
}

// ============================================================================
// Bootleg Cartridge Decryption (prot_misc.cpp, prot_cthd.cpp, prot_kof2k3bl.cpp)
// ============================================================================

fn cx_decrypt(sprrom: &mut [u8]) {
    let buf = sprrom.to_vec();
    let blocks = sprrom.len() / 0x40;
    for i in 0..blocks {
        let src = (i ^ 1) * 0x40;
        if src + 0x40 <= buf.len() {
            sprrom[i * 0x40..(i + 1) * 0x40].copy_from_slice(&buf[src..src + 0x40]);
        }
    }
}

fn sx_decrypt(fixed: &mut [u8], mode: u8) {
    if mode == 1 {
        let buf = fixed.to_vec();
        for i in (0..fixed.len() & !0xF).step_by(0x10) {
            fixed[i..i + 8].copy_from_slice(&buf[i + 8..i + 16]);
            fixed[i + 8..i + 16].copy_from_slice(&buf[i..i + 8]);
        }
    } else if mode == 2 {
        for b in fixed.iter_mut() {
            *b = bitswap(u32::from(*b), &[7, 6, 0, 4, 3, 2, 1, 5]) as u8;
        }
    }
}

fn kof97oro_px_decode(cpurom: &mut [u8]) {
    if cpurom.len() < 0x50_0000 {
        return;
    }
    let words = 0x50_0000 / 2;
    let mut tmp = vec![0u16; words];
    for (i, slot) in tmp.iter_mut().enumerate() {
        *slot = read_be16(cpurom, i ^ 0x7_FFEF);
    }
    for (i, &w) in tmp.iter().enumerate() {
        write_be16(cpurom, i, w);
    }
}

fn kf10thep_px_decrypt(cpurom: &mut [u8]) {
    if cpurom.len() < 0x80_0000 {
        return;
    }
    let mut buf = vec![0u8; 0x10_0000];
    let copies = [
        (0x00_0000, 0x06_0000, 0x2_0000),
        (0x02_0000, 0x10_0000, 0x2_0000),
        (0x04_0000, 0x0E_0000, 0x2_0000),
        (0x06_0000, 0x18_0000, 0x2_0000),
        (0x08_0000, 0x02_0000, 0x2_0000),
        (0x0A_0000, 0x14_0000, 0x2_0000),
        (0x0C_0000, 0x0C_0000, 0x2_0000),
        (0x0E_0000, 0x1A_0000, 0x2_0000),
        (0x00_02E0, 0x04_02E0, 0x006A),
        (0x0F_92BC, 0x04_92BC, 0x0B9E),
    ];
    for &(dst, src, len) in &copies {
        buf[dst..dst + len].copy_from_slice(&cpurom[src..src + len]);
    }
    cpurom[..0x10_0000].copy_from_slice(&buf);

    for i in (0x0F_92BC / 2)..(0x0F_9E58 / 2) {
        let op = read_be16(cpurom, i);
        let hi = read_be16(cpurom, i + 1);
        if (op == 0x4EB9 || op == 0x4EF9) && hi == 0x0000 {
            write_be16(cpurom, i + 1, 0x000F);
        }
    }
    write_be16(cpurom, 0x00342 / 2, 0x000F);
    cpurom.copy_within(0x20_0000..0x80_0000, 0x10_0000);
}

fn kf2k5uni_px_decrypt(cpurom: &mut [u8]) {
    if cpurom.len() < 0x80_0000 {
        return;
    }
    let mut dst = [0u8; 0x80];
    for chunk in cpurom[..0x80_0000].as_chunks_mut::<0x80>().0 {
        for j in (0..0x80).step_by(2) {
            let ofst = bitswap(j as u32, &[0, 3, 4, 5, 6, 1, 2, 7]) as usize;
            dst[j..j + 2].copy_from_slice(&chunk[ofst..ofst + 2]);
        }
        chunk.copy_from_slice(&dst);
    }
    cpurom.copy_within(0x60_0000..0x70_0000, 0x00_0000);
}

fn kf2k5uni_sx_decrypt(srom: &mut [u8]) {
    let limit = srom.len().min(0x2_0000);
    for b in &mut srom[..limit] {
        *b = b.rotate_left(4);
    }
}

fn kf2k5uni_mx_decrypt(mrom: &mut [u8]) {
    let limit = mrom.len().min(0x3_0000);
    for b in &mut mrom[..limit] {
        *b = b.rotate_left(4);
    }
}

fn kof2k4se_decrypt_68k(cpurom: &mut [u8]) {
    const SEC: [usize; 4] = [0x30_0000, 0x20_0000, 0x10_0000, 0x00_0000];
    if cpurom.len() < 0x50_0000 {
        return;
    }
    let src = &mut cpurom[0x10_0000..0x50_0000];
    let dst = src.to_vec();
    for (i, &off) in SEC.iter().enumerate() {
        src[i * 0x10_0000..(i + 1) * 0x10_0000].copy_from_slice(&dst[off..off + 0x10_0000]);
    }
}

fn lans2004_vx_decrypt(ymrom: &mut [u8]) {
    let limit = ymrom.len().min(0xA0_0000);
    for b in &mut ymrom[..limit] {
        *b = bitswap(u32::from(*b), &[0, 1, 5, 4, 3, 2, 6, 7]) as u8;
    }
}

fn lans2004_decrypt_68k(cpurom: &mut [u8]) {
    const SEC: [usize; 8] = [0x3, 0x8, 0x7, 0xC, 0x1, 0xA, 0x6, 0xD];
    if cpurom.len() < 0x60_0000 {
        return;
    }
    let mut dst = vec![0u8; 0x60_0000];
    for (i, &s) in SEC.iter().enumerate() {
        dst[i * 0x2_0000..(i + 1) * 0x2_0000]
            .copy_from_slice(&cpurom[s * 0x2_0000..(s + 1) * 0x2_0000]);
    }
    dst[0x0B_BB00..0x0B_BB00 + 0x1710].copy_from_slice(&cpurom[0x04_5B00..0x04_5B00 + 0x1710]);
    dst[0x02_FFF0..0x03_0000].copy_from_slice(&cpurom[0x1A_92BE..0x1A_92BE + 0x10]);
    dst[0x10_0000..0x50_0000].copy_from_slice(&cpurom[0x20_0000..0x60_0000]);
    cpurom[..0x60_0000].copy_from_slice(&dst);

    for i in (0x0B_BB00 / 2)..(0x0B_E000 / 2) {
        let op = read_be16(cpurom, i) & 0xFFBF;
        if (op == 0x4EB9 || op == 0x43B9) && read_be16(cpurom, i + 1) == 0 {
            write_be16(cpurom, i + 1, 0x000B);
            let lo = read_be16(cpurom, i + 2).wrapping_add(0x6000);
            write_be16(cpurom, i + 2, lo);
        }
    }
    write_be16(cpurom, 0x2_D15C / 2, 0x000B);
    write_be16(cpurom, 0x2_D15E / 2, 0xBB00);
    write_be16(cpurom, 0x2_D1E4 / 2, 0x6002);
    write_be16(cpurom, 0x2_EA7E / 2, 0x6002);
    write_be16(cpurom, 0xB_BCD0 / 2, 0x6002);
    write_be16(cpurom, 0xB_BDF2 / 2, 0x6002);
    write_be16(cpurom, 0xB_BE42 / 2, 0x6002);
}

fn samsho5b_px_decrypt(cpurom: &mut [u8]) {
    if cpurom.len() < 0x80_0000 {
        return;
    }
    let mut buf = cpurom.to_vec();
    let words = cpurom.len() / 2;
    for i in 0..words {
        let mut ofst = bitswap((i & 0xFF) as u32, &[7, 6, 5, 4, 3, 0, 1, 2]) as usize;
        ofst += i & !0xFF;
        ofst ^= 0x06_0005;
        if ofst < words {
            cpurom[i * 2..i * 2 + 2].copy_from_slice(&buf[ofst * 2..ofst * 2 + 2]);
        }
    }
    buf.copy_from_slice(cpurom);
    cpurom[0x00_0000..0x10_0000].copy_from_slice(&buf[0x70_0000..0x80_0000]);
    cpurom[0x10_0000..0x80_0000].copy_from_slice(&buf[0x00_0000..0x70_0000]);
}

fn samsho5b_vx_decrypt(ymrom: &mut [u8]) {
    for b in ymrom.iter_mut() {
        *b = bitswap(u32::from(*b), &[0, 1, 5, 4, 3, 2, 6, 7]) as u8;
    }
}

fn mslug5b_vx_decrypt(ymrom: &mut [u8]) {
    for b in ymrom.iter_mut().skip(1).step_by(2) {
        *b = bitswap(u32::from(*b), &[3, 2, 4, 1, 5, 0, 6, 7]) as u8;
    }
}

fn mslug5b_cx_decrypt(sprrom: &mut [u8]) {
    if sprrom.len() < 128 * 0x8_0000 {
        return;
    }
    let buf = sprrom.to_vec();
    for i in (1..128).step_by(4) {
        sprrom[i * 0x8_0000..(i + 1) * 0x8_0000]
            .copy_from_slice(&buf[(i + 1) * 0x8_0000..(i + 2) * 0x8_0000]);
        sprrom[(i + 1) * 0x8_0000..(i + 2) * 0x8_0000]
            .copy_from_slice(&buf[i * 0x8_0000..(i + 1) * 0x8_0000]);
    }
}

fn kog_px_decrypt(cpurom: &mut [u8]) {
    const SEC: [usize; 8] = [0x3, 0x8, 0x7, 0xC, 0x1, 0xA, 0x6, 0xD];
    if cpurom.len() < 0x60_0000 {
        return;
    }
    let mut dst = vec![0u8; 0x60_0000];
    for (i, &s) in SEC.iter().enumerate() {
        dst[i * 0x2_0000..(i + 1) * 0x2_0000]
            .copy_from_slice(&cpurom[s * 0x2_0000..(s + 1) * 0x2_0000]);
    }
    dst[0x00_07A6..0x00_07AC].copy_from_slice(&cpurom[0x04_07A6..0x04_07AC]);
    dst[0x00_07C6..0x00_07CC].copy_from_slice(&cpurom[0x04_07C6..0x04_07CC]);
    dst[0x00_07E6..0x00_07EC].copy_from_slice(&cpurom[0x04_07E6..0x04_07EC]);
    dst[0x09_0000..0x09_4000].copy_from_slice(&cpurom[0x04_0000..0x04_4000]);
    dst[0x10_0000..0x50_0000].copy_from_slice(&cpurom[0x20_0000..0x60_0000]);
    cpurom[..0x60_0000].copy_from_slice(&dst);

    for i in (0x09_0000 / 2)..(0x09_4000 / 2) {
        let w = read_be16(cpurom, i);
        if ((w & 0xFFBF) == 0x4EB9 || w == 0x43F9) && read_be16(cpurom, i + 1) == 0 {
            write_be16(cpurom, i + 1, 0x0009);
        }
        if read_be16(cpurom, i) == 0x4EB8 {
            write_be16(cpurom, i, 0x6100);
        }
    }
    const PATCHES: [(usize, u16); 29] = [
        (0x007A8, 0x0009),
        (0x007C8, 0x0009),
        (0x007E8, 0x0009),
        (0x93408, 0xF168),
        (0x9340C, 0xFB7A),
        (0x924AC, 0x0009),
        (0x9251C, 0x0009),
        (0x93966, 0xFFDA),
        (0x93974, 0xFFCC),
        (0x93982, 0xFFBE),
        (0x93990, 0xFFB0),
        (0x9399E, 0xFFA2),
        (0x939AC, 0xFF94),
        (0x939BA, 0xFF86),
        (0x939C8, 0xFF78),
        (0x939D4, 0xFA5C),
        (0x939E0, 0xFA50),
        (0x939EC, 0xFA44),
        (0x939F8, 0xFA38),
        (0x93A04, 0xFA2C),
        (0x93A10, 0xFA20),
        (0x93A1C, 0xFA14),
        (0x93A28, 0xFA08),
        (0x93A34, 0xF9FC),
        (0x93A40, 0xF9F0),
        (0x93A4C, 0xFD14),
        (0x93A58, 0xFD08),
        (0x93A66, 0xF9CA),
        (0x93A72, 0xF9BE),
    ];
    for &(addr, val) in &PATCHES {
        write_be16(cpurom, addr / 2, val);
    }
}

fn svcboot_px_decrypt(cpurom: &mut [u8]) {
    const SEC: [usize; 8] = [0x06, 0x07, 0x01, 0x02, 0x03, 0x04, 0x05, 0x00];
    let size = cpurom.len();
    if size < 0x80_0000 {
        return;
    }
    let mut dst = vec![0u8; size];
    for (i, &s) in SEC.iter().enumerate() {
        dst[i * 0x10_0000..(i + 1) * 0x10_0000]
            .copy_from_slice(&cpurom[s * 0x10_0000..(s + 1) * 0x10_0000]);
    }
    for i in 0..(size / 2) {
        let ofst = (bitswap((i & 0xFF) as u32, &[7, 6, 1, 0, 3, 2, 5, 4]) as usize) + (i & !0xFF);
        cpurom[i * 2..i * 2 + 2].copy_from_slice(&dst[ofst * 2..ofst * 2 + 2]);
    }
}

fn svcboot_cx_decrypt(sprrom: &mut [u8]) {
    const IDX_TBL: [usize; 16] = [0, 1, 0, 1, 2, 3, 2, 3, 3, 4, 3, 4, 4, 5, 4, 5];
    const BITSWAP4_TBL: [[u8; 4]; 6] =
        [[3, 0, 1, 2], [2, 3, 0, 1], [1, 2, 3, 0], [0, 1, 2, 3], [3, 2, 1, 0], [3, 0, 2, 1]];
    let dst = sprrom.to_vec();
    let tiles = sprrom.len() / 0x80;
    for i in 0..tiles {
        let idx = IDX_TBL[(i & 0xF00) >> 8];
        let b = BITSWAP4_TBL[idx];
        let ofst = (bitswap((i & 0xFF) as u32, &[7, 6, 5, 4, b[3], b[2], b[1], b[0]]) as usize)
            + (i & !0xFF);
        if ofst < tiles {
            sprrom[i * 0x80..(i + 1) * 0x80].copy_from_slice(&dst[ofst * 0x80..(ofst + 1) * 0x80]);
        }
    }
}

fn svcplus_px_decrypt(cpurom: &mut [u8]) {
    const SEC: [usize; 6] = [0, 3, 2, 5, 4, 1];
    const BITS: [u8; 24] = [
        0x17, 0x16, 0x15, 0x14, 0x13, 0x00, 0x01, 0x02, 0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x0A, 0x09,
        0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x10, 0x11, 0x12,
    ];
    let size = cpurom.len();
    if size < 0x60_0000 {
        return;
    }
    let mut dst = cpurom.to_vec();
    let words = size / 2;
    for i in 0..words {
        let ofst = ((bitswap((i & 0xF_FFFF) as u32, &BITS) as usize) ^ 0x0F_0007) + (i & !0xF_FFFF);
        if ofst < words {
            cpurom[i * 2..i * 2 + 2].copy_from_slice(&dst[ofst * 2..ofst * 2 + 2]);
        }
    }
    dst.copy_from_slice(cpurom);
    for (i, &s) in SEC.iter().enumerate() {
        cpurom[i * 0x10_0000..(i + 1) * 0x10_0000]
            .copy_from_slice(&dst[s * 0x10_0000..(s + 1) * 0x10_0000]);
    }
}

fn svcplus_px_hack(cpurom: &mut [u8]) {
    if cpurom.len() >= 0x10_0000 {
        write_be16(cpurom, 0x0F_8016 / 2, 0x33C1);
    }
}

fn svcplusa_px_decrypt(cpurom: &mut [u8]) {
    const SEC: [usize; 6] = [1, 2, 3, 4, 5, 0];
    if cpurom.len() < 0x60_0000 {
        return;
    }
    let dst = cpurom.to_vec();
    for (i, &s) in SEC.iter().enumerate() {
        cpurom[i * 0x10_0000..(i + 1) * 0x10_0000]
            .copy_from_slice(&dst[s * 0x10_0000..(s + 1) * 0x10_0000]);
    }
}

fn svcsplus_px_decrypt(cpurom: &mut [u8]) {
    const SEC: [usize; 8] = [6, 7, 1, 2, 3, 4, 5, 0];
    const BITS: [u8; 16] = [
        0x0F, 0x00, 0x08, 0x09, 0x0B, 0x0A, 0x0C, 0x0D, 0x04, 0x03, 0x01, 0x07, 0x06, 0x02, 0x05,
        0x0E,
    ];
    let size = cpurom.len();
    if size < 0x80_0000 {
        return;
    }
    let dst = cpurom.to_vec();
    let words = size / 2;
    for i in 0..words {
        let mut ofst = bitswap((i & 0x7FFF) as u32, &BITS) as usize;
        ofst += i & 0x7_8000;
        ofst += SEC[(i & 0xF8_0000) >> 19] << 19;
        if ofst < words {
            cpurom[i * 2..i * 2 + 2].copy_from_slice(&dst[ofst * 2..ofst * 2 + 2]);
        }
    }
}

fn svcsplus_px_hack(cpurom: &mut [u8]) {
    if cpurom.len() < 0x1_0000 {
        return;
    }
    write_be16(cpurom, 0x9E90 / 2, 0x000F);
    write_be16(cpurom, 0x9E92 / 2, 0xC9C0);
    write_be16(cpurom, 0xA10C / 2, 0x4EB9);
    write_be16(cpurom, 0xA10E / 2, 0x000E);
    write_be16(cpurom, 0xA110 / 2, 0x9750);
}

fn kof2002b_gfx_decrypt(src: &mut [u8], size: usize) {
    const T: [[u8; 6]; 8] = [
        [0, 8, 7, 6, 2, 1],
        [1, 0, 8, 7, 6, 2],
        [2, 1, 0, 8, 7, 6],
        [6, 2, 1, 0, 8, 7],
        [7, 6, 2, 1, 0, 8],
        [0, 1, 2, 6, 7, 8],
        [2, 1, 0, 6, 7, 8],
        [8, 0, 7, 6, 2, 1],
    ];
    let limit = src.len().min(size);
    let mut dst = vec![0u8; 0x1_0000];
    for chunk in src[..limit].as_chunks_mut::<0x1_0000>().0 {
        dst.copy_from_slice(chunk);
        for j in 0..0x200usize {
            let n = (j & 0x38) >> 3;
            let row = T[n];
            let ofst = bitswap(
                j as u32,
                &[
                    15, 14, 13, 12, 11, 10, 9, row[0], row[1], row[2], 5, 4, 3, row[3], row[4],
                    row[5],
                ],
            ) as usize;
            chunk[ofst * 128..(ofst + 1) * 128].copy_from_slice(&dst[j * 128..(j + 1) * 128]);
        }
    }
}

fn kf2k2mp_decrypt(cpurom: &mut [u8]) {
    if cpurom.len() < 0x80_0000 {
        return;
    }
    cpurom.copy_within(0x30_0000..0x80_0000, 0x00_0000);
    let mut dst = [0u8; 0x80];
    for chunk in cpurom[..0x80_0000].as_chunks_mut::<0x80>().0 {
        for j in 0..(0x80 / 2) {
            let ofst = bitswap(j as u32, &[6, 7, 2, 3, 4, 5, 0, 1]) as usize;
            dst[j * 2..j * 2 + 2].copy_from_slice(&chunk[ofst * 2..ofst * 2 + 2]);
        }
        chunk.copy_from_slice(&dst);
    }
}

fn kf2k2mp2_px_decrypt(cpurom: &mut [u8]) {
    if cpurom.len() < 0x60_0000 {
        return;
    }
    let mut dst = vec![0u8; 0x60_0000];
    dst[0x00_0000..0x04_0000].copy_from_slice(&cpurom[0x1C_0000..0x20_0000]);
    dst[0x04_0000..0x0C_0000].copy_from_slice(&cpurom[0x14_0000..0x1C_0000]);
    dst[0x0C_0000..0x10_0000].copy_from_slice(&cpurom[0x10_0000..0x14_0000]);
    dst[0x10_0000..0x50_0000].copy_from_slice(&cpurom[0x20_0000..0x60_0000]);
    cpurom[..0x60_0000].copy_from_slice(&dst);
}

fn kof10th_decrypt(cpurom: &mut [u8]) {
    const BITS: [u8; 24] =
        [23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 2, 9, 8, 7, 1, 5, 4, 3, 10, 6, 0];
    if cpurom.len() < 0x90_0000 {
        return;
    }
    let mut dst = vec![0u8; 0x90_0000];
    dst[0x00_0000..0x10_0000].copy_from_slice(&cpurom[0x70_0000..0x80_0000]);
    dst[0x10_0000..0x90_0000].copy_from_slice(&cpurom[0x00_0000..0x80_0000]);
    for (i, &b) in dst.iter().enumerate() {
        let j = bitswap(i as u32, &BITS) as usize;
        cpurom[j] = b;
    }
    write_be16(cpurom, 0x0124 / 2, 0x000D);
    write_be16(cpurom, 0x0126 / 2, 0xF7A8);
    write_be16(cpurom, 0x8BF4 / 2, 0x4EF9);
    write_be16(cpurom, 0x8BF6 / 2, 0x000D);
    write_be16(cpurom, 0x8BF8 / 2, 0xF980);
}

fn cthd_fix_do(
    sprrom: &mut [u8],
    start: usize,
    end: usize,
    bit3: u32,
    bit2: u32,
    bit1: u32,
    bit0: u32,
) {
    const TILESIZE: usize = 128;
    let mut tmp = vec![0u8; 16 * TILESIZE];
    let mut pos = start * TILESIZE;
    let groups = (end - start) / 16;
    for _ in 0..groups {
        if pos + 16 * TILESIZE > sprrom.len() {
            break;
        }
        for j in 0..16usize {
            let offset = ((j & 1) << bit0)
                + (((j >> 1) & 1) << bit1)
                + (((j >> 2) & 1) << bit2)
                + (((j >> 3) & 1) << bit3);
            tmp[j * TILESIZE..(j + 1) * TILESIZE]
                .copy_from_slice(&sprrom[pos + offset * TILESIZE..pos + (offset + 1) * TILESIZE]);
        }
        sprrom[pos..pos + 16 * TILESIZE].copy_from_slice(&tmp);
        pos += 16 * TILESIZE;
    }
}

fn cthd_gfx_address_fix(sprrom: &mut [u8], start: usize, end: usize) {
    cthd_fix_do(sprrom, start, end, 0, 3, 2, 1);
    cthd_fix_do(sprrom, start + 512, end + 512, 1, 0, 3, 2);
    cthd_fix_do(sprrom, start + 512 * 2, end + 512 * 2, 2, 1, 0, 3);
    cthd_fix_do(sprrom, start + 512 * 5, end + 512 * 5, 0, 1, 2, 3);
    cthd_fix_do(sprrom, start + 512 * 6, end + 512 * 6, 0, 1, 2, 3);
    cthd_fix_do(sprrom, start + 512 * 7, end + 512 * 7, 0, 2, 3, 1);
}

fn cthd2003_c(sprrom: &mut [u8]) {
    for &(start, end) in &[(0, 192), (200, 392), (400, 592), (600, 792), (800, 992), (1000, 1016)] {
        let mut i = start;
        while i <= end {
            cthd_gfx_address_fix(sprrom, i * 512, i * 512 + 512);
            i += 8;
        }
    }
}

fn cthd_swap_128k(buf: &mut [u8]) {
    const CHUNK: usize = 8 * 32 * 128; // 0x8000
    if buf.len() < CHUNK * 4 {
        return;
    }
    let (_, rest) = buf.split_at_mut(CHUNK);
    let (a, b) = rest.split_at_mut(CHUNK);
    a.swap_with_slice(&mut b[..CHUNK]);
}

fn decrypt_cthd2003(sprrom: &mut [u8], audiorom: &mut [u8], fixedrom: &mut [u8]) {
    cthd_swap_128k(fixedrom);
    cthd_swap_128k(audiorom);
    cthd2003_c(sprrom);
}

fn ct2k3sp_sx_decrypt(fixedrom: &mut [u8]) {
    const BITS: [u8; 24] =
        [23, 22, 21, 20, 19, 18, 17, 3, 0, 1, 4, 2, 13, 14, 16, 15, 5, 6, 11, 10, 9, 8, 7, 12];
    let rom_size = fixedrom.len();
    let mut buf = fixedrom.to_vec();
    for (i, slot) in fixedrom.iter_mut().enumerate() {
        let ofst = (bitswap((i & 0x1_FFFF) as u32, &BITS) as usize) + ((i >> 17) << 17);
        if ofst < buf.len() {
            *slot = buf[ofst];
        }
    }
    if rom_size >= 0x3_8000 {
        buf.copy_from_slice(fixedrom);
        fixedrom[0x0_8000..0x1_0000].copy_from_slice(&buf[0x1_0000..0x1_8000]);
        fixedrom[0x1_0000..0x1_8000].copy_from_slice(&buf[0x0_8000..0x1_0000]);
        fixedrom[0x2_8000..0x3_0000].copy_from_slice(&buf[0x3_0000..0x3_8000]);
        fixedrom[0x3_0000..0x3_8000].copy_from_slice(&buf[0x2_8000..0x3_0000]);
    }
}

fn decrypt_ct2k3sp(sprrom: &mut [u8], audiorom: &mut [u8], fixedrom: &mut [u8]) {
    cthd_swap_128k(audiorom);
    ct2k3sp_sx_decrypt(fixedrom);
    cthd2003_c(sprrom);
}

fn decrypt_ct2k3sa(sprrom: &mut [u8], audiorom: &mut [u8]) {
    cthd_swap_128k(audiorom);
    cthd2003_c(sprrom);
}

fn patch_cthd2003(cpurom: &mut [u8]) {
    if cpurom.len() < 0x20_0000 {
        return;
    }
    write_be16(cpurom, 0xF_415A / 2, 0x4EF9);
    write_be16(cpurom, 0xF_415C / 2, 0x000F);
    write_be16(cpurom, 0xF_415E / 2, 0x4CF2);
    for i in (0x1A_E290 / 2)..(0x1A_E8D0 / 2) {
        write_be16(cpurom, i, 0x0000);
    }
    for i in ((0x1F_8EF0 / 2)..(0x1F_A1F0 / 2)).step_by(2) {
        let w0 = read_be16(cpurom, i).wrapping_sub(0x7000);
        let w1 = read_be16(cpurom, i + 1).wrapping_sub(0x0010);
        write_be16(cpurom, i, w0);
        write_be16(cpurom, i + 1, w1);
    }
    for i in (0xA_C500 / 2)..(0xA_C520 / 2) {
        write_be16(cpurom, i, 0xFFFF);
    }
    write_be16(cpurom, 0x9_91D0 / 2, 0xDD03);
    write_be16(cpurom, 0x9_9306 / 2, 0xDD03);
    write_be16(cpurom, 0x9_9354 / 2, 0xDD03);
    write_be16(cpurom, 0x9_943E / 2, 0xDD03);
}

fn matrimbl_decrypt(sprrom: &mut [u8], audiorom: &mut [u8]) {
    if audiorom.len() >= 0x2_0000 {
        let buf = audiorom[..0x2_0000].to_vec();
        for (i, &b) in buf.iter().enumerate() {
            let matrim_z80 =
                |x: usize| x ^ ((bitswap((x & 3) as u32, &[4, 3, 1, 2, 0, 7, 6, 5]) as usize) << 8);
            let j = if (i & 0x1_0000) != 0 {
                if (i & 0x800) != 0 { matrim_z80(i) ^ 0x1_0000 } else { matrim_z80(i ^ 1) }
            } else if (i & 0x800) != 0 {
                matrim_z80(i ^ 1) ^ 0x1_0000
            } else {
                matrim_z80(i)
            };
            audiorom[j] = b;
        }
    }
    cthd2003_c(sprrom);
}

fn kf2k3pl_px_decrypt(cpurom: &mut [u8]) -> u16 {
    const BITS: [u8; 24] =
        [23, 22, 21, 20, 19, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    if cpurom.len() < 0x70_0000 {
        return 0;
    }
    let words_per_mb = 0x10_0000 / 2;
    let mut tmp = vec![0u16; words_per_mb];
    for base in (0..0x70_0000 / 2).step_by(words_per_mb) {
        for (j, slot) in tmp.iter_mut().enumerate() {
            *slot = read_be16(cpurom, base + j);
        }
        for j in 0..words_per_mb {
            let src = bitswap(j as u32, &BITS) as usize;
            write_be16(cpurom, base + j, tmp[src]);
        }
    }
    write_be16(cpurom, 0x0F_38AC / 2, 0x4E75);
    read_be16(cpurom, 0x05_8196 / 2)
}

fn kf2k3upl_px_decrypt(cpurom: &mut [u8]) -> u16 {
    if cpurom.len() < 0x80_0000 {
        return 0;
    }
    let top = cpurom[0x70_0000..0x80_0000].to_vec();
    cpurom.copy_within(0x00_0000..0x60_0000, 0x10_0000);
    cpurom[0x00_0000..0x10_0000].copy_from_slice(&top);

    let buf = cpurom[0x0D_0610..0x0D_0610 + 0x2000].to_vec();
    for i in 0..(0x2000 / 2) {
        let ofst = (i & 0xFF00) + (bitswap((i & 0xFF) as u32, &[7, 6, 0, 4, 3, 2, 1, 5]) as usize);
        cpurom[0x0F_E000 + i * 2..0x0F_E000 + i * 2 + 2]
            .copy_from_slice(&buf[ofst * 2..ofst * 2 + 2]);
    }
    read_be16(cpurom, 0x05_8196 / 2)
}
