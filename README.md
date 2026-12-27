<img src="assets/icon.png" width="96" alt="">

# Glyphwing

Live wallpaper for Windows made of glowing glyphs. Seven animated scenes play underneath your desktop icons, drawn natively with Direct3D 11: no browser, no video files.

![Butterflies](docs/scenes/butterflies.png)

Glyphwing has two independent features, and you can switch each one on or off:

- **Live wallpaper**: an animated scene behind the desktop icons, on every monitor.
- **Transparent taskbar** (Windows 11 only): removes the taskbar background on every monitor.

## Scenes

| | |
|---|---|
| ![Jellyfish](docs/scenes/jellyfish.png)<br>**Jellyfish** | ![Starfall](docs/scenes/starfall.png)<br>**Starfall**: burning comets in a night sky |
| ![Northern lights](docs/scenes/aurora.png)<br>**Northern lights** above a forest and a lake | ![Koi pond](docs/scenes/koi.png)<br>**Koi pond** with water lilies and glints |
| ![Neon city](docs/scenes/city.png)<br>**Neon city**: rain, signs, windows and cars | ![Galaxy](docs/scenes/galaxy.png)<br>**Galaxy**: a slowly rotating spiral |

The default scene is **Butterflies**, shown at the top.

## Download

1. Download the zip file from the [latest release](https://github.com/cr1ma/glyphwing/releases/latest).
2. Extract it to a permanent folder that you can write to, for example `Documents\Glyphwing`. Keep the EXE and the DLL together.
3. Run `glyphwing.exe` and click the blue butterfly next to the clock.

The program needs 64-bit (x86-64) Windows and a graphics card with Direct3D 10 or later. Nothing else has to be installed.

The program is not code-signed, so Windows SmartScreen may show a warning on first start. Release files are built by [GitHub Actions](.github/workflows/release.yml) from the source in this repository.

## Build

You need:

- [Rust](https://rustup.rs), stable, `x86_64-pc-windows-msvc`
- Visual Studio 2022 or its Build Tools with the "Desktop development with C++" workload (linker and Windows SDK)

```powershell
cargo build --release
```

This creates `glyphwing.exe` and `glyphwing_taskbar.dll` in `target\release`. You can move them anywhere, as long as they stay together. The DLL is only needed for the transparent taskbar.

If the build reports that the DLL is in use, Explorer is still holding it. Restart Explorer from Task Manager and build again.

## Use

Run `glyphwing.exe`. A blue butterfly appears next to the clock. Windows may hide it behind the `^` arrow. Click it to open the menu:

| Item | What it does | Default |
|---|---|---|
| **Live wallpaper** | Switches the wallpaper on or off | On |
| **Transparent taskbar** | Switches the taskbar background off or on | Off |
| **Pause** | Freezes the picture and stops rendering | |
| **Scene** | Selects a scene | Butterflies |
| **Frames per second** | From 15 to 200, never above the monitor's refresh rate | 30 |
| **Start with Windows** | Starts this copy of the program at sign-in. Enable it again if you move the program | Off |
| **Exit** | Closes the program | |

Animation stops by itself on a monitor whose work area is completely covered by windows, and everywhere while the PC is locked or the screen is off.

### Command line

| Command | What it does |
|---|---|
| `glyphwing.exe --fps 75` | Starts with a different frame rate. It is saved only if you then change a setting in the menu |
| `glyphwing.exe --quit` | Closes the running copy |
| `glyphwing.exe --render 11 1920 1080 100 frame.bmp` | Saves one frame of the selected scene: second, width, height, display scale in percent, file |

### Settings

Settings are stored in `glyphwing.ini` next to the program. The file appears after the first change in the menu. Restart the program after editing it by hand.

| Key | Values |
|---|---|
| `fps` | `1` to `200` |
| `scene` | `butterflies`, `jellyfish`, `starfall`, `aurora`, `koi`, `city`, `galaxy` |
| `wallpaper` | `1` or `0` |
| `clear_taskbar` | `1` or `0` |

## What it changes on your system

- **No network access and no administrator rights.** Glyphwing contains no networking code.
- **Files:** it writes only `glyphwing.ini` next to the program, plus the image you ask for with `--render`.
- **Registry:** "Start with Windows" adds a single `Glyphwing` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Switching it off removes the value.
- **Your wallpaper:** it is never modified, only covered. It is back as soon as you exit.
- **Explorer:** the transparent taskbar loads a DLL into the Explorer process, as described below. If you never enable this feature, nothing is loaded.

### How the transparent taskbar works

Explorer draws the taskbar background itself, and it cannot be removed from outside. Glyphwing therefore asks Explorer to load a small module through XAML Diagnostics, a Windows mechanism for inspecting user interfaces. The module hides the two background rectangles and changes nothing else. The background returns when you switch the feature off, exit, or even if the program crashes. The module then stays idle in Explorer's memory until Explorer restarts.

- Security software may flag loading a DLL into Explorer. The source of the module is in [`taskbar/`](taskbar/src/lib.rs).
- Do not combine it with TranslucentTB: both programs change the same background.
- A major Windows update can change the taskbar and break this feature until the module is updated.
- The wallpaper is paused under a maximized window, so a still frame shows through the taskbar.

## Uninstall

1. Switch off **Start with Windows** in the menu, then choose **Exit**.
2. If you used the transparent taskbar, sign out and back in, or restart Explorer from Task Manager. Until then Explorer keeps the DLL open.
3. Delete the folder.

## Development

```powershell
cargo test
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo fmt --all --check
```

| File | Purpose |
|---|---|
| `src/app.rs` | Main thread: windows, system events, deciding whether to draw |
| `src/desktop.rs` | The place below the icons, in the new and the old desktop layout |
| `src/occlusion.rs` | Whether windows cover the desktop |
| `src/player.rs` | Render thread and frame pacing |
| `src/render.rs`, `src/shader.hlsl`, `src/gpu.rs` | Direct3D: grid, background, tiles, glow |
| `src/glyphs.rs` | Glyph rasterization with DirectWrite |
| `src/scene/` | Scenes |
| `src/scene/fast.rs` | Math on four cells at once (AVX2), or one at a time without it |
| `src/tray.rs`, `src/settings.rs` | Menu, settings, autostart |
| `src/snapshot.rs` | Saving a frame with `--render` |
| `src/taskbar.rs`, `taskbar/` | Transparent taskbar: loading the module, and the module itself |

### Adding a scene

1. Create a file in `src/scene/` and implement `Scene`. `look()` returns the glyphs, tile colors and background. `draw(t, frame)` picks a glyph, an atlas row and a glow color for every cell.
2. Add a line to `SCENES` in `src/scene/mod.rs`. The scene then appears in the menu by itself.

Shared building blocks:

- `mosaic.rs` has tiles, pollen and diagonal flight. See the butterflies and jellyfish for examples.
- `Mosaic::with` takes several palettes. See `koi.rs`.
- `sky.rs` has stars and smooth noise.

Animations must repeat seamlessly every 30 seconds and depend only on time. The tests check both.

### When a Windows update breaks the taskbar

Build the module with logging. This variant writes the taskbar's element tree to `%TEMP%\glyphwing-taskbar.log` and hides nothing:

```powershell
cargo build --release -p glyphwing-taskbar --features log
```

### Publishing a release

1. Update `version` in `Cargo.toml` and add a section to `CHANGELOG.md`.
2. Push a tag with the same version, for example `v0.1.0`. GitHub Actions builds the program and publishes the release.

## License

[MIT](LICENSE). Licenses of the libraries used are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
