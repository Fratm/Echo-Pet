//! PETSCII Edit: a standalone desktop editor for C64 PETSCII (.seq) screens.

mod app;
mod charset;
mod petscii;
mod screen;

use charset::{CharSet, Font};
use screen::Screen;
use std::path::PathBuf;

const USAGE: &str = "\
PETSCII Edit - create and edit C64 PETSCII (.seq) screens

USAGE:
  petscii-edit [FILE]                  open the editor (optionally with a file)

Command-line conversions (no window):
  petscii-edit --dump FILE.seq         show the stream with {CODES} spelled out
  petscii-edit --to-png IN.seq OUT.png [--zoom N] [--bg COLOR]
  petscii-edit --to-ascii IN.seq OUT.txt
  petscii-edit --to-utf8 IN.seq OUT.txt
  petscii-edit --from-text IN.txt OUT.seq [--upper] [--color COLOR]

COLOR is 0-15 (0=black, 1=white, 14=light blue ...).
Set PETSCII_CHARGEN=/path/to/chargen to use a real C64 character ROM.
";

fn font_for_cli() -> Font {
    charset::find_rom().map(|(_, f)| f).unwrap_or_else(Font::builtin)
}

fn opt_num(args: &[String], name: &str, default: usize) -> usize {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn need(args: &[String], n: usize) -> Result<(), String> {
    if args.len() < n {
        Err(format!("missing arguments\n\n{USAGE}"))
    } else {
        Ok(())
    }
}

fn run_cli(args: &[String]) -> Result<bool, String> {
    let Some(cmd) = args.first() else { return Ok(false) };
    let read = |p: &String| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let write = |p: &String, d: &[u8]| std::fs::write(p, d).map_err(|e| format!("{p}: {e}"));
    match cmd.as_str() {
        "-h" | "--help" => print!("{USAGE}"),
        "-V" | "--version" => println!("petscii-edit {}", env!("CARGO_PKG_VERSION")),
        "--dump" => {
            need(args, 2)?;
            println!("{}", screen::dump(&read(&args[1])?));
        }
        "--to-png" => {
            need(args, 3)?;
            let s = Screen::decode(&read(&args[1])?, 14);
            let bg = opt_num(args, "--bg", 0) as u8 & 15;
            s.write_png(&PathBuf::from(&args[2]), &font_for_cli(), bg, opt_num(args, "--zoom", 2))?;
        }
        "--to-ascii" => {
            need(args, 3)?;
            write(&args[2], Screen::decode(&read(&args[1])?, 14).to_ascii().as_bytes())?;
        }
        "--to-utf8" => {
            need(args, 3)?;
            write(&args[2], Screen::decode(&read(&args[1])?, 14).to_unicode().as_bytes())?;
        }
        "--from-text" => {
            need(args, 3)?;
            let text = String::from_utf8_lossy(&read(&args[1])?).into_owned();
            let set = if args.iter().any(|a| a == "--upper") { CharSet::Upper } else { CharSet::Lower };
            let color = opt_num(args, "--color", 1) as u8 & 15;
            let s = Screen::from_text(&text, set, color);
            write(&args[2], &s.encode(&screen::ExportOptions::default()))?;
        }
        c if c.starts_with("--") => return Err(format!("unknown option {c}\n\n{USAGE}")),
        _ => return Ok(false),
    }
    Ok(true)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run_cli(&args) {
        Ok(true) => return,
        Ok(false) => {}
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
    let path = args.first().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("PETSCII Edit")
            .with_app_id("petscii-edit")
            .with_inner_size([1400.0, 920.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "PETSCII Edit",
        options,
        Box::new(move |cc| Ok(Box::new(app::EditorApp::new(cc, path)))),
    ) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
