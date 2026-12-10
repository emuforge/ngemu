//! ngemu's standalone mode. The app is forge's: this describes the SNK Neo Geo
//! (MVS, AES, and Neo Geo CD / CDZ) and joins the core to it.
#![deny(unsafe_code)]

use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
use forge_disc::Disc;
use ngemu_core::{
    AUDIO_SAMPLE_RATE, CdSpeed, Console as NeoGeo, FRAME_RATE, Pad, Region, SCREEN_HEIGHT,
    SCREEN_WIDTH, Settings, SystemMode,
};
#[cfg(feature = "turbo")]
use ngemu_core::{
    HardwareLimits, M68K_CYCLES_PER_FRAME, M68K_CYCLES_PER_LINE, MAX_SPRITES, MAX_SPRITES_PER_LINE,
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
#[cfg(feature = "turbo")]
const SETTING_CPU_SPEED: usize = 3;

#[cfg(feature = "turbo")]
static SETTINGS: [Setting; 4] = [OWN[0], OWN[1], OWN[2], CPU_SPEED_SETTING];
#[cfg(not(feature = "turbo"))]
static SETTINGS: [Setting; 3] = OWN;

#[cfg(feature = "turbo")]
const CPU_SPEED_SETTING: Setting = Setting {
    name: ngemu_turbo::SETTING_NAME,
    label: ngemu_turbo::SETTING_LABEL,
    values: Values::Choice(&ngemu_turbo::CHOICES),
    default: 0,
    at_reset: false,
    on_controls: false,
    excludes: "",
    per_game: true,
};

const OWN: [Setting; 3] = [
    Setting {
        name: "system",
        label: "System",
        values: Values::Choice(&["MVS (Arcade)", "AES (Home Console)"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
    Setting {
        name: "region",
        label: "Region",
        values: Values::Choice(&["Auto", "Japan", "USA", "Europe"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
    Setting {
        name: "cd_speed",
        label: "CD Speed",
        values: Values::Choice(&["Fast", "CDZ (2x)", "CD (1x)"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
        per_game: false,
    },
];

/// What forge-app runs.
pub static EMULATOR: Emulator = Emulator {
    name: "ngemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["neo", "zip"],
    buttons: &BUTTONS,
    own_screen: false,
    settings: &SETTINGS,
    help: "\
Gamepad: D-pad or left stick, A (bottom), B (right), C (left), D (top)
MVS / AES / CD: Start, Select, L1 (Coin on MVS), R1 (Service)",
    load: |game, start| Ok(Box::new(Game::load_cart(game, start)?)),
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

struct Game {
    console: NeoGeo,
    id_data: Vec<u8>,
    #[cfg(feature = "turbo")]
    no_lag: bool,
}

impl Game {
    #[cfg(feature = "turbo")]
    fn apply_turbo(console: &mut NeoGeo, no_lag: bool) {
        let p = ngemu_turbo::profile(
            no_lag,
            M68K_CYCLES_PER_LINE,
            M68K_CYCLES_PER_FRAME,
            MAX_SPRITES_PER_LINE,
            MAX_SPRITES,
        );
        console.set_hardware_limits(HardwareLimits {
            m68k_cycles_per_line: p.m68k_cycles_per_line,
            m68k_extra_vblank_cycles: p.m68k_extra_vblank_cycles,
            max_sprites_per_line: p.max_sprites_per_line,
        });
    }

    fn load_disc(disc: Disc, start: &Start) -> Result<Box<dyn Console>, String> {
        let mut console = NeoGeo::new();
        console.set_settings(settings_from_start(start, start.game_name()));
        #[cfg(feature = "turbo")]
        let no_lag = start.settings().get(SETTING_CPU_SPEED).copied().unwrap_or(0) != 0;
        #[cfg(feature = "turbo")]
        Self::apply_turbo(&mut console, no_lag);
        console.load_cd(disc)?;
        let id_data = console.title_id().as_bytes().to_vec();
        if let Some(save) = start.battery(&id_data)? {
            console.load_save_ram(&save);
        }
        Ok(Box::new(Self {
            console,
            id_data,
            #[cfg(feature = "turbo")]
            no_lag,
        }))
    }

    fn load_cart(bytes: &[u8], start: &Start) -> Result<Self, String> {
        let mut console = NeoGeo::new();
        console.set_settings(settings_from_start(start, start.game_name()));
        #[cfg(feature = "turbo")]
        let no_lag = start.settings().get(SETTING_CPU_SPEED).copied().unwrap_or(0) != 0;
        #[cfg(feature = "turbo")]
        Self::apply_turbo(&mut console, no_lag);
        console.load_cartridge(bytes)?;
        let id_data = console.title_id().as_bytes().to_vec();
        if let Some(save) = start.battery(&id_data)? {
            console.load_save_ram(&save);
        }
        Ok(Self {
            console,
            id_data,
            #[cfg(feature = "turbo")]
            no_lag,
        })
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
        #[cfg(feature = "turbo")]
        if self.no_lag {
            return ("System", format!("{} [CPU Speed: No Lag]", self.console.system_summary()));
        }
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
        #[cfg(feature = "turbo")]
        if setting == SETTING_CPU_SPEED {
            self.no_lag = value != 0;
            Self::apply_turbo(&mut self.console, self.no_lag);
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

/// The core as a front end takes it: cartridges are read whole, and discs are opened.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Discs(Game::load_disc) };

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
    forge_app::standalone::main_with_discs(&EMULATOR, Game::load_disc)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main_with_discs(&EMULATOR, Game::load_disc, app);
}
