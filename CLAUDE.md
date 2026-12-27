# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Glyphwing is a native Windows live wallpaper (Rust, `windows` crate, Direct3D 11) plus an optional module that makes the Windows 11 taskbar transparent. It builds only for `x86_64-pc-windows-msvc`: `src/scene/fast.rs` uses `std::arch::x86_64`, and `build.rs` compiles HLSL and Windows resources.

## Commands

```powershell
cargo build --release                                        # glyphwing.exe and glyphwing_taskbar.dll
cargo test --workspace
cargo test -p glyphwing loops_have_no_seam                   # a single test
cargo test --release -- --ignored --nocapture                # time per frame of every scene
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p glyphwing-taskbar --features log -- -D warnings
```

CI (`.github/workflows/ci.yml`) runs the same checks with `--locked`.

If linking fails because `glyphwing_taskbar.dll` is in use, Explorer still has it loaded: the module pins itself until Explorer restarts. Build into another `CARGO_TARGET_DIR` or restart Explorer.

### Checking the picture

`glyphwing.exe --render <second> <width> <height> <scale %> <file.bmp>` draws one frame with the real renderer and does not touch the desktop. The scene is taken from `scene=` in `glyphwing.ini` next to the executable. Output is deterministic on one machine, so a refactoring that should not change the picture can be verified by comparing files byte for byte before and after.

The executable uses the GUI subsystem: it prints nothing, errors are only visible in the exit code, and PowerShell does not wait for it unless told to (`Start-Process -Wait`).

## Architecture

**Two crates, two processes.** The root crate is the program. `taskbar/` is a `cdylib` that the program loads into Explorer through XAML Diagnostics (`src/taskbar.rs`, `inject`). They share no code and talk through window messages to a hidden window. The CLSID, the `CONTROL_CLASS` window class and the `SET` message are declared in both `src/taskbar.rs` and `taskbar/src/lib.rs` and must match. The module watches the program's process handle and restores the background if the program dies.

**Main thread and render thread.** `app.rs` owns all windows, the tray icon and system events. About twice a second, and on relevant events, `App::check` compares the desktop with the current state, recreates windows if needed, and decides per monitor whether to draw. `player.rs` runs the render thread, which only touches Direct3D. The main thread changes a shared `Orders` struct through `Player::update`; a new `generation` or `scene` makes the render thread rebuild its device and swap chains. When the main thread waits for the render thread it must keep pumping messages (`wait_pumping`), because Direct3D may call into its windows.

**`App` lives in a thread-local `RefCell`.** Window messages can arrive reentrantly, so handlers use `with`, which does nothing if the state is already borrowed, and system events only set flags. Do not hold a borrow of `App`, or a pointer into it, across a call that runs its own message loop, such as the tray menu.

**Desktop layouts.** `desktop.rs` supports both the Windows 11 24H2 layout (our window sits inside `Progman`, below the icons) and the older `WorkerW` layout. The `supportedOS` entry in `app.manifest` is required for child layered windows.

**Scenes know nothing about Direct3D.** A `Scene` (`src/scene/mod.rs`) describes its glyphs and atlas rows in `look()` and fills a grid of cells in `draw(t, frame)`: `[glyph, atlas row]` plus a light color per cell. `render.rs` builds the atlas once, uploads the cells every frame, and draws two passes: glow, then the full screen. Most scenes write brightness into a `Mosaic` (`mosaic.rs`), which turns it into cells. A new scene needs a file and a line in `SCENES`; the menu, settings and tests pick it up from there. The `name` in `SCENES` is stored in users' settings.

**Scene rules enforced by tests:** a frame depends only on `t`, animation repeats seamlessly every `LOOP` (30 s), every grid size works, and there are at most 255 atlas rows. For seamless loops, use whole numbers of cycles per loop.

**Hot loops.** Code written against `Lane` in `fast.rs` runs on four numbers at once with AVX2 and FMA, or on one without them. Everything inside a `Job` must be `#[inline(always)]`, or it is compiled without AVX2. Branchless code there is deliberate.

## Constraints

- `taskbar/` runs inside Explorer, and the release profile uses `panic = "abort"`: a panic takes Explorer down. No `unwrap` and no indexing there. The vtable order, GUIDs and `repr(C)` structs in `xaml.rs` mirror the Windows SDK.
- UI elements may only be touched on Explorer's UI thread, and subscribing to the visual tree from inside `SetSite` deadlocks Explorer.
- Keep `.max(0.0).min(..)` in front of `to_int_unchecked`: unlike `clamp`, it turns NaN into zero.
- `GLOW_STEPS` in `render.rs` and `STEPS` in `shader.hlsl` must be equal, and `Params` must match the shader's constant buffer.
- With the `log` feature the taskbar module only writes the element tree to `%TEMP%\glyphwing-taskbar.log` and hides nothing.
- `.cargo/config.toml` links the C runtime statically. Setting the `RUSTFLAGS` environment variable overrides it.

## Releases

Set `version` in `Cargo.toml`, add a matching `## <version>` section to `CHANGELOG.md` (it becomes the release notes) and push the tag `v<version>`. `.github/workflows/release.yml` tests, builds and publishes the zip file, and fails if the tag, version and changelog disagree.
