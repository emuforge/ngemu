//! SNK Neo Geo MVS cartridge ROM decryption, runtime protection devices, and
//! ROM set manifest.
//!
//! Ported from audited `BSD-3-Clause` MAME `mame0289` sources (see `LICENSE`
//! and `ATTRIBUTION.md`). Isolated in its own `BSD-3-Clause` crate so the rest
//! of `ngemu` remains `MPL-2.0` from public documentation and tests.

#![forbid(unsafe_code)]
#![allow(missing_docs)]

mod cmc;
mod crypto;
mod loader;
mod manifest;
mod prot;
mod rom_types;

pub use crypto::DecryptSideData;
pub use loader::{LoadedCart, match_and_load_zip};
pub use manifest::{
    BootVariant, CartScheme, Kof2k2Variant, NeoGeoMeta, Pcm2Variant, PostLoadOp, PvcVariant,
    ROM_SETS, SmaVariant, meta_for,
};
pub use prot::{Alpha8921, CartProt, sma_bank_base};
pub use rom_types::{Orientation, RomEntry, RomFlags, RomRegionDesc, RomSetDesc, ScreenSpec};

/// Returns the number of parent and clone Neo Geo MVS ROM sets in the manifest.
#[must_use]
pub const fn catalog_len() -> usize {
    ROM_SETS.len()
}
