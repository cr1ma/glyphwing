//! Settings in `glyphwing.ini` next to the program, and the autostart entry in the registry.

use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;

pub const FPS_MIN: u32 = 1;
pub const FPS_MAX: u32 = 200;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub fps: u32,
    pub scene: String,
    /// The two independent parts of the program.
    pub wallpaper: bool,
    pub clear_taskbar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { fps: 30, scene: crate::scene::SCENES[0].name.into(), wallpaper: true, clear_taskbar: false }
    }
}

fn path() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_extension("ini"))
}

impl Settings {
    pub fn load() -> Settings {
        path().and_then(std::fs::read_to_string).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key.trim() {
                "fps" => {
                    if let Ok(v) = value.trim().parse::<u32>() {
                        s.fps = v.clamp(FPS_MIN, FPS_MAX)
                    }
                }
                "scene" => s.scene = value.trim().into(),
                "wallpaper" => s.wallpaper = value.trim() != "0",
                "clear_taskbar" => s.clear_taskbar = value.trim() == "1",
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::write(path()?, self.text())
    }

    fn text(&self) -> String {
        format!(
            "; frames per second, from {FPS_MIN} to {FPS_MAX}\r\nfps={}\r\nscene={}\r\n\
            ; 1 is on, 0 is off\r\nwallpaper={}\r\nclear_taskbar={}\r\n",
            self.fps, self.scene, self.wallpaper as u8, self.clear_taskbar as u8
        )
    }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("Glyphwing");

/// The quoted path of this program.
fn autostart_command() -> windows::core::Result<HSTRING> {
    Ok(HSTRING::from(format!("\"{}\"", std::env::current_exe()?.display())))
}

/// Whether autostart is enabled for this very copy of the program.
pub fn autostart() -> bool {
    let Ok(command) = autostart_command() else { return false };
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN, VALUE, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size))
            .is_ok()
            && buf[..(size as usize / 2).saturating_sub(1)] == command[..]
    }
}

pub fn set_autostart(on: bool) -> windows::core::Result<()> {
    unsafe {
        if on {
            let cmd = autostart_command()?;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                VALUE,
                REG_SZ.0,
                Some(cmd.as_ptr() as _),
                (cmd.len() as u32 + 1) * 2,
            )
            .ok()
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_clamps() {
        assert_eq!(Settings::parse("; x\r\nfps = 999\r\n").fps, 200);
        assert_eq!(Settings::parse("fps=0").fps, 1);
        assert_eq!(Settings::parse("fps=abc\nscene=octopus").fps, 30);
        assert_eq!(Settings::parse("scene=octopus").scene, "octopus");
    }

    #[test]
    fn parts_are_independent() {
        // A file without the on/off keys: the wallpaper is on, the taskbar is left alone.
        let old = Settings::parse("fps=200\r\nscene=jellyfish\r\n");
        assert!(old.wallpaper && !old.clear_taskbar);
        let s = Settings { fps: 75, scene: "jellyfish".into(), wallpaper: false, clear_taskbar: true };
        assert_eq!(Settings::parse(&s.text()), s);
    }
}
