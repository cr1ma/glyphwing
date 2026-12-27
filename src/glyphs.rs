//! Glyph rasterization with DirectWrite, done once at startup and whenever the cell size changes.

use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::*;

/// Coverage masks: one `s` x `s` square per glyph, one after another.
pub struct Masks {
    pub s: usize,
    pub data: Vec<u8>,
}

impl Masks {
    pub fn get(&self, glyph: usize, x: usize, y: usize) -> u8 {
        self.data[glyph * self.s * self.s + y * self.s + x]
    }
}

/// `size` is the font size as a fraction of the cell, `width` is the width the glyph is centered in.
pub fn rasterize(glyphs: &[char], s: usize, size: f64, width: usize) -> Result<Masks> {
    let mut out = Masks { s, data: vec![0; glyphs.len() * s * s] };
    unsafe {
        let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
        let mut fonts = None;
        factory.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.unwrap();
        let (mut index, mut exists) = (0, windows::core::BOOL(0));
        for name in [w!("Consolas"), w!("Courier New"), w!("Segoe UI")] {
            fonts.FindFamilyName(name, &mut index, &mut exists)?;
            if exists.as_bool() {
                break;
            }
        }
        let face = fonts
            .GetFontFamily(index)?
            .GetFirstMatchingFont(DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?
            .CreateFontFace()?;
        let mut fm = DWRITE_FONT_METRICS::default();
        face.GetMetrics(&mut fm);
        let em = (s as f64 * size + 0.5).floor() as f32;
        let unit = em / fm.designUnitsPerEm as f32;
        // Vertical centering: halfway between the typographic top and bottom of Consolas.
        let baseline = s as f32 * 0.5 + em * 0.243;

        let codes: Vec<u32> = glyphs.iter().map(|&c| c as u32).collect();
        let mut ids = vec![0u16; codes.len()];
        face.GetGlyphIndices(codes.as_ptr(), codes.len() as u32, ids.as_mut_ptr())?;
        for (n, id) in ids.iter().enumerate() {
            let mut gm = DWRITE_GLYPH_METRICS::default();
            face.GetDesignGlyphMetrics(id, 1, &mut gm, false)?;
            let left = width as f32 / 2.0 - gm.advanceWidth as f32 * unit / 2.0;
            let run = DWRITE_GLYPH_RUN {
                fontFace: std::mem::ManuallyDrop::new(Some(face.cast()?)),
                fontEmSize: em,
                glyphCount: 1,
                glyphIndices: id,
                ..Default::default()
            };
            let made = factory.CreateGlyphRunAnalysis(
                &run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                left,
                baseline.round(),
            );
            drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
            let analysis = made?;
            let b: RECT = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let (bw, bh) = ((b.right - b.left).max(0) as usize, (b.bottom - b.top).max(0) as usize);
            if bw * bh == 0 {
                continue;
            }
            let mut a = vec![0u8; bw * bh];
            analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &b, &mut a)?;
            for y in 0..bh {
                for x in 0..bw {
                    let (px, py) = (b.left + x as i32, b.top + y as i32);
                    if (0..s as i32).contains(&px) && (0..s as i32).contains(&py) {
                        out.data[n * s * s + py as usize * s + px as usize] = a[y * bw + x];
                    }
                }
            }
        }
    }
    Ok(out)
}
