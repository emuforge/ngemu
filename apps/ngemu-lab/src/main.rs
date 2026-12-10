//! The ngemu compatibility lab: forge's lab of stepped consoles for SNK Neo Geo
//! (MVS, AES, and Neo Geo CD / CDZ).
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use forge_disc::Disc;
use forge_sweep::serde_json::json;
use forge_sweep::{Buttons, Lab, Machine, NotStarted, Notes, Picture};
use ngemu_core::{
    Cartridge, CdHardware, Console as NeoGeo, FRAME_RATE, Pad, Region, SCREEN_HEIGHT, SCREEN_WIDTH,
    Settings, SystemMode,
};

static LAB: Lab = Lab {
    emulator: "ngemu",
    system: "neogeo",
    commit: env!("LAB_COMMIT"),
    games: include_str!("../games.tsv"),
    kinds: &["neo", "cue", "chd", "zip"],
    identify,
    start,
};

fn is_disc_path(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ext == "cue" || ext == "chd" || Disc::is_in_zip(path)
}

fn region_from_name(name: &str) -> Region {
    let lower = name.to_ascii_lowercase();
    if lower.contains("(japan)") || lower.contains("(jp)") || lower.contains("(j)") {
        Region::Japan
    } else if lower.contains("(europe)") || lower.contains("(eu)") || lower.contains("(e)") {
        Region::Europe
    } else {
        Region::Usa
    }
}

fn identify(path: &Path) -> Result<String, String> {
    if is_disc_path(path) {
        let disc = Disc::open_start(path)?;
        let cd = CdHardware::new(disc)?;
        return Ok(cd.title_id);
    }
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let cart = Cartridge::from_bytes(&bytes)?;
    Ok(cart.title_id)
}

fn start(path: &Path) -> Result<Box<dyn Machine>, NotStarted> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let settings =
        Settings { system: SystemMode::Mvs, region: region_from_name(name), ..Settings::default() };
    let mut console = NeoGeo::new();
    console.set_settings(settings);
    if is_disc_path(path) {
        let disc = Disc::open(path).map_err(|_| NotStarted::File)?;
        console.load_cd(disc).map_err(NotStarted::Game)?;
    } else {
        let bytes = fs::read(path).map_err(|_| NotStarted::File)?;
        console.load_cartridge(&bytes).map_err(NotStarted::Game)?;
    }
    Ok(Box::new(Console { console }))
}

struct Console {
    console: NeoGeo,
}

fn held(buttons: Buttons) -> Pad {
    let Buttons { start, yes, no, right, left, up, down } = buttons;
    let mut bits = 0u16;
    if start {
        bits |= Pad::START;
    }
    if yes {
        bits |= Pad::A;
    }
    if no {
        bits |= Pad::B;
    }
    if up {
        bits |= Pad::UP;
    }
    if down {
        bits |= Pad::DOWN;
    }
    if left {
        bits |= Pad::LEFT;
    }
    if right {
        bits |= Pad::RIGHT;
    }
    Pad(bits)
}

impl Machine for Console {
    fn rate(&self) -> f64 {
        FRAME_RATE
    }

    fn run_frame(&mut self, buttons: Buttons) -> Result<(), String> {
        let mut p1 = held(buttons);
        // On MVS arcade boards, inserting a coin alongside Start lets unattended
        // sweep runs enter gameplay past the credit screen.
        if self.console.is_mvs() && buttons.start {
            p1.0 |= Pad::COIN;
        }
        self.console.step_frame_opts([p1, Pad::default()], true, false);
        Ok(())
    }

    fn picture(&self) -> Picture {
        Picture { width: SCREEN_WIDTH, height: SCREEN_HEIGHT, rgb: self.console.picture_rgb() }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn notes(&self) -> Option<Notes> {
        let what = json!({
            "system": self.console.system_summary(),
            "media": self.console.media_kind(),
        });
        Some(Notes { look: false, what })
    }
}

fn main() -> ExitCode {
    forge_sweep::main(&LAB)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_list_is_valid() {
        forge_sweep::games::check(LAB.games).unwrap();
    }

    #[test]
    fn each_lab_button_maps_to_a_distinct_pad_bit() {
        let press = |f: fn(&mut Buttons)| {
            let mut b = Buttons::default();
            f(&mut b);
            held(b).0
        };
        let all = [
            press(|b| b.start = true),
            press(|b| b.yes = true),
            press(|b| b.no = true),
            press(|b| b.up = true),
            press(|b| b.down = true),
            press(|b| b.left = true),
            press(|b| b.right = true),
        ];
        let mut mask = 0u16;
        for bits in all {
            assert_eq!(bits.count_ones(), 1);
            assert_eq!(mask & bits, 0);
            mask |= bits;
        }
        assert_eq!(mask.count_ones(), 7);
    }
}
