//! ngemu's standalone mode. The app is forge's: this describes the SNK Neo Geo
//! (MVS, AES, and Neo Geo CD / CDZ) and joins the core to it.
#![deny(unsafe_code)]

use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
use forge_disc::Disc;
#[cfg(feature = "autofire")]
use forge_extra_autofire::{Autofire, TurboRate, apply_macros_consuming};
#[cfg(feature = "overscan")]
use forge_extra_overscan::{NEOGEO_CHOICES, OverscanPreset, crop_rgba};
use ngemu_core::{
    AUDIO_SAMPLE_RATE, BloodViolence, CdModel, CdSpeed, Console as NeoGeo, Difficulty, FRAME_RATE,
    Media, Pad, Region, SCREEN_HEIGHT, SCREEN_WIDTH, Settings, SystemMode,
};
#[cfg(feature = "turbo")]
use ngemu_core::{
    HardwareLimits, M68K_CYCLES_PER_FRAME, M68K_CYCLES_PER_LINE, MAX_SPRITES, MAX_SPRITES_PER_LINE,
};

const fn btn(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// Standard SNK Neo Geo 4-button arcade / AES / CD layout, MVS Coin and Service,
/// plus spare arcade combo triggers (`L2` = A+B, `R2` = C+D, `L3` = A+B+C when macros are enabled).
static BUTTONS: [Button; 17] = [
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
    btn("macro_ab", "l2"),
    btn("macro_cd", "r2"),
    btn("macro_abc", "l3"),
    // Player 2's, for the keyboard, which is player 1's.
    btn("start2", "none"),
    btn("coin2", "none"),
];

/// Where `start2` is in [`BUTTONS`]; `coin2` is after it.
const START2: u32 = 15;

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

#[cfg(feature = "autofire")]
const ACTION_BUTTON_MASK: u32 = (1 << 4) | (1 << 5) | (1 << 6) | (1 << 7);

#[cfg(feature = "autofire")]
const MACRO_BINDINGS: [(u32, u32); 3] = [
    (1 << 12, (1 << 4) | (1 << 5)),            // L2 -> A+B
    (1 << 13, (1 << 6) | (1 << 7)),            // R2 -> C+D
    (1 << 14, (1 << 4) | (1 << 5) | (1 << 6)), // L3 -> A+B+C
];

const HAS_OVERSCAN: usize = if cfg!(feature = "overscan") { 1 } else { 0 };
const HAS_TURBO: usize = if cfg!(feature = "turbo") { 1 } else { 0 };
const HAS_AUTOFIRE: usize = if cfg!(feature = "autofire") { 1 } else { 0 };
const HAS_AUDIO_ENH: usize = if cfg!(feature = "audio_enhancements") { 1 } else { 0 };
const HAS_HISCORES: usize = if cfg!(feature = "hiscores") { 1 } else { 0 };

// Flat ordered settings indices (most-used player settings first, obscure/persistence last).
const SETTING_SYSTEM: usize = 0;
const SETTING_REGION: usize = 1;
const SETTING_FREE_PLAY: usize = 2;
const SETTING_SERVICE_MODE: usize = 3;
const SETTING_DIFFICULTY: usize = 4;
const SETTING_BLOOD_VIOLENCE: usize = 5;
const SETTING_CD_SPEED: usize = 6;
const SETTING_CD_MODEL: usize = 7;
#[cfg(feature = "overscan")]
const SETTING_CROP_OVERSCAN: usize = 8;
#[cfg(feature = "turbo")]
const SETTING_CPU_SPEED: usize = 8 + HAS_OVERSCAN;
#[cfg(feature = "autofire")]
const SETTING_BUTTON_MACROS: usize = 8 + HAS_OVERSCAN + HAS_TURBO;
#[cfg(feature = "autofire")]
const SETTING_TURBO_RATE: usize = SETTING_BUTTON_MACROS + 1;
#[cfg(feature = "audio_enhancements")]
const SETTING_AUDIO_LOWPASS: usize = 8 + HAS_OVERSCAN + HAS_TURBO + HAS_AUTOFIRE * 2;
#[cfg(feature = "audio_enhancements")]
const SETTING_CDDA_VOLUME: usize = SETTING_AUDIO_LOWPASS + 1;
const SETTING_MEMCARD: usize = 8 + HAS_OVERSCAN + HAS_TURBO + HAS_AUTOFIRE * 2 + HAS_AUDIO_ENH * 2;
const SETTING_NVRAM_SAVE: usize = SETTING_MEMCARD + 1;
#[cfg(feature = "hiscores")]
const SETTING_HISCORES: usize = SETTING_NVRAM_SAVE + 1;

const SETTING_COUNT: usize =
    10 + HAS_OVERSCAN + HAS_TURBO + HAS_AUTOFIRE * 2 + HAS_AUDIO_ENH * 2 + HAS_HISCORES;

const fn setting(
    name: &'static str,
    label: &'static str,
    values: Values,
    default: i32,
    at_reset: bool,
    per_game: bool,
) -> Setting {
    Setting { name, label, values, default, at_reset, on_controls: false, excludes: "", per_game }
}

const fn build_settings() -> [Setting; SETTING_COUNT] {
    let placeholder = setting("", "", Values::Toggle, 0, false, false);
    let mut out = [placeholder; SETTING_COUNT];
    let mut i = 0;

    out[i] = setting(
        "system",
        "System",
        Values::Choice(&["MVS (Arcade)", "AES (Home Console)"]),
        0,
        true,
        false,
    );
    i += 1;

    out[i] = setting(
        "region",
        "Region",
        Values::Choice(&["Auto", "Japan", "USA", "Europe"]),
        0,
        true,
        false,
    );
    i += 1;

    out[i] = setting("free_play", "Free Play (MVS)", Values::Toggle, 0, false, false);
    i += 1;

    out[i] = setting("service_mode", "Service / Test Mode (MVS)", Values::Toggle, 0, false, true);
    i += 1;

    out[i] = setting(
        "difficulty",
        "Difficulty",
        Values::Choice(&[
            "Level 4 (Normal)",
            "Level 1 (Easiest)",
            "Level 2",
            "Level 3",
            "Level 5",
            "Level 6",
            "Level 7",
            "Level 8 (Hardest)",
        ]),
        0,
        true,
        false,
    );
    i += 1;

    out[i] = setting(
        "blood_violence",
        "Blood & violence",
        Values::Choice(&["Default", "On (Uncensored)", "Off (Censored)"]),
        0,
        true,
        false,
    );
    i += 1;

    out[i] = setting(
        "cd_speed",
        "CD Speed",
        Values::Choice(&["Fast", "CDZ (2x)", "CD (1x)"]),
        0,
        false,
        false,
    );
    i += 1;

    out[i] = setting(
        "cd_model",
        "CD Model",
        Values::Choice(&["Auto", "Front Loader", "Top Loader", "CDZ"]),
        0,
        true,
        false,
    );
    i += 1;

    #[cfg(feature = "overscan")]
    {
        out[i] = setting(
            "crop_overscan",
            "Crop overscan",
            Values::Choice(NEOGEO_CHOICES),
            0,
            false,
            false,
        );
        i += 1;
    }

    #[cfg(feature = "turbo")]
    {
        out[i] = setting(
            ngemu_turbo::SETTING_NAME,
            ngemu_turbo::SETTING_LABEL,
            Values::Choice(&ngemu_turbo::CHOICES),
            0,
            false,
            true,
        );
        i += 1;
    }

    #[cfg(feature = "autofire")]
    {
        out[i] = setting("button_macros", "Button macros", Values::Toggle, 0, false, false);
        i += 1;
        out[i] = setting(
            "turbo_rate",
            "Autofire rate",
            Values::Choice(&TurboRate::CHOICES),
            0,
            false,
            false,
        );
        i += 1;
    }

    #[cfg(feature = "audio_enhancements")]
    {
        out[i] =
            setting("audio_lowpass", "Arcade low-pass filter", Values::Toggle, 0, false, false);
        i += 1;
        out[i] = setting(
            "cdda_volume",
            "CD audio volume",
            Values::Range(0, 200, 10, "%"),
            100,
            false,
            false,
        );
        i += 1;
    }

    out[i] = setting(
        "memcard",
        "Memory card",
        Values::Choice(&["Shared", "Per-Game", "Off"]),
        0,
        true,
        false,
    );
    i += 1;

    out[i] = setting("nvram_save", "Save NVRAM", Values::Toggle, 1, true, false);
    i += 1;

    #[cfg(feature = "hiscores")]
    {
        out[i] = setting("hiscores", "Save high scores", Values::Toggle, 1, true, false);
        i += 1;
    }

    let _ = i;
    out
}

static SETTINGS: [Setting; SETTING_COUNT] = build_settings();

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
MVS / AES / CD: Start, Select, L1 (Coin on MVS), R1 (Service)
Arcade macros (when enabled): L2 (A+B), R2 (C+D), L3 (A+B+C)",
    load: |game, start| Ok(Box::new(Game::load_cart(game, start)?)),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemcardMode {
    Shared,
    PerGame,
    Off,
}

impl MemcardMode {
    const fn from_value(val: i32) -> Self {
        match val {
            1 => Self::PerGame,
            2 => Self::Off,
            _ => Self::Shared,
        }
    }
}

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
    let at = |idx: usize, fallback: i32| start.settings().get(idx).copied().unwrap_or(fallback);
    let system = match at(SETTING_SYSTEM, 0) {
        1 => SystemMode::Aes,
        _ => SystemMode::Mvs,
    };
    let region = match at(SETTING_REGION, 0) {
        1 => Region::Japan,
        2 => Region::Usa,
        3 => Region::Europe,
        _ => name.and_then(region_from_name).unwrap_or(Region::Usa),
    };
    let cd_speed = match at(SETTING_CD_SPEED, 0) {
        1 => CdSpeed::Cdz2x,
        2 => CdSpeed::Cd1x,
        _ => CdSpeed::Fast,
    };
    let cd_model = match at(SETTING_CD_MODEL, 0) {
        1 => CdModel::FrontLoader,
        2 => CdModel::TopLoader,
        3 => CdModel::Cdz,
        _ => CdModel::Auto,
    };
    let free_play = at(SETTING_FREE_PLAY, 0) != 0;
    let service_mode = at(SETTING_SERVICE_MODE, 0) != 0;
    let difficulty = match at(SETTING_DIFFICULTY, 0) {
        1 => Difficulty::Level1,
        2 => Difficulty::Level2,
        3 => Difficulty::Level3,
        4 => Difficulty::Level5,
        5 => Difficulty::Level6,
        6 => Difficulty::Level7,
        7 => Difficulty::Level8,
        _ => Difficulty::Default,
    };
    let blood_violence = match at(SETTING_BLOOD_VIOLENCE, 0) {
        1 => BloodViolence::On,
        2 => BloodViolence::Off,
        _ => BloodViolence::Default,
    };
    let memcard_inserted = MemcardMode::from_value(at(SETTING_MEMCARD, 0)) != MemcardMode::Off;
    Settings {
        system,
        region,
        cd_speed,
        cd_model,
        free_play,
        service_mode,
        difficulty,
        blood_violence,
        memcard_inserted,
    }
}

struct Game {
    console: NeoGeo,
    id_data: Vec<u8>,
    memcard_mode: MemcardMode,
    nvram_save: bool,
    /// Combined MVS NVRAM + per-game memory card buffer (only allocated when `MVS + PerGame`).
    per_game_save: Vec<u8>,
    #[cfg(feature = "hiscores")]
    hiscores: bool,
    #[cfg(feature = "turbo")]
    no_lag: bool,
    #[cfg(feature = "overscan")]
    crop_preset: OverscanPreset,
    #[cfg(feature = "overscan")]
    crop_buf: Vec<u8>,
    #[cfg(feature = "audio_enhancements")]
    audio_lowpass: bool,
    #[cfg(feature = "audio_enhancements")]
    lp_state: [i32; 2],
    #[cfg(feature = "audio_enhancements")]
    filtered_audio: Vec<i16>,
    #[cfg(feature = "autofire")]
    button_macros: bool,
    #[cfg(feature = "autofire")]
    turbo_rate: TurboRate,
    #[cfg(feature = "autofire")]
    autofire: [Autofire; 2],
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
            m68k_extra_vblank_cycles: p.extra_vblank_cycles,
            max_sprites_per_line: p.max_sprites_per_line,
        });
    }

    #[inline]
    fn persist_nvram(&self) -> bool {
        #[cfg(feature = "hiscores")]
        {
            self.nvram_save && self.hiscores
        }
        #[cfg(not(feature = "hiscores"))]
        {
            self.nvram_save
        }
    }

    fn sync_per_game_save(&mut self) {
        if self.console.is_mvs()
            && self.memcard_mode == MemcardMode::PerGame
            && self.persist_nvram()
        {
            let mvs = self.console.mvs_sram.as_slice();
            let card = self.console.memcard.as_slice();
            let total = mvs.len() + card.len();
            self.per_game_save.resize(total, 0);
            self.per_game_save[..mvs.len()].copy_from_slice(mvs);
            self.per_game_save[mvs.len()..].copy_from_slice(card);
        }
    }

    fn init_from_console(mut console: NeoGeo, start: &Start) -> Result<Self, String> {
        let at = |idx: usize, fallback: i32| start.settings().get(idx).copied().unwrap_or(fallback);
        let memcard_mode = MemcardMode::from_value(at(SETTING_MEMCARD, 0));
        let nvram_save = at(SETTING_NVRAM_SAVE, 1) != 0;
        #[cfg(feature = "hiscores")]
        let hiscores = at(SETTING_HISCORES, 1) != 0;
        #[cfg(feature = "hiscores")]
        let persist_nvram = nvram_save && hiscores;
        #[cfg(not(feature = "hiscores"))]
        let persist_nvram = nvram_save;

        #[cfg(feature = "turbo")]
        let no_lag = at(SETTING_CPU_SPEED, 0) != 0;
        #[cfg(feature = "turbo")]
        Self::apply_turbo(&mut console, no_lag);

        #[cfg(feature = "audio_enhancements")]
        {
            let cdda_vol = at(SETTING_CDDA_VOLUME, 100).clamp(0, 200) as u16;
            console.set_cdda_volume(cdda_vol);
        }

        let id_data = console.title_id().as_bytes().to_vec();
        if console.is_cd() {
            if persist_nvram && let Some(save) = start.battery(&id_data)? {
                console.load_save_ram(&save);
            }
        } else {
            if memcard_mode == MemcardMode::Shared
                && let Some(card) = start.card(0)?
            {
                let n = card.len().min(console.memcard.len());
                console.memcard[..n].copy_from_slice(&card[..n]);
            }
            if console.is_mvs() {
                if persist_nvram {
                    if let Some(save) = start.battery(&id_data)? {
                        let n1 = save.len().min(console.mvs_sram.len());
                        console.mvs_sram[..n1].copy_from_slice(&save[..n1]);
                        if memcard_mode == MemcardMode::PerGame
                            && save.len() > console.mvs_sram.len()
                        {
                            let rest = &save[console.mvs_sram.len()..];
                            let n2 = rest.len().min(console.memcard.len());
                            console.memcard[..n2].copy_from_slice(&rest[..n2]);
                        }
                    }
                } else if memcard_mode == MemcardMode::PerGame
                    && let Some(save) = start.battery(&id_data)?
                {
                    let n = save.len().min(console.memcard.len());
                    console.memcard[..n].copy_from_slice(&save[..n]);
                }
            } else if memcard_mode == MemcardMode::PerGame
                && let Some(save) = start.battery(&id_data)?
            {
                let n = save.len().min(console.memcard.len());
                console.memcard[..n].copy_from_slice(&save[..n]);
            }
        }

        let mut game = Self {
            console,
            id_data,
            memcard_mode,
            nvram_save,
            per_game_save: Vec::new(),
            #[cfg(feature = "hiscores")]
            hiscores,
            #[cfg(feature = "turbo")]
            no_lag,
            #[cfg(feature = "overscan")]
            crop_preset: OverscanPreset::from_neogeo_index(
                at(SETTING_CROP_OVERSCAN, 0).max(0) as usize
            ),
            #[cfg(feature = "overscan")]
            crop_buf: Vec::new(),
            #[cfg(feature = "audio_enhancements")]
            audio_lowpass: at(SETTING_AUDIO_LOWPASS, 0) != 0,
            #[cfg(feature = "audio_enhancements")]
            lp_state: [0; 2],
            #[cfg(feature = "audio_enhancements")]
            filtered_audio: Vec::new(),
            #[cfg(feature = "autofire")]
            button_macros: at(SETTING_BUTTON_MACROS, 0) != 0,
            #[cfg(feature = "autofire")]
            turbo_rate: TurboRate::from_index(at(SETTING_TURBO_RATE, 0).max(0) as usize),
            #[cfg(feature = "autofire")]
            autofire: [Autofire::new(), Autofire::new()],
        };
        game.sync_per_game_save();
        Ok(game)
    }

    fn load_disc(disc: Disc, start: &Start) -> Result<Box<dyn Console>, String> {
        let mut console = NeoGeo::new();
        console.set_settings(settings_from_start(start, start.game_name()));
        console.load_cd(disc)?;
        Ok(Box::new(Self::init_from_console(console, start)?))
    }

    fn load_cart(bytes: &[u8], start: &Start) -> Result<Self, String> {
        let mut console = NeoGeo::new();
        console.set_settings(settings_from_start(start, start.game_name()));
        console.load_cartridge(bytes)?;
        Self::init_from_console(console, start)
    }

    fn pad_bits(&mut self, player: usize, mut buttons: u32) -> Pad {
        #[cfg(feature = "autofire")]
        {
            if self.button_macros {
                buttons = apply_macros_consuming(buttons, &MACRO_BINDINGS);
            }
            if !self.turbo_rate.is_off() {
                buttons = self.autofire[player].apply(buttons, ACTION_BUTTON_MASK, self.turbo_rate);
            }
        }
        #[cfg(not(feature = "autofire"))]
        let _ = player;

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
        let p1 = self.pad_bits(0, input[0].buttons);
        let mut p2 = self.pad_bits(1, input[1].buttons);
        let of_player_1 = |button: u32| input[0].buttons & (1 << button) != 0;
        p2.0 |= if of_player_1(START2) { Pad::START } else { 0 };
        p2.0 |= if of_player_1(START2 + 1) { Pad::COIN } else { 0 };
        self.console.step_frame([p1, p2]);
        self.sync_per_game_save();

        #[cfg(feature = "audio_enhancements")]
        if self.audio_lowpass {
            let src = self.console.audio_samples();
            self.filtered_audio.clear();
            self.filtered_audio.reserve(src.len());
            let mut l = self.lp_state[0];
            let mut r = self.lp_state[1];
            for pair in src.as_chunks::<2>().0 {
                // Warm arcade cabinet single-pole IIR low-pass (~7.5 kHz rolloff at 44.1 kHz).
                l = (i32::from(pair[0]) * 141 + l * 115) >> 8;
                r = (i32::from(pair[1]) * 141 + r * 115) >> 8;
                self.filtered_audio.push(l.clamp(-32768, 32767) as i16);
                self.filtered_audio.push(r.clamp(-32768, 32767) as i16);
            }
            self.lp_state = [l, r];
        }
        Ok(())
    }

    fn reset(&mut self) -> bool {
        self.console.reset();
        #[cfg(feature = "audio_enhancements")]
        {
            self.lp_state = [0; 2];
            self.filtered_audio.clear();
        }
        #[cfg(feature = "autofire")]
        for af in &mut self.autofire {
            af.reset();
        }
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let fb = self.console.framebuffer();
        #[cfg(feature = "overscan")]
        if !self.crop_preset.is_off() {
            let crop = self.crop_preset.crop_for_dimensions(SCREEN_WIDTH, SCREEN_HEIGHT);
            let (w, h) = crop_rgba(fb, SCREEN_WIDTH, SCREEN_HEIGHT, crop, &mut self.crop_buf);
            let dst = screen.pixels(w as u32, h as u32);
            dst.copy_from_slice(&self.crop_buf);
            return Ok(());
        }
        let dst = screen.pixels(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);
        dst.copy_from_slice(fb);
        Ok(())
    }

    fn square(&self) -> f64 {
        4.0 / 3.0
    }

    fn sound(&self) -> &[i16] {
        #[cfg(feature = "audio_enhancements")]
        if self.audio_lowpass {
            return &self.filtered_audio;
        }
        self.console.audio_samples()
    }

    fn sound_rate(&self) -> f64 {
        f64::from(AUDIO_SAMPLE_RATE)
    }

    fn frame_rate(&self) -> f64 {
        FRAME_RATE
    }

    fn shows_setting(&self, setting: usize) -> bool {
        if setting == SETTING_SERVICE_MODE {
            return !self.console.is_cd();
        }
        if setting == SETTING_CD_SPEED || setting == SETTING_CD_MODEL {
            return self.console.is_cd();
        }
        #[cfg(feature = "audio_enhancements")]
        if setting == SETTING_CDDA_VOLUME {
            return self.console.is_cd();
        }
        true
    }

    fn set(&mut self, setting: usize, value: i32) {
        if setting == SETTING_FREE_PLAY {
            let mut s = self.console.settings;
            s.free_play = value != 0;
            self.console.set_settings(s);
            return;
        }
        if setting == SETTING_SERVICE_MODE {
            let mut s = self.console.settings;
            s.service_mode = value != 0;
            self.console.set_settings(s);
            return;
        }
        if setting == SETTING_CD_SPEED {
            let mut s = self.console.settings;
            s.cd_speed = match value {
                1 => CdSpeed::Cdz2x,
                2 => CdSpeed::Cd1x,
                _ => CdSpeed::Fast,
            };
            self.console.set_settings(s);
            return;
        }
        #[cfg(feature = "overscan")]
        if setting == SETTING_CROP_OVERSCAN {
            self.crop_preset = OverscanPreset::from_neogeo_index(value.max(0) as usize);
            if self.crop_preset.is_off() {
                self.crop_buf.clear();
                self.crop_buf.shrink_to_fit();
            }
            return;
        }
        #[cfg(feature = "turbo")]
        if setting == SETTING_CPU_SPEED {
            self.no_lag = value != 0;
            Self::apply_turbo(&mut self.console, self.no_lag);
            return;
        }
        #[cfg(feature = "autofire")]
        if setting == SETTING_BUTTON_MACROS {
            self.button_macros = value != 0;
            return;
        }
        #[cfg(feature = "autofire")]
        if setting == SETTING_TURBO_RATE {
            self.turbo_rate = TurboRate::from_index(value.max(0) as usize);
            if self.turbo_rate.is_off() {
                for af in &mut self.autofire {
                    af.reset();
                }
            }
            return;
        }
        #[cfg(feature = "audio_enhancements")]
        if setting == SETTING_AUDIO_LOWPASS {
            self.audio_lowpass = value != 0;
            if !self.audio_lowpass {
                self.lp_state = [0; 2];
                self.filtered_audio.clear();
                self.filtered_audio.shrink_to_fit();
            }
            return;
        }
        #[cfg(feature = "audio_enhancements")]
        if setting == SETTING_CDDA_VOLUME {
            self.console.set_cdda_volume(value.clamp(0, 200) as u16);
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        let res = self.console.load_state(state);
        if res.is_ok() {
            self.sync_per_game_save();
            #[cfg(feature = "audio_enhancements")]
            {
                self.lp_state = [0; 2];
                self.filtered_audio.clear();
            }
        }
        res
    }

    fn battery(&self) -> Option<&[u8]> {
        let persist_nvram = self.persist_nvram();
        if self.console.is_cd() {
            return persist_nvram.then(|| self.console.battery()).flatten();
        }
        if self.console.is_mvs() {
            match self.memcard_mode {
                MemcardMode::PerGame if persist_nvram => Some(&self.per_game_save),
                MemcardMode::PerGame => Some(self.console.memcard.as_slice()),
                MemcardMode::Shared | MemcardMode::Off if persist_nvram => {
                    Some(self.console.mvs_sram.as_slice())
                }
                MemcardMode::Shared | MemcardMode::Off => None,
            }
        } else {
            match self.memcard_mode {
                MemcardMode::PerGame => Some(self.console.memcard.as_slice()),
                MemcardMode::Shared | MemcardMode::Off => None,
            }
        }
    }

    fn card(&self, port: usize) -> Option<&[u8]> {
        if port == 0 && !self.console.is_cd() && self.memcard_mode == MemcardMode::Shared {
            Some(self.console.memcard.as_slice())
        } else {
            None
        }
    }

    fn system_ram(&mut self) -> Option<&mut [u8]> {
        match &mut self.console.media {
            Media::Cd(cd) => Some(&mut cd.prg_ram[0x10_0000..0x11_0000]),
            _ => Some(self.console.work_ram.as_mut_slice()),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn default_settings() -> Vec<i32> {
        SETTINGS.iter().map(|s| s.default).collect()
    }

    fn minimal_neo_cart() -> Vec<u8> {
        let p_size = 0x1000usize;
        let mut neo = vec![0u8; 0x1000 + p_size];
        neo[0..4].copy_from_slice(b"NEO\x01");
        neo[4..8].copy_from_slice(&(p_size as u32).to_le_bytes());

        let p = &mut neo[0x1000..];
        p[0x0100..0x0107].copy_from_slice(b"NEO-GEO");
        // NGH ID = $0042
        p[0x0108..0x010A].copy_from_slice(&0x0042u16.to_be_bytes());
        // Soft DIP table pointers (JP/US/EU) -> $000400
        for ptr_off in [0x0116, 0x011A, 0x011E] {
            p[ptr_off..ptr_off + 4].copy_from_slice(&0x0000_0400u32.to_be_bytes());
        }
        // Entry USER ($0122): BRA * (infinite idle loop)
        p[0x0122..0x0126].copy_from_slice(&[0x60, 0xFE, 0x4E, 0x75]);
        // Soft DIP table at $0400
        p[0x0400..0x0410].copy_from_slice(b"TEST CART       ");
        p[0x0416] = 0x38; // DIP 0: default=3 (Level 4), count=8
        p[0x0417] = 0x02; // DIP 1: default=0 (ON), count=2
        let mut cur = 0x0420usize;
        let mut push12 = |s: &[u8; 12]| {
            p[cur..cur + 12].copy_from_slice(s);
            cur += 12;
        };
        push12(b"DIFFICULTY  ");
        push12(b"LEVEL-1     ");
        push12(b"LEVEL-2     ");
        push12(b"LEVEL-3     ");
        push12(b"LEVEL-4     ");
        push12(b"LEVEL-5     ");
        push12(b"LEVEL-6     ");
        push12(b"LEVEL-7     ");
        push12(b"LEVEL-8     ");
        push12(b"BLOOD       ");
        push12(b"ON          ");
        push12(b"OFF         ");
        neo
    }

    #[test]
    fn defaults_and_base_settings_wire_free_play_nvram_memcard_and_system_ram() {
        let defaults = default_settings();
        let start = Start::for_tests(&defaults);
        let mut game = Game::load_cart(&minimal_neo_cart(), &start).unwrap();

        // Stock defaults: MVS, Free Play off, Service / Test Mode off, Shared memcard inserted.
        assert!(game.console.is_mvs());
        assert!(!game.console.settings.free_play);
        assert!(!game.console.settings.service_mode);
        assert!(game.console.settings.memcard_inserted);
        assert!(game.battery().is_some());
        assert!(game.card(0).is_some());
        assert!(game.shows_setting(SETTING_SERVICE_MODE));
        assert!(!game.shows_setting(SETTING_CD_SPEED));
        assert!(!game.shows_setting(SETTING_CD_MODEL));
        #[cfg(feature = "audio_enhancements")]
        assert!(!game.shows_setting(SETTING_CDDA_VOLUME));

        let ram = game.system_ram().expect("system_ram should expose 64 KiB 68k work RAM");
        assert_eq!(ram.len(), 0x10000);

        // Live toggle Free Play and Service / Test Mode.
        game.set(SETTING_FREE_PLAY, 1);
        assert!(game.console.settings.free_play);
        game.set(SETTING_FREE_PLAY, 0);
        assert!(!game.console.settings.free_play);
        game.set(SETTING_SERVICE_MODE, 1);
        assert!(game.console.settings.service_mode);
        game.set(SETTING_SERVICE_MODE, 0);
        assert!(!game.console.settings.service_mode);

        // NVRAM save Off boots clean and does not persist MVS NVRAM.
        let mut no_nvram = default_settings();
        no_nvram[SETTING_NVRAM_SAVE] = 0;
        let game_no_nvram =
            Game::load_cart(&minimal_neo_cart(), &Start::for_tests(&no_nvram)).unwrap();
        assert!(game_no_nvram.battery().is_none());
        assert!(game_no_nvram.card(0).is_some());

        // Memcard Off reports card removed and does not persist card.
        let mut card_off = default_settings();
        card_off[SETTING_MEMCARD] = 2;
        let game_card_off =
            Game::load_cart(&minimal_neo_cart(), &Start::for_tests(&card_off)).unwrap();
        assert!(!game_card_off.console.settings.memcard_inserted);
        assert!(game_card_off.card(0).is_none());

        // Memcard Per-Game packs memcard with per-game save instead of shared card slot.
        let mut card_pg = default_settings();
        card_pg[SETTING_MEMCARD] = 1;
        let game_pg = Game::load_cart(&minimal_neo_cart(), &Start::for_tests(&card_pg)).unwrap();
        assert!(game_pg.console.settings.memcard_inserted);
        assert!(game_pg.card(0).is_none());
        assert_eq!(game_pg.battery().unwrap().len(), 0x10000 + 0x0800);
    }

    #[cfg(feature = "overscan")]
    #[test]
    fn crop_overscan_zero_cost_off_and_crops_320_to_304() {
        let defaults = default_settings();
        let mut game = Game::load_cart(&minimal_neo_cart(), &Start::for_tests(&defaults)).unwrap();
        assert!(game.crop_preset.is_off());
        assert!(game.crop_buf.is_empty());

        let (mut full, mut scratch) = (Vec::new(), Vec::new());
        game.present(&mut Screen::in_memory(&mut full, &mut scratch)).unwrap();
        assert_eq!(full.len(), SCREEN_WIDTH * SCREEN_HEIGHT * 4);
        assert!(game.crop_buf.is_empty());

        game.set(SETTING_CROP_OVERSCAN, 1);
        let mut cropped = Vec::new();
        game.present(&mut Screen::in_memory(&mut cropped, &mut scratch)).unwrap();
        assert_eq!(cropped.len(), 304 * SCREEN_HEIGHT * 4);

        game.set(SETTING_CROP_OVERSCAN, 0);
        assert!(game.crop_buf.is_empty());
    }

    #[cfg(feature = "autofire")]
    #[test]
    fn button_macros_and_turbo_rate_are_noop_off_and_expand_combos_on() {
        let defaults = default_settings();
        let mut game = Game::load_cart(&minimal_neo_cart(), &Start::for_tests(&defaults)).unwrap();
        assert!(!game.button_macros);
        assert!(game.turbo_rate.is_off());

        // Off: macro trigger bits do nothing.
        assert_eq!(game.pad_bits(0, 1 << 12).0, 0);

        // On: L2 -> A+B, R2 -> C+D, L3 -> A+B+C.
        game.set(SETTING_BUTTON_MACROS, 1);
        assert_eq!(game.pad_bits(0, 1 << 12).0, Pad::A | Pad::B);
        assert_eq!(game.pad_bits(0, 1 << 13).0, Pad::C | Pad::D);
        assert_eq!(game.pad_bits(0, 1 << 14).0, Pad::A | Pad::B | Pad::C);

        // Turbo rate Fast toggles every 2 frames.
        game.set(SETTING_TURBO_RATE, 3);
        let a_bit = 1u32 << 4;
        assert_eq!(game.pad_bits(0, a_bit).0, Pad::A);
        assert_eq!(game.pad_bits(0, a_bit).0, Pad::A);
        assert_eq!(game.pad_bits(0, a_bit).0, 0);
        assert_eq!(game.pad_bits(0, a_bit).0, 0);
    }
}
