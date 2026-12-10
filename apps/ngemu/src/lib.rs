//! ngemu's standalone mode. The app is forge's: this describes the SNK Neo Geo
//! (MVS, AES, and Neo Geo CD / CDZ) and joins the core to it.
#![deny(unsafe_code)]

use std::fs;
use std::path::Path;

use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
use forge_disc::Disc;
use ngemu_core::{
    AUDIO_SAMPLE_RATE, CdSpeed, Console as NeoGeo, FRAME_RATE, Pad, Region, SCREEN_HEIGHT,
    SCREEN_WIDTH, Settings, SystemMode,
};

const fn btn(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// Standard SNK Neo Geo 4-button arcade / AES / CD layout plus MVS Coin and Service.
static BUTTONS: [Button; 12] = [
    btn("up", "up"),
    btn("down", "down"),
    btn("left", "left"),
    btn("right", "right"),
    btn("A", "south"),
    btn("B", "east"),
    btn("C", "west"),
    btn("D", "north"),
    btn("start", "start"),
    btn("select", "select"),
    btn("coin", "l1"),
    btn("service", "r1"),
];

const BUTTON_BITS: [u16; 12] = [
    Pad::UP,
    Pad::DOWN,
    Pad::LEFT,
    Pad::RIGHT,
    Pad::A,
    Pad::B,
    Pad::C,
    Pad::D,
    Pad::START,
    Pad::SELECT,
    Pad::COIN,
    Pad::SERVICE,
];

const SETTING_SYSTEM: usize = 0;
const SETTING_REGION: usize = 1;
const SETTING_CD_SPEED: usize = 2;

static SETTINGS: [Setting; 3] = [
    Setting {
        name: "system",
        label: "System",
        values: Values::Choice(&["MVS (Arcade)", "AES (Home Console)"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
    },
    Setting {
        name: "region",
        label: "Region",
        values: Values::Choice(&["Auto", "Japan", "USA", "Europe"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
    },
    Setting {
        name: "cd_speed",
        label: "CD Speed",
        values: Values::Choice(&["Fast", "CDZ (2x)", "CD (1x)"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
    },
];

/// What forge-app runs.
pub static EMULATOR: Emulator = Emulator {
    name: "ngemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["neo", "cue", "chd", "zip"],
    buttons: &BUTTONS,
    own_screen: false,
    settings: &SETTINGS,
    help: "\
Gamepad: D-pad or left stick, A (bottom), B (right), C (left), D (top)
MVS / AES / CD: Start, Select, L1 (Coin on MVS), R1 (Service)",
    load: |game, start| Ok(Box::new(Game::load_cart(game, start, None)?)),
};

fn region_from_name(name: &str) -> Option<Region> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("(japan)") || lower.contains("(jp)") || lower.contains("(j)") {
        Some(Region::Japan)
    } else if lower.contains("(europe)") || lower.contains("(eu)") || lower.contains("(e)") {
        Some(Region::Europe)
    } else if lower.contains("(usa)") || lower.contains("(us)") || lower.contains("(world)") {
        Some(Region::Usa)
    } else {
        None
    }
}

fn settings_from_start(start: &Start, name: Option<&str>) -> Settings {
    let system = match start.settings()[SETTING_SYSTEM] {
        1 => SystemMode::Aes,
        _ => SystemMode::Mvs,
    };
    let region = match start.settings()[SETTING_REGION] {
        1 => Region::Japan,
        2 => Region::Usa,
        3 => Region::Europe,
        _ => name.and_then(region_from_name).unwrap_or(Region::Usa),
    };
    let cd_speed = match start.settings()[SETTING_CD_SPEED] {
        1 => CdSpeed::Cdz2x,
        2 => CdSpeed::Cd1x,
        _ => CdSpeed::Fast,
    };
    Settings { system, region, cd_speed }
}

fn is_disc_path(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ext == "cue" || ext == "chd" || Disc::is_in_zip(path)
}

struct Game {
    console: NeoGeo,
    id_data: Vec<u8>,
}

impl Game {
    fn open(path: &Path, start: &Start) -> Result<Box<dyn Console>, String> {
        let name = path.file_name().and_then(|n| n.to_str());
        if is_disc_path(path) {
            let disc = Disc::open(path)?;
            let mut console = NeoGeo::new();
            console.set_settings(settings_from_start(start, name));
            console.load_cd(disc)?;
            let id_data = console.title_id().as_bytes().to_vec();
            if let Some(save) = start.battery(&id_data)? {
                console.load_save_ram(&save);
            }
            return Ok(Box::new(Self { console, id_data }));
        }
        let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Ok(Box::new(Self::load_cart(&bytes, start, name)?))
    }

    fn load_cart(bytes: &[u8], start: &Start, name: Option<&str>) -> Result<Self, String> {
        let mut console = NeoGeo::new();
        console.set_settings(settings_from_start(start, name));
        console.load_cartridge(bytes)?;
        let id_data = console.title_id().as_bytes().to_vec();
        if let Some(save) = start.battery(&id_data)? {
            console.load_save_ram(&save);
        }
        Ok(Self { console, id_data })
    }

    fn pad_bits(buttons: u32) -> Pad {
        let bits = BUTTON_BITS
            .iter()
            .enumerate()
            .fold(0u16, |all, (i, &bit)| if buttons & (1 << i) != 0 { all | bit } else { all });
        Pad(bits)
    }
}

impl Console for Game {
    fn data(&self) -> Vec<u8> {
        self.id_data.clone()
    }

    fn about(&self) -> (&'static str, String) {
        ("System", self.console.system_summary())
    }

    fn step(&mut self, input: &[Input; PLAYERS]) -> Result<(), String> {
        let pads = [Self::pad_bits(input[0].buttons), Self::pad_bits(input[1].buttons)];
        self.console.step_frame(pads);
        Ok(())
    }

    fn reset(&mut self) -> bool {
        self.console.reset();
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let dst = screen.pixels(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
        dst.copy_from_slice(self.console.framebuffer());
        Ok(())
    }

    fn square(&self) -> f64 {
        4.0 / 3.0
    }

    fn sound(&self) -> &[i16] {
        self.console.audio_samples()
    }

    fn sound_rate(&self) -> f64 {
        f64::from(AUDIO_SAMPLE_RATE)
    }

    fn frame_rate(&self) -> f64 {
        FRAME_RATE
    }

    fn set(&mut self, setting: usize, value: i32) {
        if setting == SETTING_CD_SPEED {
            let mut s = self.console.settings;
            s.cd_speed = match value {
                1 => CdSpeed::Cdz2x,
                2 => CdSpeed::Cd1x,
                _ => CdSpeed::Fast,
            };
            self.console.set_settings(s);
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn battery(&self) -> Option<&[u8]> {
        self.console.battery()
    }
}

/// The core as a front end takes it.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Paths(Game::open) };

/// Desktop metadata (icon and desktop entry).
pub const DESKTOP: forge_app::desktop::App = forge_app::desktop::App {
    id: "ngemu",
    icon: Some(include_bytes!("../../../packaging/linux/ngemu.png")),
    entry: Some(include_str!("../../../packaging/linux/ngemu.desktop")),
};

/// Desktop standalone entry point.
#[cfg(not(target_os = "android"))]
pub fn main() -> std::process::ExitCode {
    forge_app::desktop::set(DESKTOP);
    forge_app::standalone::main_with_paths(&EMULATOR, Game::open)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main_with_paths(&EMULATOR, Game::open, app);
}
