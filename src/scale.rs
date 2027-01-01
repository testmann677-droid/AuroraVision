//! Makes the picture smaller on the graphics card with a bicubic filter. The one Windows uses is quicker but blurry.

use std::ffi::c_void;
use std::mem::transmute;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, HRESULT, PCSTR, Result, s, w};

/// SIZE is the size of the picture that comes in, RATIO how much bigger it is, and ORIGIN where in a pixel its
/// colour was measured. The filter gets wider with the ratio, so no pixel is skipped.
const SHADER: &str = "
Texture2D<float2> picture : register(t0);
static const float2 S = max(RATIO, 1);

float4 corner(uint n : SV_VertexID) : SV_Position {
    return float4(n == 1 ? 3 : -1, n == 2 ? -3 : 1, 0, 1);
}

float weight(float x) {
    x = abs(x);
    return x < 1 ? (1.4 * x - 2.4) * x * x + 1 : x < 2 ? ((-0.6 * x + 3) * x - 4.8) * x + 2.4 : 0;
}

float2 pixel(float4 p : SV_Position) : SV_Target {
    float2 at = (p.xy - 0.5 + ORIGIN) * RATIO - ORIGIN;
    int2 first = floor(at - 2 * S) + 1;
    float2 sum = 0;
    float total = 0;
    for (int y = 0; y < ceil(4 * S.y); y++) {
        for (int x = 0; x < ceil(4 * S.x); x++) {
            int2 from = first + int2(x, y);
            float k = weight((from.x - at.x) / S.x) * weight((from.y - at.y) / S.y);
            sum += k * picture.Load(int3(clamp(from, 0, SIZE - 1), 0));
            total += k;
        }
    }
    return sum / total;
}";

/// NV12 has two parts: brightness, and colour at half the size.
struct Part {
    format: DXGI_FORMAT,
    size: [u32; 2],
    source: ID3D11ShaderResourceView,
    shader: ID3D11PixelShader,
}

pub struct Scaler {
    context: ID3D11DeviceContext,
    from: [u32; 2],
    /// The picture is copied here first, because shaders may not read the ones Windows hands out.
    source: ID3D11Texture2D,
    corners: ID3D11VertexShader,
    parts: [Part; 2],
}

/// Where a texture gets drawn to, one for each part.
pub type Target = [Option<ID3D11RenderTargetView>; 2];

pub fn texture(device: &ID3D11Device, [width, height]: [u32; 2], bind: D3D11_BIND_FLAG) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: bind.0 as u32,
        ..Default::default()
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
    Ok(texture.unwrap())
}

/// The compiler is part of Windows. It only stays in memory for as long as this takes.
pub fn compile(text: &str, entry: PCSTR, kind: PCSTR) -> Result<Vec<u8>> {
    type Compile = unsafe extern "system" fn(
        *const u8, usize, PCSTR, *const c_void, *const c_void, PCSTR, PCSTR, u32, u32, *mut Option<ID3DBlob>, *mut Option<ID3DBlob>,
    ) -> HRESULT;
    unsafe {
        let library = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let compile: Compile = transmute(GetProcAddress(library, s!("D3DCompile")).ok_or_else(Error::from_thread)?);
        let (mut code, mut errors) = (None, None);
        let nothing = std::ptr::null();
        let result = compile(text.as_ptr(), text.len(), PCSTR::null(), nothing, nothing, entry, kind, 0, 0, &mut code, &mut errors);
        let done = code.as_ref().map_or(Vec::new(), |c| std::slice::from_raw_parts(c.GetBufferPointer() as *const u8, c.GetBufferSize()).to_vec());
        // They belong to the compiler, so they go first.
        drop((code, errors));
        let _ = FreeLibrary(library);
        result.ok().map(|_| done)
    }
}

impl Scaler {
    pub fn new(device: &ID3D11Device, from: [u32; 2], to: [u32; 2]) -> Result<Self> {
        let source = texture(device, from, D3D11_BIND_SHADER_RESOURCE)?;
        let part = |format, half: u32, origin: f32| -> Result<Part> {
            let (from, size) = (from.map(|n| n / half), to.map(|n| n / half));
            let ratio = [0, 1].map(|i| from[i] as f32 / size[i] as f32);
            let defines = format!(
                "#define SIZE int2({}, {})\n#define RATIO float2({:?}, {:?})\n#define ORIGIN float2({origin:?}, 0.5)\n",
                from[0], from[1], ratio[0], ratio[1]
            );
            let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 } },
            };
            let (mut view, mut shader) = (None, None);
            unsafe {
                device.CreateShaderResourceView(&source, Some(&desc), Some(&mut view))?;
                device.CreatePixelShader(&compile(&(defines + SHADER), s!("pixel"), s!("ps_5_0"))?, None, Some(&mut shader))?;
            }
            Ok(Part { format, size, source: view.unwrap(), shader: shader.unwrap() })
        };
        // Colour is measured at the left of its two pixels.
        let parts = [part(DXGI_FORMAT_R8_UNORM, 1, 0.5)?, part(DXGI_FORMAT_R8G8_UNORM, 2, 0.25)?];
        let mut corners = None;
        let code = compile(&("#define SIZE 1\n#define RATIO 1\n#define ORIGIN 0\n".to_owned() + SHADER), s!("corner"), s!("vs_5_0"))?;
        unsafe { device.CreateVertexShader(&code, None, Some(&mut corners))? };
        Ok(Scaler { context: unsafe { device.GetImmediateContext()? }, from, source, corners: corners.unwrap(), parts })
    }

    pub fn target(&self, device: &ID3D11Device, texture: &ID3D11Texture2D) -> Result<Target> {
        let mut target = [None, None];
        for (view, part) in target.iter_mut().zip(&self.parts) {
            let desc = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: part.format,
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 } },
            };
            unsafe { device.CreateRenderTargetView(texture, Some(&desc), Some(view))? };
        }
        Ok(target)
    }

    pub fn draw(&self, picture: &ID3D11Texture2D, slice: u32, target: &Target) {
        let c = &self.context;
        unsafe {
            let area = D3D11_BOX { left: 0, top: 0, front: 0, right: self.from[0], bottom: self.from[1], back: 1 };
            c.CopySubresourceRegion(&self.source, 0, 0, 0, 0, picture, slice, Some(&area));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corners, None);
            for (part, view) in self.parts.iter().zip(target) {
                let [width, height] = part.size.map(|n| n as f32);
                let whole = D3D11_VIEWPORT { Width: width, Height: height, MaxDepth: 1.0, ..Default::default() };
                c.RSSetViewports(Some(&[whole]));
                c.OMSetRenderTargets(Some(&[view.clone()]), None);
                c.PSSetShaderResources(0, Some(&[Some(part.source.clone())]));
                c.PSSetShader(&part.shader, None);
                c.Draw(3, 0);
            }
            // Lets go of the pictures, for the encoder and the next copy.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
    }
}
