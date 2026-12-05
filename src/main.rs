//! HardPlayer — a light, fast modular media player.
//!
//! Rust + Slint for the UI, libmpv for playback, yt-dlp for YouTube and
//! ffmpeg for the converter suite.  The original Python/PyQt and C++ sources
//! remain in the repository for reference.

mod app;
mod config;
mod convert;
mod mpv;
mod mpris;
mod youtube;
mod yt_manager;

slint::include_modules!();

use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

use app::{Cli, Core};

fn main() {
    let cli = parse_cli();

    let ui = match MainWindow::new() {
        Ok(ui) => ui,
        Err(error) => {
            eprintln!("[hardplayer] could not create the window: {error}");
            std::process::exit(1);
        }
    };

    let core = match Core::new(ui.clone_strong(), cli) {
        Ok(core) => Rc::new(RefCell::new(core)),
        Err(error) => {
            eprintln!("[hardplayer] could not initialise libmpv: {error}");
            std::process::exit(1);
        }
    };

    app::install(&core);

    if let Err(error) = ui.show() {
        eprintln!("[hardplayer] could not show the window: {error}");
    }
    core.borrow_mut().start_cli();

    let result = ui.run();
    core.borrow_mut().shutdown();
    drop(ui);
    drop(core);

    if let Err(error) = result {
        eprintln!("[hardplayer] event loop error: {error}");
        std::process::exit(1);
    }
}

fn parse_cli() -> Cli {
    let mut cli = Cli::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "HardPlayer {}\n\n\
                     Usage: hardplayer [OPTIONS] [PATH]\n\n\
                     Arguments:\n  \
                       PATH                 Local media file, YouTube URL or search text\n\n\
                     Options:\n  \
                       --device <DEVICE>    cpu, intel, amd, nvidia, old_nvidia\n  \
                       --quality <QUALITY>  best, 1080p, 720p, 480p, audio\n  \
                       -search, --search    Treat PATH as a YouTube search query\n  \
                       -h, --help           Show this help\n  \
                       -V, --version        Show the version",
                    env!("CARGO_PKG_VERSION")
                );
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("HardPlayer {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-search" | "--search" => cli.search = true,
            "-device" | "--device" => {
                if let Some(value) = args.next() {
                    if matches!(value.as_str(), "cpu" | "intel" | "amd" | "nvidia" | "old_nvidia") {
                        cli.device = Some(value);
                    }
                }
            }
            "-quality" | "--quality" => {
                if let Some(value) = args.next() {
                    if matches!(
                        value.as_str(),
                        "best" | "2160p" | "1440p" | "1080p" | "720p" | "480p" | "360p" | "audio"
                    ) {
                        cli.quality = Some(value);
                    }
                }
            }
            other if other.starts_with('-') => {
                // Ignore unknown flags (Qt/GTK environment flags are sometimes
                // forwarded by desktop launchers).
            }
            other => cli.path = Some(other.to_owned()),
        }
    }
    cli
}
