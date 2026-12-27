//! Embeds the manifest, the icon and the version information, and precompiles the shaders, so the HLSL compiler is not needed at run time.
use std::{env, fs, path::Path};
use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob};

fn main() {
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=src/shader.hlsl");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{root}\\app.manifest");
    // Look for DLLs in System32 only, so that a file planted next to the program is never loaded.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "Glyphwing")
        .set("FileDescription", "Glyphwing live wallpaper")
        .set("OriginalFilename", "glyphwing.exe")
        .set("LegalCopyright", "Copyright (c) 2026 Oleksandr. MIT License.")
        .compile()
        .unwrap();

    let src = fs::read(Path::new(&root).join("src/shader.hlsl")).unwrap();
    let out = env::var("OUT_DIR").unwrap();
    compile(&src, s!("vs_main"), s!("vs_4_0"), &Path::new(&out).join("vs.cso"));
    compile(&src, s!("ps_main"), s!("ps_4_0"), &Path::new(&out).join("ps.cso"));
    compile(&src, s!("ps_glow"), s!("ps_4_0"), &Path::new(&out).join("glow.cso"));
}

fn compile(src: &[u8], entry: PCSTR, target: PCSTR, out: &Path) {
    unsafe {
        let (mut code, mut err): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
        let r = D3DCompile(
            src.as_ptr() as _,
            src.len(),
            s!("shader.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_WARNINGS_ARE_ERRORS,
            0,
            &mut code,
            Some(&mut err),
        );
        if r.is_err() {
            let msg = err.map(|b| {
                String::from_utf8_lossy(std::slice::from_raw_parts(
                    b.GetBufferPointer() as *const u8,
                    b.GetBufferSize(),
                ))
                .into_owned()
            });
            panic!("HLSL: {}", msg.unwrap_or_default());
        }
        let b = code.unwrap();
        fs::write(out, std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).unwrap();
    }
}
