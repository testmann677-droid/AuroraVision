//! Copies the screen the older way, desktop duplication. Windows 10 draws a yellow border around a screen that is captured
//! the newer way and has no switch for it. Here the mouse is not part of the picture, so it is drawn on it.

use crate::scale::compile;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::core::{Error, Interface, Result, s};

/// One triangle over the whole viewport, which is where the mouse is.
const SHADER: &str = "
Texture2D shape : register(t0);
struct Corner { float4 at : SV_Position; float2 part : PART; };

Corner corner(uint n : SV_VertexID) {
    float2 part = float2(n == 1 ? 2 : 0, n == 2 ? 2 : 0);
    Corner c = { float4(part.x * 2 - 1, 1 - part.y * 2, 0, 1), part };
    return c;
}

float4 pixel(Corner c) : SV_Target {
    float2 size;
    shape.GetDimensions(size.x, size.y);
    return shape.Load(int3(c.part * size, 0));
}";

pub struct Duplicate {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    monitor: HMONITOR,
    /// None while Windows doesn't allow it, such as when it asks for a password.
    source: Option<IDXGIOutputDuplication>,
    tries: u32,
    /// Why Windows didn't give the screen back the last time.
    refused: Option<Error>,
    /// How many times in a row a picture failed with an invalid call.
    invalid: u32,
    pub width: u32,
    pub height: u32,
    /// The screen with the mouse on it.
    pub picture: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    mouse: Mouse,
    with_mouse: bool,
}

pub enum Next {
    /// The picture is another one than before.
    New,
    Same,
    /// Only the mouse moved.
    Mouse,
    /// The screen has another size now.
    Changed,
}

impl Duplicate {
    /// Fails when the screen is on another graphics card or turned to its side. The newer way can do both.
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, monitor: HMONITOR, with_mouse: bool) -> Result<Self> {
        unsafe {
            let source = open(device, monitor)?;
            let desc = source.GetDesc();
            if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED {
                return Err(E_NOTIMPL.into());
            }
            let (width, height) = (desc.ModeDesc.Width, desc.ModeDesc.Height);
            let picture = texture(device, width, height, D3D11_BIND_RENDER_TARGET, None)?;
            let mut target = None;
            device.CreateRenderTargetView(&picture, None, Some(&mut target))?;
            Ok(Duplicate {
                device: device.clone(),
                context: context.clone(),
                monitor,
                source: Some(source),
                tries: 0,
                refused: None,
                invalid: 0,
                width,
                height,
                picture,
                target: target.unwrap(),
                mouse: Mouse::new(device)?,
                with_mouse,
            })
        }
    }

    /// Never waits. Lost access is normal: a game went fullscreen, or the PC was locked. The last picture stays until it is back.
    pub fn next(&mut self) -> Result<Next> {
        match self.look() {
            // Seen once on Windows 10 around a change of the screen mode. Asking for the screen again is enough, but not forever.
            Err(e) if e.code() == DXGI_ERROR_INVALID_CALL && self.invalid < 5 => {
                self.invalid += 1;
                (self.source, self.tries) = (None, 0);
                Ok(Next::Same)
            }
            Ok(next) => {
                if self.source.is_some() && !matches!(next, Next::Same) {
                    self.invalid = 0;
                }
                Ok(next)
            }
            e => e,
        }
    }

    fn look(&mut self) -> Result<Next> {
        unsafe {
            let Some(source) = self.source.clone() else {
                // About four times a second.
                self.tries += 1;
                if self.tries % 15 == 0 {
                    match open(&self.device, self.monitor) {
                        Ok(source) => {
                            let desc = source.GetDesc();
                            if (desc.ModeDesc.Width, desc.ModeDesc.Height) != (self.width, self.height) {
                                return Ok(Next::Changed);
                            }
                            (self.source, self.refused) = (Some(source), None);
                        }
                        Err(e) => self.refused = Some(e),
                    }
                }
                return Ok(Next::Same);
            };
            let (mut info, mut screen) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match source.AcquireNextFrame(0, &mut info, &mut screen) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(Next::Same),
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    // The first try is right away.
                    (self.source, self.tries) = (None, 14);
                    return Ok(Next::Same);
                }
                Err(e) => return Err(e),
            }
            // Windows wants the picture back whatever happens here.
            let result = self.take(&source, &info, screen);
            // Right away: Windows collects the next one only after this, and asked too late every second one is missing.
            let _ = source.ReleaseFrame();
            result
        }
    }

    /// Lets go of the screen and asks for it again with the next picture.
    pub fn renew(&mut self) {
        (self.source, self.tries) = (None, 14);
    }

    /// For the log, when no new pictures come.
    pub fn trouble(&self) -> String {
        match (&self.refused, &self.source) {
            (Some(e), None) => format!("{} ({:#010x})", e.message(), e.code().0),
            (None, None) => "the screen was lost".into(),
            _ => "no new pictures".into(),
        }
    }

    fn take(&mut self, source: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, screen: Option<IDXGIResource>) -> Result<Next> {
        unsafe {
            if info.LastMouseUpdateTime != 0 {
                self.mouse.visible = info.PointerPosition.Visible.as_bool();
                self.mouse.at = info.PointerPosition.Position;
            }
            if info.PointerShapeBufferSize > 0 {
                let mut data = vec![0u8; info.PointerShapeBufferSize as usize];
                let (mut needed, mut about) = (0, DXGI_OUTDUPL_POINTER_SHAPE_INFO::default());
                source.GetFramePointerShape(data.len() as u32, data.as_mut_ptr() as _, &mut needed, &mut about)?;
                self.mouse.load(&self.device, &about, &data)?;
            }
            let screen: ID3D11Texture2D = screen.ok_or_else(|| Error::from(E_POINTER))?.cast()?;
            self.context.CopyResource(&self.picture, &screen);
            if self.with_mouse && self.mouse.visible {
                self.mouse.draw(&self.context, &self.target);
            }
            Ok(match () {
                _ if info.LastPresentTime != 0 => Next::New,
                _ if info.LastMouseUpdateTime != 0 => Next::Mouse,
                _ => Next::Same,
            })
        }
    }
}

/// Looks the monitor up every time: after a game changed the screen, the old entry may not work anymore.
fn open(device: &ID3D11Device, monitor: HMONITOR) -> Result<IDXGIOutputDuplication> {
    unsafe {
        let card = device.cast::<IDXGIDevice>()?.GetAdapter()?;
        let mut n = 0;
        loop {
            let output = card.EnumOutputs(n)?;
            if output.GetDesc()?.Monitor == monitor {
                return output.cast::<IDXGIOutput1>()?.DuplicateOutput(device);
            }
            n += 1;
        }
    }
}

pub fn texture(device: &ID3D11Device, width: u32, height: u32, bind: D3D11_BIND_FLAG, pixels: Option<&[u32]>) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: bind.0 as u32,
        ..Default::default()
    };
    let data = pixels.map(|p| D3D11_SUBRESOURCE_DATA { pSysMem: p.as_ptr() as _, SysMemPitch: width * 4, ..Default::default() });
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, data.as_ref().map(|d| d as _), Some(&mut texture))? };
    Ok(texture.unwrap())
}

/// How much of a shape and of the picture under it is used.
pub fn blend(device: &ID3D11Device, source: D3D11_BLEND, screen: D3D11_BLEND) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: source,
        DestBlend: screen,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ZERO,
        DestBlendAlpha: D3D11_BLEND_ONE,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut state = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    Ok(state.unwrap())
}

pub struct Mouse {
    pub visible: bool,
    /// Its left top corner on the screen.
    pub at: POINT,
    pub size: (u32, u32),
    /// What covers the screen, and what turns its colours around, like the text cursor.
    pub shapes: [Option<ID3D11ShaderResourceView>; 2],
    pub blends: [ID3D11BlendState; 2],
    pub corner: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
}

impl Mouse {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut corner, mut pixel) = (None, None);
        unsafe {
            device.CreateVertexShader(&compile(SHADER, s!("corner"), s!("vs_4_0"))?, None, Some(&mut corner))?;
            device.CreatePixelShader(&compile(SHADER, s!("pixel"), s!("ps_4_0"))?, None, Some(&mut pixel))?;
        }
        Ok(Mouse {
            visible: false,
            at: POINT::default(),
            size: (0, 0),
            shapes: [None, None],
            blends: [blend(device, D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_INV_SRC_ALPHA)?, blend(device, D3D11_BLEND_INV_DEST_COLOR, D3D11_BLEND_INV_SRC_COLOR)?],
            corner: corner.unwrap(),
            pixel: pixel.unwrap(),
        })
    }

    pub fn load(&mut self, device: &ID3D11Device, about: &DXGI_OUTDUPL_POINTER_SHAPE_INFO, data: &[u8]) -> Result<()> {
        let (height, layers) = layers(about, data);
        self.size = (about.Width, height);
        self.shapes = [None, None];
        for (shape, pixels) in self.shapes.iter_mut().zip(layers) {
            // Most have only one of the two.
            if pixels.iter().any(|p| *p != 0) {
                let texture = texture(device, about.Width, height, D3D11_BIND_SHADER_RESOURCE, Some(&pixels))?;
                unsafe { device.CreateShaderResourceView(&texture, None, Some(shape))? };
            }
        }
        Ok(())
    }

    pub fn draw(&self, c: &ID3D11DeviceContext, target: &ID3D11RenderTargetView) {
        let area = D3D11_VIEWPORT {
            TopLeftX: self.at.x as f32,
            TopLeftY: self.at.y as f32,
            Width: self.size.0 as f32,
            Height: self.size.1 as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corner, None);
            c.PSSetShader(&self.pixel, None);
            c.RSSetViewports(Some(&[area]));
            c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            for (shape, blend) in self.shapes.iter().zip(&self.blends) {
                if shape.is_some() {
                    c.PSSetShaderResources(0, Some(&[shape.clone()]));
                    c.OMSetBlendState(blend, None, u32::MAX);
                    c.Draw(3, 0);
                }
            }
            // Lets go of everything, for the scaler and the next copy.
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
    }
}

/// The height of a mouse cursor, its pixels that cover the screen and those that turn its colours around.
fn layers(about: &DXGI_OUTDUPL_POINTER_SHAPE_INFO, data: &[u8]) -> (u32, [Vec<u32>; 2]) {
    let (width, pitch) = (about.Width as usize, about.Pitch as usize);
    let two_masks = about.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32;
    // Black and white ones have two masks, one above the other.
    let height = if two_masks { about.Height / 2 } else { about.Height } as usize;
    let (mut cover, mut turn) = (vec![0; width * height], vec![0; width * height]);
    for y in 0..height {
        for x in 0..width {
            let n = y * width + x;
            if two_masks {
                let bit = |row: usize| data.get(row * pitch + x / 8).is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
                match (bit(y), bit(y + height)) {
                    (false, white) => cover[n] = if white { 0xFFFFFFFF } else { 0xFF000000 },
                    (true, true) => turn[n] = 0xFFFFFFFF,
                    (true, false) => {}
                }
                continue;
            }
            let at = y * pitch + x * 4;
            let pixel = data.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
            if about.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 as u32 {
                cover[n] = pixel;
            } else if pixel >> 24 == 0 {
                cover[n] = pixel | 0xFF000000;
            } else {
                turn[n] = pixel & 0xFFFFFF;
            }
        }
    }
    (height as u32, [cover, turn])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_mouse_cursor_is_read() {
        let about = |kind: DXGI_OUTDUPL_POINTER_SHAPE_TYPE, height, pitch| DXGI_OUTDUPL_POINTER_SHAPE_INFO {
            Type: kind.0 as u32, Width: 4, Height: height, Pitch: pitch, ..Default::default()
        };
        // Black, white, see-through, turned around.
        let (height, [cover, turn]) = layers(&about(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME, 2, 4), &[0x30, 0, 0, 0, 0x50, 0, 0, 0]);
        assert_eq!((height, cover, turn), (1, vec![0xFF000000, 0xFFFFFFFF, 0, 0], vec![0, 0, 0, 0xFFFFFFFF]));
        let pixels = [0x80112233u32, 0, 0x00445566, 0xFFFFFFFF];
        let data: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        let (_, [cover, turn]) = layers(&about(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, 1, 16), &data);
        assert_eq!((cover, turn), (pixels.to_vec(), vec![0; 4]));
        let (_, [cover, turn]) = layers(&about(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR, 1, 16), &data);
        assert_eq!((cover, turn), (vec![0, 0xFF000000, 0xFF445566, 0], vec![0x112233, 0, 0, 0xFFFFFF]));
        assert_eq!(layers(&about(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR, 1, 16), &[]).1[0], [0; 4], "cut off");
    }
}
