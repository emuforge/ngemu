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
use ngemu_core::{Console, Pad, Region, SCREEN_HEIGHT, SCREEN_WIDTH, Settings, SystemMode};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return;
    }
    let res = match args[0].as_str() {
        "run" => cmd_run(&args[1..]),
        "calls" => cmd_calls(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "reload" => cmd_reload(&args[1..]),
        #[cfg(feature = "firmware")]
        "compare" => cmd_compare(&args[1..]),
        other => Err(format!("unknown subcommand: {other}")),
    };
    if let Err(e) = res {
        eprintln!("ngemu-dev: {e}");
        std::process::exit(1);
    }
}

fn print_usage() {
    println!(
        "Usage: ngemu-dev <command> [options] <rom-or-disc>\n\
         Commands:\n\
         \x20 run [--frames N] [--system mvs|aes] [--region jp|us|eu] [--screenshot PATH.ppm] [--no-video] [--firmware PATH] <game>\n\
         \x20 calls [--frames N] [--system mvs|aes] [--region jp|us|eu] [--firmware PATH] <game>\n\
         \x20 verify [--frames N] <game>\n\
         \x20 reload [--frames N] <game>\n\
         \x20 compare --firmware PATH [--frames N] [--detail N] [--only HEX] <game>  (requires --features firmware)"
    );
}

struct CommonOpts {
    frames: usize,
    settings: Settings,
    screenshot: Option<String>,
    render_video: bool,
    render_audio: bool,
    firmware: Option<String>,
    game: String,
    detail: usize,
    only: Option<u32>,
}

fn parse_opts(args: &[String]) -> Result<CommonOpts, String> {
    let mut opts = CommonOpts {
        frames: 300,
        settings: Settings::default(),
        screenshot: None,
        render_video: true,
        render_audio: true,
        firmware: None,
        game: String::new(),
        detail: 10,
        only: None,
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
            "--no-video" => {
                opts.render_video = false;
                opts.render_audio = false;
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
            arg if arg.starts_with('-') => return Err(format!("unknown flag: {arg}")),
            path => opts.game = path.to_string(),
        }
        i += 1;
    }
    if opts.game.is_empty() {
        return Err("missing game path".into());
    }
    Ok(opts)
}

fn load_console(opts: &CommonOpts) -> Result<Console, String> {
    let mut console = Console::new();
    console.set_settings(opts.settings);

    #[cfg(feature = "firmware")]
    if let Some(fw_path) = &opts.firmware {
        let bytes =
            fs::read(fw_path).map_err(|e| format!("failed to read firmware {fw_path}: {e}"))?;
        console.set_bios_override(bytes);
    }
    #[cfg(not(feature = "firmware"))]
    if opts.firmware.is_some() {
        return Err("--firmware requires building ngemu-dev with --features firmware".into());
    }

    let path = Path::new(&opts.game);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "cue" || ext == "chd" || Disc::is_in_zip(path) {
        let disc = Disc::open(path)?;
        console.load_cd(disc)?;
    } else {
        let bytes = fs::read(path).map_err(|e| format!("failed to read {}: {e}", opts.game))?;
        console.load_cartridge(&bytes)?;
    }
    Ok(console)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

fn write_ppm(path: &str, rgba: &[u8]) -> Result<(), String> {
    let mut out = format!("P6\n{SCREEN_WIDTH} {SCREEN_HEIGHT}\n255\n").into_bytes();
    out.reserve(SCREEN_WIDTH * SCREEN_HEIGHT * 3);
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&px[0..3]);
    }
    fs::write(path, out).map_err(|e| format!("failed to write {path}: {e}"))
}

fn cmd_run(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    let mut console = load_console(&opts)?;
    let t0 = Instant::now();
    for f in 0..opts.frames {
        // Basic attract-mode / coin+start tap at frames 120 and 180 if testing interactively.
        let mut p1 = Pad::default();
        if f == 120 {
            p1.0 |= Pad::COIN;
        } else if f == 180 {
            p1.0 |= Pad::START;
        }
        console.step_frame_opts([p1, Pad::default()], opts.render_video, opts.render_audio);
    }
    let us = t0.elapsed().as_micros();
    let fb = console.framebuffer();
    let non_black =
        fb.as_chunks::<4>().0.iter().filter(|p| p[0] > 4 || p[1] > 4 || p[2] > 4).count();
    let fb_hash = fnv1a(fb);
    let ram_hash = fnv1a(console.work_ram.as_slice());

    if let Some(shot) = &opts.screenshot {
        write_ppm(shot, fb)?;
    }
    println!(
        "title={} frames={} pc={:#08X} sr={:#06X} non_black={}/{} fb={:016x} ram={:016x} us={}",
        console.title_id(),
        opts.frames,
        console.m68k.pc,
        console.m68k.sr,
        non_black,
        SCREEN_WIDTH * SCREEN_HEIGHT,
        fb_hash,
        ram_hash,
        us
    );
    Ok(())
}

fn cmd_calls(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    let mut console = load_console(&opts)?;
    let mut counts: BTreeMap<(u32, u32), usize> = BTreeMap::new();

    for _ in 0..opts.frames {
        let end = console.begin_frame([Pad::default(); 2]);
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

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    let mut a = load_console(&opts)?;
    let mut b = load_console(&opts)?;
    for _ in 0..opts.frames {
        a.step_frame([Pad::default(); 2]);
        b.step_frame([Pad::default(); 2]);
    }
    if a.framebuffer() != b.framebuffer() || a.work_ram != b.work_ram {
        return Err("determinism check failed: two identical runs diverged".into());
    }
    println!("verify: OK ({} frames identical, fb={:016x})", opts.frames, fnv1a(a.framebuffer()));
    Ok(())
}

fn cmd_reload(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    let half = opts.frames / 2;
    let mut a = load_console(&opts)?;
    for _ in 0..half {
        a.step_frame([Pad::default(); 2]);
    }
    let mut io = StateIo::save();
    a.state(&mut io);
    let saved = io.into_bytes();

    let mut b = load_console(&opts)?;
    let mut io = StateIo::load(saved);
    b.state(&mut io);
    if let Some(why) = io.failed() {
        return Err(format!("savestate load failed: {why}"));
    }

    for _ in half..opts.frames {
        a.step_frame([Pad::default(); 2]);
        b.step_frame([Pad::default(); 2]);
    }
    if a.framebuffer() != b.framebuffer() || a.work_ram != b.work_ram {
        return Err("reload check failed: reloaded state diverged".into());
    }
    println!(
        "reload: OK (saved at frame {half}, matched through frame {}, fb={:016x})",
        opts.frames,
        fnv1a(a.framebuffer())
    );
    Ok(())
}

#[cfg(feature = "firmware")]
fn cmd_compare(args: &[String]) -> Result<(), String> {
    let opts = parse_opts(args)?;
    if opts.firmware.is_none() {
        return Err("compare requires --firmware PATH".into());
    }
    let console = load_console(&opts)?;
    let ours = if console.is_cd() {
        ng_bios::build_cd_bios(opts.settings.region as u8)
    } else {
        ng_bios::build_mvs_aes_bios(
            opts.settings.system == SystemMode::Mvs,
            opts.settings.region as u8,
        )
    };
    let mut watched = compare::NeoGeoWatched { console, ours };
    let fw_opts = forge_firmware::Options {
        frames: opts.frames,
        detail: opts.detail,
        only: opts.only,
        digits: 6,
        ..forge_firmware::Options::default()
    };
    let report = forge_firmware::compare(&mut watched, &|_| 0, &fw_opts);
    print!("{}", report.text());
    Ok(())
}
