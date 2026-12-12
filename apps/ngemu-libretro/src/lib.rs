//! ngemu as a dual-export core library: `forge-libretro` (`retro_*`) and `forge-c` (`emuforge_*`).

use std::fs;
use std::path::Path;

use forge_c::{Assets, Identity};
use forge_disc::Disc;
use ngemu_core::{Cartridge, CdHardware};

fn is_disc_path(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ext == "cue" || ext == "chd" || Disc::is_in_zip(path)
}

fn identify(path: &Path) -> Result<Identity, String> {
    if is_disc_path(path) {
        let disc = Disc::open_start(path)?;
        let cd = CdHardware::new(disc)?;
        return Ok(Identity { id: cd.title_id, ..Identity::default() });
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let cart = Cartridge::from_bytes(&bytes)?;
    Ok(Identity {
        id: cart.title_id,
        serial: Some(format!("NGH-{:04X}", cart.ngh_id)),
        ..Identity::default()
    })
}

const ASSETS: Assets = Assets {
    system_id: "neogeo",
    system_name: "Neo Geo AES / MVS / CD",
    controller_svg: Some(include_str!("../../../assets/controller/ngemu-controller.svg")),
    controller_layout: Some(include_str!("../../../assets/controller/ngemu-layout.toml")),
    icon_png: Some(include_bytes!("../../../packaging/linux/ngemu.png")),
    license: "MPL-2.0",
    repository: "emuforge/ngemu",
    identify: Some(identify),
};

forge_libretro::export!(ngemu::CORE);
forge_c::export!(ngemu::CORE, ASSETS);
