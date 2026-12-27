//! Direct3D 11: the device and the swap chain of a single window.

use windows::core::{Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

#[derive(Clone)]
pub struct Gpu {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        let (mut dev, mut ctx) = (None, None);
        // Single-threaded, with no internal driver threads: the scene is tiny and does not need them.
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT
            | D3D11_CREATE_DEVICE_SINGLETHREADED
            | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                flags,
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )?;
        }
        Ok(Gpu { dev: dev.unwrap(), ctx: ctx.unwrap() })
    }

    /// Asks the driver to release the buffers used to upload textures: they are no longer needed.
    pub fn trim(&self) {
        unsafe {
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

pub struct Swap {
    chain: IDXGISwapChain2,
    pub rtv: Option<ID3D11RenderTargetView>,
    /// Signaled when the next frame can be prepared.
    pub ready: HANDLE,
}

impl Swap {
    pub fn new(gpu: &Gpu, hwnd: HWND, (w, h): (u32, u32)) -> Result<Swap> {
        unsafe {
            let dxgi: IDXGIDevice1 = gpu.dev.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let chain: IDXGISwapChain2 = factory.CreateSwapChainForHwnd(&gpu.dev, hwnd, &desc, None, None)?.cast()?;
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_WINDOW_CHANGES | DXGI_MWA_NO_ALT_ENTER);
            chain.SetMaximumFrameLatency(1)?;
            let ready = chain.GetFrameLatencyWaitableObject();
            let back: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut rtv = None;
            gpu.dev.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            Ok(Swap { chain, rtv, ready })
        }
    }

    pub fn present(&self) -> Result<()> {
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() }
    }
}

impl Drop for Swap {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.ready);
        }
    }
}
