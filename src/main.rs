#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Glyphwing: animated scenes made of glowing glyphs, drawn underneath the Windows desktop icons.

mod app;
mod desktop;
mod glyphs;
mod gpu;
mod occlusion;
mod player;
mod render;
mod scene;
mod settings;
mod snapshot;
mod taskbar;
mod tray;

use settings::{Settings, FPS_MAX, FPS_MIN};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut settings = Settings::load();
    let ok = match args[..] {
        [] => app::run(settings).is_ok(),
        ["--fps", n] => match n.parse::<u32>() {
            Ok(n) => {
                settings.fps = n.clamp(FPS_MIN, FPS_MAX);
                app::run(settings).is_ok()
            }
            Err(_) => false,
        },
        ["--quit"] => {
            app::quit_running();
            true
        }
        // --render <second> <width> <height> <scale, %> <file.bmp>
        ["--render", t, w, h, scale, file] => match (t.parse(), w.parse(), h.parse(), scale.parse()) {
            (Ok(t), Ok(w), Ok(h), Ok(scale)) => snapshot::save(&settings.scene, t, (w, h), scale, file).is_ok(),
            _ => false,
        },
        _ => false,
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
