//! Draws the grid of a scene onto a surface of the required size.

use crate::glyphs::{self, Masks};
use crate::gpu::Gpu;
use crate::scene::fast::{Job, Lane};
use crate::scene::{self, rnd, Frame, Look, Scene, DARK};
use windows::core::Result;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// Glow image samples per cell side. The shader uses the same number.
const GLOW_STEPS: usize = 2;

/// Objects shared by all monitors.
pub struct Pipeline {
    gpu: Gpu,
    paint: ID3D11PixelShader,
    glow: ID3D11PixelShader,
}

struct Tex {
    tex: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
    pitch: u32,
}

#[repr(C)]
struct Params {
    base: [f32; 4],
    halo: [f32; 4],
    grid_tile: [f32; 4],
    grid_ink: [f32; 4],
    screen: [f32; 2],
    grid: [f32; 2],
    cell: u32,
    tile: u32,
    shrunk_size: [f32; 2],
    level: [[f32; 4]; 3],
}

/// A scene on one monitor with all of its textures.
pub struct Stage {
    size: (u32, u32),
    scene: Box<dyn Scene>,
    frame: Frame,
    params: Option<ID3D11Buffer>,
    cells: Tex,
    /// Glow: three downscaled copies of the grid, and the image the first pass combines them into.
    shrunk: Shrunk,
    levels: Tex,
    glow: Option<ID3D11RenderTargetView>,
    glow_size: (u32, u32),
    /// Everything the second pass reads, in shader register order.
    views: [Option<ID3D11ShaderResourceView>; 5],
}

impl Pipeline {
    pub fn new(gpu: &Gpu) -> Result<Pipeline> {
        unsafe {
            let (mut vs, mut paint, mut glow, mut smooth) = (None, None, None, None);
            gpu.dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")), None, Some(&mut vs))?;
            gpu.dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")), None, Some(&mut paint))?;
            gpu.dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/glow.cso")), None, Some(&mut glow))?;
            gpu.dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut smooth),
            )?;
            // This never changes, so it is set once rather than every frame.
            gpu.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            gpu.ctx.VSSetShader(vs.as_ref(), None);
            gpu.ctx.PSSetSamplers(0, Some(&[smooth]));
            Ok(Pipeline { gpu: gpu.clone(), paint: paint.unwrap(), glow: glow.unwrap() })
        }
    }

    fn texture(&self, w: usize, h: usize, format: DXGI_FORMAT, bpp: usize, data: Option<&[u8]>) -> Result<Tex> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w as u32,
                Height: h as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: if data.is_some() { D3D11_USAGE_IMMUTABLE } else { D3D11_USAGE_DEFAULT },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let pitch = (w * bpp) as u32;
            let init = data.map(|d| {
                assert_eq!(d.len(), w * h * bpp);
                D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr() as _, SysMemPitch: pitch, SysMemSlicePitch: 0 }
            });
            let (mut tex, mut view) = (None, None);
            self.gpu.dev.CreateTexture2D(&desc, init.as_ref().map(|i| i as *const _), Some(&mut tex))?;
            let tex = tex.unwrap();
            self.gpu.dev.CreateShaderResourceView(&tex, None, Some(&mut view))?;
            Ok(Tex { tex, view, pitch })
        }
    }

    pub fn stage(&self, scene: &str, (w, h): (u32, u32), dpi: u32) -> Result<Stage> {
        // The cell size follows the screen area, within limits given in 96 DPI pixels.
        let d = (dpi as f64 / 96.0).min(2.5);
        let s = scene::round_half_up(((w as f64 * h as f64).sqrt() / 118.0).clamp(5.5 * d, 24.0 * d)) as usize;
        let gap = scene::round_half_up(s as f64 * 0.09).max(1.0) as usize;
        let (cw, ch) = ((w as usize).div_ceil(s), (h as usize).div_ceil(s));

        let scene = scene::create(scene, cw, ch);
        let look = scene.look();
        let masks = look
            .glyphs
            .iter()
            .map(|g| glyphs::rasterize(&g.chars, s, g.size, if g.in_tile { s - gap } else { s }))
            .collect::<Result<Vec<_>>>()?;
        let n = look.glyphs[0].chars.len();
        let columns = look.glyphs.iter().map(|g| g.chars.len()).max().unwrap();

        let back: Vec<u8> = (0..ch as i32)
            .flat_map(|y| {
                (0..cw as i32).flat_map(move |x| {
                    let q = rnd(x * 7 + 1, y * 13 + 5);
                    [(q * 255.0).round() as u8, if q > 0.62 { ((q * 997.0) as usize % n) as u8 } else { 255 }]
                })
            })
            .collect();

        let mut strip = vec![0u8; n * s * s];
        for (g, y, x) in (0..n).flat_map(|g| (0..s).flat_map(move |y| (0..s).map(move |x| (g, y, x)))) {
            strip[y * n * s + g * s + x] = masks[0].get(g, x, y);
        }

        let shrunk = Shrunk::new((cw, ch));
        let rgb = |c: scene::Rgb| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
        let params = Params {
            base: rgb(look.base),
            halo: rgb(look.halo),
            grid_tile: rgb(look.grid_tile),
            grid_ink: rgb(look.grid_ink),
            screen: [w as f32, h as f32],
            grid: [cw as f32, ch as f32],
            cell: s as u32,
            tile: (s - gap) as u32,
            shrunk_size: [shrunk.size.0 as f32, shrunk.size.1 as f32],
            level: std::array::from_fn(|i| {
                let l = &shrunk.levels[i];
                [l.to.0 as f32, l.to.1 as f32, l.row as f32, 0.0]
            }),
        };
        let mut buf = None;
        unsafe {
            self.gpu.dev.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Params>() as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA { pSysMem: &params as *const _ as _, ..Default::default() }),
                Some(&mut buf),
            )?;
        }
        let cells = self.texture(cw, ch, DXGI_FORMAT_R8G8_UINT, 2, None)?;
        let back = self.texture(cw, ch, DXGI_FORMAT_R8G8_UINT, 2, Some(&back))?;
        let atlas = self.texture(
            columns * s,
            look.rows.len() * s,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4,
            Some(&atlas(&look, &masks, columns, gap)),
        )?;
        let masks = self.texture(n * s, s, DXGI_FORMAT_R8_UNORM, 1, Some(&strip))?;
        let glow_size = ((cw * GLOW_STEPS) as u32 + 1, (ch * GLOW_STEPS) as u32 + 1);
        let (glow, glow_view) = self.target(glow_size)?;
        Ok(Stage {
            size: (w, h),
            levels: self.texture(shrunk.size.0, shrunk.size.1, DXGI_FORMAT_R8G8B8A8_UNORM, 4, None)?,
            views: [cells.view.clone(), glow_view, back.view, atlas.view, masks.view],
            frame: Frame::new(cw, ch),
            params: buf,
            scene,
            cells,
            shrunk,
            glow,
            glow_size,
        })
    }

    /// An image that is drawn to and then read from. Ten bits per color keep gradients free of banding.
    fn target(&self, (w, h): (u32, u32)) -> Result<(Option<ID3D11RenderTargetView>, Option<ID3D11ShaderResourceView>)> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R10G10B10A2_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                ..Default::default()
            };
            let (mut tex, mut rtv, mut view) = (None, None, None);
            self.gpu.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let tex = tex.unwrap();
            self.gpu.dev.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            self.gpu.dev.CreateShaderResourceView(&tex, None, Some(&mut view))?;
            Ok((rtv, view))
        }
    }

    /// Computes the scene frame for the moment `t` and draws it into `target`.
    pub fn draw(&self, st: &mut Stage, t: f64, target: &Option<ID3D11RenderTargetView>) {
        st.scene.draw(t, &mut st.frame);
        st.shrunk.fill(&st.frame.light);
        unsafe {
            let ctx = &self.gpu.ctx;
            let upload = |t: &Tex, data: *const u8| ctx.UpdateSubresource(&t.tex, 0, None, data as _, t.pitch, 0);
            upload(&st.cells, st.frame.cells.as_ptr() as _);
            upload(&st.levels, st.shrunk.px.as_ptr() as _);
            let pass = |to: &Option<ID3D11RenderTargetView>,
                        (w, h): (u32, u32),
                        shader: &ID3D11PixelShader,
                        views: &[Option<ID3D11ShaderResourceView>]| {
                ctx.OMSetRenderTargets(Some(std::slice::from_ref(to)), None);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: w as f32,
                    Height: h as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
                ctx.PSSetShader(shader, None);
                ctx.PSSetShaderResources(0, Some(views));
                ctx.Draw(3, 0);
            };
            ctx.PSSetConstantBuffers(0, Some(std::slice::from_ref(&st.params)));
            pass(&st.glow, st.glow_size, &self.glow, std::slice::from_ref(&st.levels.view));
            pass(target, st.size, &self.paint, &st.views);
        }
    }

    /// Draws a single frame into memory: BGRA rows, top to bottom.
    pub fn snapshot(&self, st: &mut Stage, t: f64) -> Result<Vec<u8>> {
        unsafe {
            let (w, h) = st.size;
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let (mut tex, mut copy, mut rtv) = (None, None, None);
            self.gpu.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            self.gpu.dev.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let (tex, copy) = (tex.unwrap(), copy.unwrap());
            self.gpu.dev.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            self.draw(st, t, &rtv);
            self.gpu.ctx.CopyResource(&copy, &tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.gpu.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let out = (0..h)
                .flat_map(|y| {
                    let row = (map.pData as *const u8).add((y * map.RowPitch) as usize);
                    std::slice::from_raw_parts(row, w as usize * 4).iter().copied()
                })
                .collect();
            self.gpu.ctx.Unmap(&copy, 0);
            Ok(out)
        }
    }
}

/// Scene tiles: every glyph in every row style. The color is premultiplied by alpha.
fn atlas(look: &Look, masks: &[Masks], n: usize, gap: usize) -> Vec<u8> {
    let s = masks[0].s;
    let mut out = vec![0u8; n * s * look.rows.len() * s * 4];
    for (l, row) in look.rows.iter().enumerate() {
        for g in 0..look.glyphs[row.set].chars.len() {
            for y in 0..s {
                for x in 0..s {
                    let tile = if x < s - gap && y < s - gap { row.tile.1 } else { 0.0 };
                    let ink = row.ink.1 * masks[row.set].get(g, x, y) as f64 / 255.0;
                    let o = ((l * s + y) * n * s + g * s + x) * 4;
                    for c in 0..3 {
                        let v = row.tile.0[c] as f64 * tile * (1.0 - ink) + row.ink.0[c] as f64 * ink;
                        out[o + c] = v.round() as u8;
                    }
                    out[o + 3] = ((tile * (1.0 - ink) + ink) * 255.0).round() as u8;
                }
            }
        }
    }
    out
}

/// Copies of the cell light scaled down 2, 4 and 8 times, each one made from the previous one.
/// They sit in one image, one below another, so that a single call uploads them to the GPU.
struct Shrunk {
    size: (usize, usize),
    levels: [Level; 3],
    px: Vec<[u8; 4]>,
    /// Scratch: two neighboring rows blended vertically.
    mixed: Vec<[u16; 4]>,
}

struct Level {
    from_w: usize,
    to: (usize, usize),
    /// Row of the shared image where this copy starts.
    row: usize,
    /// For every column/row: first neighbor, second neighbor, weight of the second (0..256).
    xs: Vec<(u32, u32, u32)>,
    ys: Vec<(u32, u32, u32)>,
}

impl Shrunk {
    fn new(cells: (usize, usize)) -> Shrunk {
        let axis = |from: usize, to: usize| {
            (0..to)
                .map(|i| {
                    let p = ((i as f64 + 0.5) * from as f64 / to as f64 - 0.5).clamp(0.0, (from - 1) as f64);
                    let a = p as usize;
                    (a as u32, (a + 1).min(from - 1) as u32, ((p - a as f64) * 256.0).round() as u32)
                })
                .collect()
        };
        let (mut from, mut row) = (cells, 0);
        let levels = [2, 4, 8].map(|k| {
            let to = (cells.0.div_ceil(k), cells.1.div_ceil(k));
            let l = Level { from_w: from.0, to, row, xs: axis(from.0, to.0), ys: axis(from.1, to.1) };
            (from, row) = (to, row + to.1);
            l
        });
        let size = (levels[0].to.0, row);
        Shrunk { size, levels, px: vec![DARK; size.0 * size.1], mixed: vec![[0; 4]; cells.0] }
    }

    fn fill(&mut self, light: &[[u8; 4]]) {
        struct Fill<'a>(&'a mut Shrunk, &'a [[u8; 4]]);
        impl Job for Fill<'_> {
            #[inline(always)]
            fn go<V: Lane>(self) {
                let w = self.0.size.0;
                for (i, l) in self.0.levels.iter().enumerate() {
                    let (done, rest) = self.0.px.split_at_mut(l.row * w);
                    // The copies are narrower than the shared image, so their rows are `w` apart.
                    let (src, step) =
                        if i == 0 { (self.1, l.from_w) } else { (&done[(l.row - self.0.levels[i - 1].to.1) * w..], w) };
                    l.shrink(src, step, rest, w, &mut self.0.mixed);
                }
            }
        }
        Fill(self, light).run();
    }
}

impl Level {
    #[inline(always)]
    fn shrink(&self, src: &[[u8; 4]], step: usize, out: &mut [[u8; 4]], out_step: usize, mixed: &mut [[u16; 4]]) {
        let mixed = &mut mixed[..self.from_w];
        for (&(y0, y1, wy), out) in self.ys.iter().zip(out.chunks_mut(out_step)) {
            let (a, b) = (&src[y0 as usize * step..][..self.from_w], &src[y1 as usize * step..][..self.from_w]);
            let (up, down) = ((256 - wy) as u16, wy as u16);
            for ((m, &a), &b) in mixed.as_flattened_mut().iter_mut().zip(a.as_flattened()).zip(b.as_flattened()) {
                *m = a as u16 * up + b as u16 * down;
            }
            for (out, &(x0, x1, wx)) in out.iter_mut().zip(&self.xs) {
                let (a, b) = (mixed[x0 as usize], mixed[x1 as usize]);
                // Almost the entire grid emits no light.
                if (a[0] | a[1] | a[2] | b[0] | b[1] | b[2]) == 0 {
                    *out = DARK;
                    continue;
                }
                for c in 0..4 {
                    out[c] = ((a[c] as u32 * (256 - wx) + b[c] as u32 * wx + (1 << 15)) >> 16) as u8;
                }
            }
        }
    }
}
