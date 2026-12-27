//! `--render`: a single frame saved as BMP by the same code that draws the wallpaper.

use crate::{gpu::Gpu, render::Pipeline};
use std::error::Error;
use std::ops::RangeInclusive;

/// Image sides in pixels. The upper limit is the largest Direct3D 11 texture.
const SIDE: RangeInclusive<u32> = 64..=16384;
/// Display scaling in percent, the range Windows itself allows.
const SCALE: RangeInclusive<u32> = 100..=500;

pub fn save(scene: &str, t: f64, size: (u32, u32), scale: u32, path: &str) -> Result<(), Box<dyn Error>> {
    if !t.is_finite() || !SIDE.contains(&size.0) || !SIDE.contains(&size.1) || !SCALE.contains(&scale) {
        return Err("time, size or scale is out of range".into());
    }
    let dpi = scale * 96 / 100;
    let pipe = Pipeline::new(&Gpu::new()?)?;
    let px = pipe.snapshot(&mut pipe.stage(scene, size, dpi)?, t)?;
    let mut f = Vec::with_capacity(54 + px.len());
    f.extend(b"BM");
    f.extend((54 + px.len() as u32).to_le_bytes());
    f.extend([0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
    f.extend((size.0 as i32).to_le_bytes());
    f.extend((-(size.1 as i32)).to_le_bytes()); // negative height: rows go top to bottom
    f.extend([1, 0, 32, 0]);
    f.extend([0u8; 24]);
    f.extend(px);
    std::fs::write(path, f)?;
    Ok(())
}
