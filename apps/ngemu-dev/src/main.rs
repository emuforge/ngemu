//! Developer CLI for `ngemu`: headless stepping, screenshots, determinism and
//! savestate checks, BIOS call logging, and boundary-only firmware comparison.

#[cfg(feature = "firmware")]
mod compare;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use forge_disc::Disc;
use forge_state::{StateIo, Stateful};
use ngemu_core::{
    AUDIO_SAMPLE_RATE, Console, Media, Pad, Region, SCREEN_HEIGHT, SCREEN_WIDTH, Settings,
    SystemMode,
};

enum DevErr {
    Refused(String),
    Fatal(String),
}

impl From<String> for DevErr {
    fn from(s: String) -> Self {
        Self::Fatal(s)
    }
}

impl From<&str> for DevErr {
    fn from(s: &str) -> Self {
        Self::Fatal(s.to_string())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return;
    }
    let res = match args[0].as_str() {
        "run" => cmd_run(&args[1..]),
        "calls" => cmd_calls(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "core" => cmd_core(&args[1..]),
        "reload" => cmd_reload(&args[1..]),
        #[cfg(feature = "firmware")]
        "compare" => cmd_compare(&args[1..]),
        other => Err(DevErr::Fatal(format!("unknown subcommand: {other}"))),
    };
    if let Err(e) = res {
        match e {
            DevErr::Refused(msg) => {
                eprintln!("ngemu-dev: {msg}");
                std::process::exit(3);
            }
            DevErr::Fatal(msg) => {
                eprintln!("ngemu-dev: {msg}");
                std::process::exit(1);
            }
        }
    }
}

fn print_usage() {
    println!(
        "Usage: ngemu-dev <command> [options] <rom-or-disc>\n\
         Commands:\n\
         \x20 run [--frames N] [--headless|--no-video] [--seed N] [--script mvs|cd] [--system mvs|aes] [--region jp|us|eu] [--screenshot PATH.ppm] [--wav PATH.wav] [--state PATH] [--firmware PATH] <game>\n\
         \x20 verify [--frames N] [--seed N] [--out FILE] <game>\n\
         \x20 core [--frames N] [--seed N] [--headless] --out FILE <game>\n\
         \x20 reload [--frames N] [--seed N] <game>\n\
         \x20 calls [--frames N] [--script mvs|cd] [--system mvs|aes] [--region jp|us|eu] [--firmware PATH] <game>\n\
         \x20 inspect [--frames N] [--mem ADDR:LEN] [--state PATH] <game>\n\
         \x20 compare --firmware PATH [--frames N] [--script mvs|cd] [--seed N] [--detail N] [--only HEX] <game>  (requires --features firmware)"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputScript {
    Mvs,
    Cd,
}

struct CommonOpts {
    frames: usize,
    settings: Settings,
    screenshot: Option<String>,
    wav: Option<String>,
    render_video: bool,
    render_audio: bool,
    firmware: Option<String>,
    game: String,
    detail: usize,
    only: Option<u32>,
    mem: Option<(u32, usize)>,
    state: Option<String>,
    out: Option<String>,
    seed: Option<u64>,
    script: Option<InputScript>,
}

fn parse_opts(args: &[String]) -> Result<CommonOpts, DevErr> {
    let mut opts = CommonOpts {
        frames: 300,
        settings: Settings::default(),
        screenshot: None,
        wav: None,
        render_video: true,
        render_audio: true,
        firmware: None,
        game: String::new(),
        detail: 10,
        only: None,
        mem: None,
        state: None,
        out: None,
        seed: None,
        script: None,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--frames" => {
                i += 1;
                opts.frames = args
                    .get(i)
                    .ok_or("--frames requires a number")?
                    .parse()
                    .map_err(|_| "invalid --frames")?;
            }
            "--system" => {
                i += 1;
                opts.settings.system = match args.get(i).map(String::as_str) {
                    Some("mvs") => SystemMode::Mvs,
                    Some("aes") => SystemMode::Aes,
                    _ => return Err("--system must be mvs or aes".into()),
                };
            }
            "--region" => {
                i += 1;
                opts.settings.region = match args.get(i).map(String::as_str) {
                    Some("jp") => Region::Japan,
                    Some("us") => Region::Usa,
                    Some("eu") => Region::Europe,
                    _ => return Err("--region must be jp, us, or eu".into()),
                };
            }
            "--screenshot" => {
                i += 1;
                opts.screenshot = Some(args.get(i).ok_or("--screenshot requires a path")?.clone());
            }
            "--wav" => {
                i += 1;
                opts.wav = Some(args.get(i).ok_or("--wav requires a path")?.clone());
            }
            "--script" => {
                i += 1;
                opts.script = Some(match args.get(i).map(String::as_str) {
                    Some("mvs") => InputScript::Mvs,
                    Some("cd") => InputScript::Cd,
                    _ => return Err("--script must be mvs or cd".into()),
                });
            }
            "--no-video" | "--headless" => {
                opts.render_video = false;
                opts.render_audio = false;
            }
            "--out" => {
                i += 1;
                opts.out = Some(args.get(i).ok_or("--out requires a path".to_string())?.clone());
            }
            "--seed" => {
                i += 1;
                opts.seed = Some(
                    args.get(i)
                        .ok_or("--seed requires a number".to_string())?
                        .parse()
                        .map_err(|_| "invalid --seed".to_string())?,
                );
            }
            "--firmware" => {
                i += 1;
                opts.firmware = Some(args.get(i).ok_or("--firmware requires a path")?.clone());
            }
            "--detail" => {
                i += 1;
                opts.detail = args
                    .get(i)
                    .ok_or("--detail requires a number")?
                    .parse()
                    .map_err(|_| "invalid --detail")?;
            }
            "--only" => {
                i += 1;
                let s = args.get(i).ok_or("--only requires a hex address")?;
                let clean = s.trim_start_matches("0x").trim_start_matches('$');
                opts.only = Some(u32::from_str_radix(clean, 16).map_err(|_| "invalid --only")?);
            }
            "--mem" => {
                i += 1;
                let s = args.get(i).ok_or("--mem requires ADDR:LEN")?;
                let (a, l) = s.split_once(':').ok_or("--mem requires ADDR:LEN")?;
                let addr = u32::from_str_radix(a.trim_start_matches("0x"), 16)
                    .map_err(|_| "invalid --mem addr")?;
                let len = l.parse::<usize>().map_err(|_| "invalid --mem len")?;
                opts.mem = Some((addr, len));
            }
            "--state" => {
                i += 1;
                opts.state = Some(args.get(i).ok_or("--state requires a path")?.clone());
            }
            arg if arg.starts_with('-') => return Err(format!("unknown flag: {arg}").into()),
            path => opts.game = path.to_string(),
        }
        i += 1;
    }
    if opts.game.is_empty() {
        return Err("missing game path".into());
    }
    Ok(opts)
}

fn load_console(opts: &CommonOpts) -> Result<Console, DevErr> {
    let mut console = Console::new();
    console.set_settings(opts.settings);

    #[cfg(feature = "firmware")]
    if let Some(fw_path) = &opts.firmware {
        let bytes = fs::read(fw_path)
            .map_err(|e| DevErr::Fatal(format!("failed to read firmware {fw_path}: {e}")))?;
        console.set_bios_override(bytes);
    }
    #[cfg(not(feature = "firmware"))]
    if opts.firmware.is_some() {
        return Err(DevErr::Fatal(
            "--firmware requires building ngemu-dev with --features firmware".into(),
        ));
    }

    let path = Path::new(&opts.game);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "cue" || ext == "chd" || Disc::is_in_zip(path) {
        let disc = Disc::open(path).map_err(DevErr::Refused)?;
        console.load_cd(disc).map_err(DevErr::Refused)?;
    } else {
        let bytes = fs::read(path)
            .map_err(|e| DevErr::Fatal(format!("failed to read {}: {e}", opts.game)))?;
        console.load_cartridge(&bytes).map_err(DevErr::Refused)?;
    }
    if let Some(state_path) = &opts.state {
        let bytes = fs::read(state_path)
            .map_err(|e| DevErr::Fatal(format!("failed to read state {state_path}: {e}")))?;
        let payload = forge_state::unpack(&bytes, "ngemu", console.title_id())
            .or_else(|_| {
                let dir_id = Path::new(state_path)
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                forge_state::unpack(&bytes, "ngemu", dir_id)
            })
            .map_err(DevErr::Fatal)?;
        let mut io = StateIo::load(payload.to_vec());
        console.state(&mut io);
        if let Some(why) = io.failed() {
            return Err(DevErr::Fatal(format!("savestate load failed: {why}")));
        }
    }
    Ok(console)
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn fnv1a(bytes: &[u8]) -> u64 {
    fnv1a_update(0xCBF2_9CE4_8422_2325u64, bytes)
}

fn ram_hash(console: &Console) -> u64 {
    match &console.media {
        Media::Cd(cd) => fnv1a(&cd.prg_ram[0x10_0000..0x11_0000]),
        _ => fnv1a(console.work_ram.as_slice()),
    }
}

fn audio_hash(console: &Console) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &s in console.audio_samples() {
        h = fnv1a_update(h, &s.to_le_bytes());
    }
    h
}

fn core_visible_hash(console: &Console) -> u64 {
    let mut h = ram_hash(console);
    for &d in &console.m68k.d {
        h = fnv1a_update(h, &d.to_le_bytes());
    }
    for &a in &console.m68k.a {
        h = fnv1a_update(h, &a.to_le_bytes());
    }
    h = fnv1a_update(h, &console.m68k.pc.to_le_bytes());
    h = fnv1a_update(h, &console.m68k.sr.to_le_bytes());
    h = fnv1a_update(h, &console.m68k.cycles().to_le_bytes());
    for &w in console.lspc.vram_low.iter() {
        h = fnv1a_update(h, &w.to_le_bytes());
    }
    for &w in console.lspc.vram_high.iter() {
        h = fnv1a_update(h, &w.to_le_bytes());
    }
    for bank in console.lspc.palette_ram.iter() {
        for &w in bank.iter() {
            h = fnv1a_update(h, &w.to_le_bytes());
        }
    }
    h = fnv1a_update(h, &[console.sound_cmd, console.sound_reply]);
    h
}

fn state_hash(console: &mut Console) -> u64 {
    let mut io = StateIo::save();
    console.state(&mut io);
    fnv1a(&io.into_bytes())
}

/// Deterministic input generator for a frame:
/// - With `--script mvs`: inserts coins (Select/Coin), presses Start repeatedly
///   across both fast-boot and real-BIOS eye-catcher timings, confirms menus with
///   A/B/C, then drives directional + A/B/C/D gameplay inputs.
/// - With `--script cd`: presses Start repeatedly through CD boot/title screens,
///   then drives A/B/C/D and directional gameplay inputs.
/// - Without `--script` and without `--seed`: taps COIN at frame 120 and START at frame 180.
/// - With `--seed S`: enters gameplay (COIN/START/A taps) then holds reproducible
///   pseudo-random directions and action buttons so benchmarks exercise active play.
fn pad_for_frame(frame: usize, seed: Option<u64>, script: Option<InputScript>) -> [Pad; 2] {
    let mut p1 = Pad::default();
    if let Some(kind) = script {
        let hold = |start: usize| (start..start + 4).contains(&frame);
        match kind {
            InputScript::Mvs => {
                // Insert coins across both built-in fast boot and real MVS eye-catcher window.
                if [120, 360, 540, 720, 1080].into_iter().any(hold) {
                    p1.0 |= Pad::COIN;
                } else if [180, 420, 600, 660, 780, 900, 1020, 1140, 1500, 2100, 2700]
                    .into_iter()
                    .any(hold)
                {
                    p1.0 |= Pad::START;
                } else if (210..1440).contains(&frame) && (frame - 210) % 48 < 4 {
                    match ((frame - 210) / 48) % 3 {
                        0 => p1.0 |= Pad::A,
                        1 => p1.0 |= Pad::B,
                        _ => p1.0 |= Pad::C,
                    }
                } else if frame >= 960 {
                    let s = seed.unwrap_or(0x4E47_454D_5501);
                    let mut x = s ^ ((frame as u64 / 12).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    x ^= x >> 30;
                    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    x ^= x >> 27;
                    match x & 3 {
                        1 => p1.0 |= Pad::LEFT,
                        2 => p1.0 |= Pad::RIGHT,
                        _ => {}
                    }
                    match (x >> 2) & 3 {
                        1 => p1.0 |= Pad::UP,
                        2 => p1.0 |= Pad::DOWN,
                        _ => {}
                    }
                    if (x >> 4) & 3 == 1 {
                        p1.0 |= Pad::A;
                    }
                    if (x >> 6) & 3 == 1 {
                        p1.0 |= Pad::B;
                    }
                    if (x >> 8) & 3 == 1 {
                        p1.0 |= Pad::C;
                    }
                    if (x >> 10) & 7 == 1 {
                        p1.0 |= Pad::D;
                    }
                }
            }
            InputScript::Cd => {
                if ((180..1440).contains(&frame) && (frame - 180) % 60 < 4)
                    || [1680, 2040, 2400, 2760].into_iter().any(hold)
                {
                    p1.0 |= Pad::START;
                } else if (204..1440).contains(&frame) && (frame - 204) % 60 < 4 {
                    match ((frame - 204) / 60) % 3 {
                        0 => p1.0 |= Pad::A,
                        1 => p1.0 |= Pad::B,
                        _ => p1.0 |= Pad::C,
                    }
                } else if frame >= 960 {
                    let s = seed.unwrap_or(0x4E47_4344_5502);
                    let mut x = s ^ ((frame as u64 / 12).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    x ^= x >> 30;
                    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    x ^= x >> 27;
                    match x & 3 {
                        1 => p1.0 |= Pad::LEFT,
                        2 => p1.0 |= Pad::RIGHT,
                        _ => {}
                    }
                    match (x >> 2) & 3 {
                        1 => p1.0 |= Pad::UP,
                        2 => p1.0 |= Pad::DOWN,
                        _ => {}
                    }
                    if (x >> 4) & 3 == 1 {
                        p1.0 |= Pad::A;
                    }
                    if (x >> 6) & 3 == 1 {
                        p1.0 |= Pad::B;
                    }
                    if (x >> 8) & 3 == 1 {
                        p1.0 |= Pad::C;
                    }
                    if (x >> 10) & 7 == 1 {
                        p1.0 |= Pad::D;
                    }
                }
            }
        }
        return [p1, Pad::default()];
    }
    if let Some(s) = seed {
        match frame {
            60 | 120 => p1.0 |= Pad::COIN,
            150 | 210 | 270 | 330 | 390 => p1.0 |= Pad::START,
            180 | 240 | 300 | 360 | 420 | 480 => p1.0 |= Pad::A,
            f if f > 240 => {
                // Change held buttons every 12 frames deterministically from (seed, chunk).
                let mut x = s ^ ((f as u64 / 12).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                x ^= x >> 30;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                x ^= x >> 27;
                // Pick 1 non-conflicting horizontal/vertical direction + A/B/C/D.
                match x & 3 {
                    1 => p1.0 |= Pad::LEFT,
                    2 => p1.0 |= Pad::RIGHT,
                    _ => {}
                }
                match (x >> 2) & 3 {
                    1 => p1.0 |= Pad::UP,
                    2 => p1.0 |= Pad::DOWN,
                    _ => {}
                }
                if (x >> 4) & 3 == 1 {
                    p1.0 |= Pad::A;
                }
                if (x >> 6) & 3 == 1 {
                    p1.0 |= Pad::B;
                }
                if (x >> 8) & 7 == 1 {
                    p1.0 |= Pad::C;
                }
            }
            _ => {}
        }
    } else if frame == 120 {
        p1.0 |= Pad::COIN;
    } else if frame == 180 {
        p1.0 |= Pad::START;
    }
    [p1, Pad::default()]
}

fn write_ppm(path: &str, rgba: &[u8]) -> Result<(), String> {
    let mut out = format!("P6\n{SCREEN_WIDTH} {SCREEN_HEIGHT}\n255\n").into_bytes();
    out.reserve(SCREEN_WIDTH * SCREEN_HEIGHT * 3);
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[0..3]);
    }
    fs::write(path, out).map_err(|e| format!("failed to write {path}: {e}"))
}

fn write_wav(path: &str, samples: &[i16], sample_rate: u32) -> Result<(), String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 4;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    fs::write(path, out).map_err(|e| format!("failed to write {path}: {e}"))
}

fn cmd_run(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    let mut console = load_console(&opts)?;
    let mut wav_buf: Vec<i16> =
        if opts.wav.is_some() { Vec::with_capacity(opts.frames * 1500) } else { Vec::new() };
    let mut audio_peak: i32 = 0;
    let mut audio_sq_sum: f64 = 0.0;
    let mut audio_count: u64 = 0;
    let mut audio_stream_hash: u64 = 0xCBF2_9CE4_8422_2325;
    let t0 = Instant::now();
    for f in 0..opts.frames {
        let pads = pad_for_frame(f, opts.seed, opts.script);
        console.step_frame_opts(pads, opts.render_video, opts.render_audio);
        if opts.render_audio {
            let samples = console.audio_samples();
            if opts.wav.is_some() {
                wav_buf.extend_from_slice(samples);
            }
            for &s in samples {
                let v = i32::from(s);
                audio_peak = audio_peak.max(v.abs());
                audio_sq_sum += f64::from(v) * f64::from(v);
                audio_stream_hash = fnv1a_update(audio_stream_hash, &s.to_le_bytes());
            }
            audio_count += samples.len() as u64;
        }
    }
    let total_us = t0.elapsed().as_micros();
    let per_frame_us = total_us as f64 / opts.frames.max(1) as f64;
    let fb = console.framebuffer();
    let non_black =
        fb.as_chunks::<4>().0.iter().filter(|p| p[0] > 4 || p[1] > 4 || p[2] > 4).count();
    let fb_hash = fnv1a(fb);
    let ram = ram_hash(&console);
    let audio_rms = if audio_count > 0 { (audio_sq_sum / audio_count as f64).sqrt() } else { 0.0 };

    if let Some(shot) = &opts.screenshot {
        write_ppm(shot, fb)?;
    }
    if let Some(wav_path) = &opts.wav {
        write_wav(wav_path, &wav_buf, AUDIO_SAMPLE_RATE)?;
    }
    println!(
        "title={} frames={} pc={:#08X} sr={:#06X} non_black={}/{} fb={:016x} ram={:016x} snd={:016x} peak={} rms={:.1} us={}",
        console.title_id(),
        opts.frames,
        console.m68k.pc,
        console.m68k.sr,
        non_black,
        SCREEN_WIDTH * SCREEN_HEIGHT,
        fb_hash,
        ram,
        audio_stream_hash,
        audio_peak,
        audio_rms,
        total_us
    );
    // Final JSON line for forge/tools/builds.py (`times` and `sweep`).
    println!(
        "{{\"us\":{per_frame_us:.2},\"ram\":\"{ram:016x}\",\"fb\":\"{fb_hash:016x}\",\"snd\":\"{audio_stream_hash:016x}\",\"peak\":{audio_peak},\"rms\":{audio_rms:.1}}}"
    );
    Ok(())
}

fn cmd_calls(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    let mut console = load_console(&opts)?;
    let mut counts: BTreeMap<(u32, u32), usize> = BTreeMap::new();

    for f in 0..opts.frames {
        let pads = if opts.script.is_some() || opts.seed.is_some() {
            pad_for_frame(f, opts.seed, opts.script)
        } else {
            [Pad::default(); 2]
        };
        let end = console.begin_frame(pads);
        while console.m68k.cycles() < end {
            let from = console.m68k.pc;
            console.step_m68k(false, false);
            let to = console.m68k.pc;
            let from_bios = (0x00C0_0000..0x00D0_0000).contains(&from);
            let to_bios = (0x00C0_0000..0x00D0_0000).contains(&to);
            if !from_bios && to_bios {
                *counts.entry((to, from)).or_default() += 1;
            }
        }
        console.end_frame();
    }

    println!("BIOS entries from game code over {} frames:", opts.frames);
    for ((entry, from), n) in counts {
        println!("  entry={entry:#08X} from={from:#08X} count={n}");
    }
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    let mut console = load_console(&opts)?;
    let mut ring = [(0u32, 0u16, 0u32); 32];
    let mut ring_idx = 0usize;
    let mut first_exc = false;

    for f in 0..opts.frames {
        let mut p1 = Pad::default();
        if f == 120 {
            p1.0 |= Pad::COIN;
        } else if f == 180 {
            p1.0 |= Pad::START;
        }
        let end = console.begin_frame([p1, Pad::default()]);
        while console.m68k.cycles() < end {
            let pc = console.m68k.pc;
            let in_custom_bios = console.custom_bios && (0x00C0_0000..0x00D0_0000).contains(&pc);
            if !in_custom_bios {
                let op = console.peek_word_68k(pc);
                let sp = console.m68k.a(7);
                ring[ring_idx % ring.len()] = (pc, op, sp);
                ring_idx += 1;
            }
            console.step_m68k(f + 1 == opts.frames, false);
            let next_pc = console.m68k.pc;
            let hit_only = opts.only.is_some_and(|target| next_pc == target);
            if !first_exc
                && (hit_only
                    || next_pc == 0xC0_0408
                    || next_pc == 0xC0_040E
                    || next_pc == 0xC0_0414)
            {
                first_exc = true;
                println!(
                    "STOP/EXCEPTION at frame {f}: jumped to {next_pc:#08X} (sr={:#06X})",
                    console.m68k.sr
                );
                println!("Last {} instructions:", ring.len());
                let start = ring_idx.saturating_sub(ring.len());
                for i in start..ring_idx {
                    let (p, o, s) = ring[i % ring.len()];
                    println!("  pc={p:#08X} op={o:#06X} sp={s:#08X}");
                }
                println!("Regs: D={:08X?} A={:08X?}", console.m68k.d, console.m68k.a);
                break;
            }
        }
        console.end_frame();
        if first_exc {
            break;
        }
    }

    println!(
        "End state: pc={:#08X} sr={:#06X} p_bank={:#X} bios_vec={} use_bios_fix={}",
        console.m68k.pc,
        console.m68k.sr,
        console.p_bank_offset,
        console.bios_vectors,
        console.lspc.use_bios_fix
    );
    println!("D={:08X?}", console.m68k.d);
    println!("A={:08X?}", console.m68k.a);
    println!(
        "BIOS RAM: MODE={:#04X} MVS={:#04X} REG={:#04X} REQ={:#04X} UMODE={:#04X} DIP={:02X?}",
        console.peek_byte_68k(0x10_FD80),
        console.peek_byte_68k(0x10_FD82),
        console.peek_byte_68k(0x10_FD83),
        console.peek_byte_68k(0x10_FDAE),
        console.peek_byte_68k(0x10_FDAF),
        &console.work_ram[0xFD84..0xFD94]
    );
    if let Some((addr, len)) = opts.mem
        && !(0x00C0_0000..0x00D0_0000).contains(&addr)
    {
        let mut bytes = Vec::with_capacity(len.min(512));
        for i in 0..len.min(512) {
            bytes.push(console.peek_byte_68k(addr.wrapping_add(i as u32)));
        }
        println!("MEM {addr:#08X} ({} bytes):", bytes.len());
        for (row, chunk) in bytes.chunks(16).enumerate() {
            let a = addr.wrapping_add((row * 16) as u32);
            let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02X}")).collect();
            let asc: String = chunk
                .iter()
                .map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '.' })
                .collect();
            println!("  {a:06X}: {:<47}  |{asc}|", hex.join(" "));
        }
    }
    // Print active sprites (SCB2/SCB3/SCB4 + first 8 SCB1 tiles)
    let mut shown = 0;
    for s in 0..381usize {
        let scb2 = console.lspc.vram_high[s];
        let scb3 = console.lspc.vram_high[0x200 + s];
        let scb4 = console.lspc.vram_high[0x400 + s];
        let sticky = (scb3 & 0x40) != 0;
        let h = scb3 & 0x3F;
        if h > 0 || sticky {
            let mut tiles = Vec::new();
            for t in 0..8usize {
                let w0 = console.lspc.vram_low[s * 64 + t * 2];
                let w1 = console.lspc.vram_low[s * 64 + t * 2 + 1];
                let tn = usize::from(w0) | (usize::from((w1 >> 4) & 0xF) << 16);
                tiles.push(format!("{tn:#06X}(p{:02X},f{:X})", w1 >> 8, w1 & 0xF));
            }
            println!(
                "  spr {s:3}: scb2={scb2:#06X} scb3={scb3:#06X}(y={},h={},st={}) scb4={scb4:#06X}(x={}) tiles=[{}]",
                (scb3 >> 7) & 0x1FF,
                h,
                u8::from(sticky),
                (scb4 >> 7) & 0x1FF,
                tiles.join(", ")
            );
            shown += 1;
            if shown >= 60 {
                break;
            }
        }
    }
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    if let Some(out_path) = &opts.out {
        let mut c = load_console(&opts)?;
        let mut buf = Vec::with_capacity(opts.frames * 32);
        for f in 0..opts.frames {
            let pads = pad_for_frame(f, opts.seed, opts.script);
            c.step_frame_opts(pads, true, true);
            buf.extend_from_slice(&ram_hash(&c).to_le_bytes());
            buf.extend_from_slice(&fnv1a(c.framebuffer()).to_le_bytes());
            buf.extend_from_slice(&audio_hash(&c).to_le_bytes());
            buf.extend_from_slice(&state_hash(&mut c).to_le_bytes());
        }
        fs::write(out_path, buf)
            .map_err(|e| DevErr::Fatal(format!("failed to write {out_path}: {e}")))?;
        return Ok(());
    }
    let mut a = load_console(&opts)?;
    let mut b = load_console(&opts)?;
    for f in 0..opts.frames {
        let pads = pad_for_frame(f, opts.seed, opts.script);
        a.step_frame(pads);
        b.step_frame(pads);
    }
    if a.framebuffer() != b.framebuffer() || ram_hash(&a) != ram_hash(&b) {
        return Err(DevErr::Fatal("determinism check failed: two identical runs diverged".into()));
    }
    println!("verify: OK ({} frames identical, fb={:016x})", opts.frames, fnv1a(a.framebuffer()));
    Ok(())
}

fn cmd_core(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    let out_path =
        opts.out.as_deref().ok_or_else(|| DevErr::Fatal("core requires --out FILE".into()))?;
    let mut c = load_console(&opts)?;
    let mut buf = Vec::with_capacity(opts.frames * 8);
    for f in 0..opts.frames {
        let pads = pad_for_frame(f, opts.seed, opts.script);
        c.step_frame_opts(pads, opts.render_video, opts.render_audio);
        buf.extend_from_slice(&core_visible_hash(&c).to_le_bytes());
    }
    fs::write(out_path, buf)
        .map_err(|e| DevErr::Fatal(format!("failed to write {out_path}: {e}")))?;
    Ok(())
}

fn cmd_reload(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    let half = opts.frames / 2;
    let mut a = load_console(&opts)?;
    for f in 0..half {
        a.step_frame(pad_for_frame(f, opts.seed, opts.script));
    }
    let mut io = StateIo::save();
    a.state(&mut io);
    let saved = io.into_bytes();

    let mut b = load_console(&opts)?;
    let mut io = StateIo::load(saved);
    b.state(&mut io);
    if let Some(why) = io.failed() {
        return Err(DevErr::Fatal(format!("savestate load failed: {why}")));
    }

    for f in half..opts.frames {
        let pads = pad_for_frame(f, opts.seed, opts.script);
        a.step_frame(pads);
        b.step_frame(pads);
    }
    let fb_diff = a.framebuffer() != b.framebuffer();
    let ram_diff = ram_hash(&a) != ram_hash(&b);
    let audio_diff = audio_hash(&a) != audio_hash(&b);
    if fb_diff || ram_diff || audio_diff {
        return Err(DevErr::Fatal(format!(
            "reload check failed: diverged (fb={fb_diff}, ram={ram_diff}, audio={audio_diff})"
        )));
    }
    println!(
        "reload: OK (saved at frame {half}, matched through frame {}, fb={:016x})",
        opts.frames,
        fnv1a(a.framebuffer())
    );
    Ok(())
}

#[cfg(feature = "firmware")]
fn cmd_compare(args: &[String]) -> Result<(), DevErr> {
    let opts = parse_opts(args)?;
    if opts.firmware.is_none() {
        return Err("compare requires --firmware PATH".into());
    }
    let console = load_console(&opts)?;
    let ours: std::sync::Arc<[u8]> = if console.is_cd() {
        forge_ng_bios::build_cd_bios(opts.settings.region as u8).into()
    } else {
        forge_ng_bios::build_mvs_aes_bios(
            opts.settings.system == SystemMode::Mvs,
            opts.settings.region as u8,
        )
        .into()
    };
    let mut watched = compare::NeoGeoWatched { console, ours };
    let fw_opts = forge_firmware::Options {
        frames: opts.frames,
        detail: opts.detail,
        only: opts.only,
        digits: 6,
        ..forge_firmware::Options::default()
    };
    let seed = opts.seed;
    let script = opts.script;
    let report = forge_firmware::compare(
        &mut watched,
        &|f| {
            if script.is_some() || seed.is_some() {
                u32::from(pad_for_frame(f, seed, script)[0].0)
            } else {
                0
            }
        },
        &fw_opts,
    );
    print!("{}", report.text());
    Ok(())
}
