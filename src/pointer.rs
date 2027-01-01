//! Draws the mouse on a picture of the screen. Windows can do that too, but then it also draws the real mouse itself
//! instead of leaving it to the graphics card, and on a busy PC the mouse lags on the monitor.

use crate::duplicate::{Mouse, blend, texture};
use crate::scale::compile;
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, s};

/// Makes the brightness of a shape, or its colour at half the size (COLOR 1), for a picture with another size than the
/// screen. `turn` is for the parts that turn the picture around. The average of 16 points keeps the edges smooth.
const SHADER: &str = "
Texture2D shape : register(t0);
struct Corner { float4 at : SV_Position; float2 part : PART; };

float4 average(Corner c, bool turn) {
    float2 size;
    shape.GetDimensions(size.x, size.y);
    float2 pixel = float2(ddx(c.part.x), ddy(c.part.y)) * size;
    float2 at = c.part * size;
    float4 sum = 0;
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            float4 p = shape.Load(int3(floor(at + (float2(x, y) - 1.5) / 4 * pixel), 0));
            sum += turn ? p : float4(p.rgb * p.a, p.a);
        }
    }
    return sum / 16;
}

static const float3 BRIGHT = float3(0.2126, 0.7152, 0.0722);

float4 cover(Corner c) : SV_Target {
    float4 p = average(c, false);
    float bright = dot(p.rgb, BRIGHT);
    float2 color = float2((p.b - bright) / 1.8556, (p.r - bright) / 1.5748);
    return COLOR ? float4(color * 224 / 255 + p.a * 128 / 255, 0, p.a) : float4(bright * 219 / 255 + p.a * 16 / 255, 0, 0, p.a);
}

float4 turn(Corner c) : SV_Target {
    return dot(average(c, true).rgb, BRIGHT);
}";

/// The two parts of a picture in the form for the encoder, to draw on.
type Parts = [ID3D11RenderTargetView; 2];

pub struct Pointer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    monitor: HMONITOR,
    mouse: Mouse,
    cursor: HCURSOR,
    /// The point of the shape that clicks.
    tip: POINT,
    /// Whether any of it is on the screen.
    seen: bool,
    /// For brightness and for colour, each for what covers the picture and what turns it around.
    shaders: [[ID3D11PixelShader; 2]; 2],
    cover: ID3D11BlendState,
    /// Keeps the mouse off the black bars beside the screen.
    inside: ID3D11RasterizerState,
    /// The encoder uses a few textures in turn.
    targets: RefCell<Vec<(ID3D11Texture2D, u32, Parts)>>,
}

impl Pointer {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, monitor: HMONITOR) -> Result<Self> {
        unsafe {
            if device.CheckFormatSupport(DXGI_FORMAT_NV12)? & D3D11_FORMAT_SUPPORT_RENDER_TARGET.0 as u32 == 0 {
                return Err(E_NOTIMPL.into());
            }
            let shader = |color: u32, entry| -> Result<ID3D11PixelShader> {
                let mut shader = None;
                device.CreatePixelShader(&compile(&format!("#define COLOR {color}\n{SHADER}"), entry, s!("ps_4_0"))?, None, Some(&mut shader))?;
                Ok(shader.unwrap())
            };
            let about = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ScissorEnable: true.into(), ..Default::default() };
            let mut inside = None;
            device.CreateRasterizerState(&about, Some(&mut inside))?;
            Ok(Pointer {
                device: device.clone(),
                context: context.clone(),
                monitor,
                mouse: Mouse::new(device)?,
                cursor: HCURSOR::default(),
                tip: POINT::default(),
                seen: false,
                shaders: [[shader(0, s!("cover"))?, shader(0, s!("turn"))?], [shader(1, s!("cover"))?, shader(1, s!("turn"))?]],
                cover: blend(device, D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA)?,
                inside: inside.unwrap(),
                targets: RefCell::default(),
            })
        }
    }

    /// Looks where the mouse is now. True when that changes the picture.
    pub fn look(&mut self, screen: (u32, u32)) -> Result<bool> {
        unsafe {
            let mut now = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            // Fails while Windows asks for a password.
            let visible = GetCursorInfo(&mut now).is_ok() && now.flags == CURSOR_SHOWING;
            if !visible {
                // Most of the time in a match.
                return Ok(std::mem::take(&mut self.seen));
            }
            let other_shape = now.hCursor != self.cursor;
            if other_shape {
                // Kept even when it can't be read, such as when its program just closed, or it is tried for every frame.
                self.cursor = now.hCursor;
                self.mouse.size = (0, 0);
                if let Some((tip, about, data)) = read(now.hCursor) {
                    self.tip = tip;
                    self.mouse.load(&self.device, &about, &data)?;
                }
            }
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(self.monitor, &mut monitor);
            let corner = monitor.rcMonitor;
            let at = POINT { x: now.ptScreenPos.x - corner.left - self.tip.x, y: now.ptScreenPos.y - corner.top - self.tip.y };
            let moved = other_shape || at != self.mouse.at;
            self.mouse.at = at;
            let before = std::mem::replace(&mut self.seen, is_on(at, self.mouse.size, screen));
            Ok(moved && self.seen || before != self.seen)
        }
    }

    /// Draws the mouse on a picture for the encoder, where the screen fills `area`. Only the few pixels under the mouse are
    /// touched: a copy of the whole screen for it took the graphics card half as much work again.
    pub fn draw(&self, picture: &ID3D11Texture2D, slice: u32, area: RECT, screen: (u32, u32)) -> Result<()> {
        if !self.seen {
            return Ok(());
        }
        let (c, at) = (&self.context, self.mouse.at);
        let scale = ((area.right - area.left) as f32 / screen.0 as f32, (area.bottom - area.top) as f32 / screen.1 as f32);
        let parts = self.parts(picture, slice)?;
        unsafe {
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.mouse.corner, None);
            c.RSSetState(&self.inside);
            for ((part, shaders), half) in parts.into_iter().zip(&self.shaders).zip([1, 2]) {
                let size = half as f32;
                c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    TopLeftX: (area.left as f32 + at.x as f32 * scale.0) / size,
                    TopLeftY: (area.top as f32 + at.y as f32 * scale.1) / size,
                    Width: self.mouse.size.0 as f32 * scale.0 / size,
                    Height: self.mouse.size.1 as f32 * scale.1 / size,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }]));
                c.RSSetScissorRects(Some(&[RECT { left: area.left / half, top: area.top / half, right: area.right / half, bottom: area.bottom / half }]));
                c.OMSetRenderTargets(Some(&[Some(part)]), None);
                for ((shape, shader), blend) in self.mouse.shapes.iter().zip(shaders).zip([&self.cover, &self.mouse.blends[1]]) {
                    if shape.is_some() {
                        c.PSSetShader(shader, None);
                        c.PSSetShaderResources(0, Some(&[shape.clone()]));
                        c.OMSetBlendState(blend, None, u32::MAX);
                        c.Draw(3, 0);
                    }
                }
            }
            // Lets go of everything, for the scaler and the encoder.
            c.RSSetState(None);
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    fn parts(&self, picture: &ID3D11Texture2D, slice: u32) -> Result<Parts> {
        let mut targets = self.targets.borrow_mut();
        if let Some((.., parts)) = targets.iter().find(|(t, s, _)| t == picture && *s == slice) {
            return Ok(parts.clone());
        }
        let part = |format| -> Result<ID3D11RenderTargetView> {
            let desc = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: format,
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2DArray: D3D11_TEX2D_ARRAY_RTV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 } },
            };
            let mut view = None;
            unsafe { self.device.CreateRenderTargetView(picture, Some(&desc), Some(&mut view))? };
            Ok(view.unwrap())
        };
        let parts = [part(DXGI_FORMAT_R8_UNORM)?, part(DXGI_FORMAT_R8G8_UNORM)?];
        if targets.len() == 16 {
            targets.clear();
        }
        targets.push((picture.clone(), slice, parts.clone()));
        Ok(parts)
    }

    /// The screen with the mouse, for a screenshot. None when there is no mouse to see. The picture of Windows itself can't
    /// be drawn on: that made the driver stop.
    pub fn copy(&self, screen: &ID3D11Texture2D) -> Result<Option<ID3D11Texture2D>> {
        if !self.seen {
            return Ok(None);
        }
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            screen.GetDesc(&mut desc);
            let copy = texture(&self.device, desc.Width, desc.Height, D3D11_BIND_RENDER_TARGET, None)?;
            let mut target = None;
            self.device.CreateRenderTargetView(&copy, None, Some(&mut target))?;
            self.context.CopyResource(&copy, screen);
            self.mouse.draw(&self.context, &target.unwrap());
            Ok(Some(copy))
        }
    }
}

/// Whether the mouse covers any of the picture, and not only another monitor.
fn is_on(at: POINT, size: (u32, u32), picture: (u32, u32)) -> bool {
    let on = |from: i32, length: u32, most: u32| length > 0 && from < most as i32 && from + length as i32 > 0;
    on(at.x, size.0, picture.0) && on(at.y, size.1, picture.1)
}

/// The tip and the pixels of a mouse cursor, in the form that the older capture gets them from Windows.
fn read(cursor: HCURSOR) -> Option<(POINT, DXGI_OUTDUPL_POINTER_SHAPE_INFO, Vec<u8>)> {
    unsafe {
        let mut icon = ICONINFO::default();
        GetIconInfo(cursor.into(), &mut icon).ok()?;
        let (mask, color) = (pixels(icon.hbmMask), pixels(icon.hbmColor));
        for bitmap in [icon.hbmMask, icon.hbmColor] {
            let _ = DeleteObject(bitmap.into());
        }
        let (width, height, mut mask) = mask?;
        // Without colors, the second half of the mask has them.
        let (height, color) = match color {
            Some((w, h, c)) if (w, h) == (width, height) => (height, c),
            _ => (height / 2, mask.split_off(mask.len() / 2)),
        };
        let solid = color.iter().any(|c| c >> 24 != 0);
        let all = color.iter().zip(&mask).map(|(c, m)| if solid { *c } else { c & 0xFFFFFF | (m & 1) * 0xFF000000 });
        let kind = if solid { DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR } else { DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR };
        let about = DXGI_OUTDUPL_POINTER_SHAPE_INFO { Type: kind.0 as u32, Width: width, Height: height, Pitch: width * 4, ..Default::default() };
        Some((POINT { x: icon.xHotspot as i32, y: icon.yHotspot as i32 }, about, all.flat_map(u32::to_le_bytes).collect()))
    }
}

/// The size of a bitmap and its pixels from the top. Ones with a single bit become black and white without alpha.
fn pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u32>)> {
    unsafe {
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as _)) == 0 || about.bmWidth <= 0 || about.bmHeight <= 0 {
            return None;
        }
        let mut all = vec![0u32; (about.bmWidth * about.bmHeight) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: about.bmWidth,
                biHeight: -about.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let rows = GetDIBits(screen, bitmap, 0, about.bmHeight as u32, Some(all.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        (rows == about.bmHeight).then_some((about.bmWidth as u32, about.bmHeight as u32, all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursors_of_windows_are_read() {
        for name in [IDC_ARROW, IDC_IBEAM, IDC_HAND, IDC_CROSS] {
            let (tip, about, data) = read(unsafe { LoadCursorW(None, name).unwrap() }).unwrap();
            assert!(tip.x < about.Width as i32 && tip.y < about.Height as i32);
            assert_eq!(data.len() as u32, about.Pitch * about.Height);
            assert!(data.iter().any(|b| *b != 0));
        }
        assert!(read(HCURSOR::default()).is_none());
    }

    #[test]
    fn a_mouse_on_another_monitor_is_not_drawn() {
        let on = |x, y| is_on(POINT { x, y }, (32, 32), (1920, 1080));
        assert!(on(100, 50) && on(-10, 1070));
        assert!(!on(1920, 5) && !on(-500, 5) && !on(-32, 5));
        assert!(!is_on(POINT { x: 5, y: 5 }, (0, 0), (1920, 1080)));
    }

    /// Drawn on the picture for the encoder, the mouse has to look like one that was on the screen before. Needs a
    /// graphics card.
    #[test]
    #[ignore]
    fn the_mouse_looks_the_same_in_the_video() {
        use crate::video::{Converter, create_device};
        let (device, context) = create_device(None).unwrap();
        let read_back = |picture: &ID3D11Texture2D, (width, height): (u32, u32)| -> Vec<Vec<u8>> {
            unsafe {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                picture.GetDesc(&mut desc);
                (desc.Usage, desc.BindFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                let mut copy = None;
                device.CreateTexture2D(&desc, None, Some(&mut copy)).unwrap();
                let copy = copy.unwrap();
                context.CopyResource(&copy, picture);
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
                let rows = (0..height * 3 / 2).map(|y| std::slice::from_raw_parts((map.pData as *const u8).add((y * map.RowPitch) as usize), width as usize).to_vec());
                let rows = rows.collect();
                context.Unmap(&copy, 0);
                rows
            }
        };
        let screen = (1568, 1080);
        for (video, stretch) in [((2560, 1440), true), ((1568, 1080), true), ((1920, 1080), false), ((1280, 720), true)] {
            for (name, cursor) in [("arrow", IDC_ARROW), ("text", IDC_IBEAM), ("hand", IDC_HAND)] {
                for (x, y) in [(400, 300), (801, 533), (screen.0 as i32 - 20, 200)] {
                    let gray = vec![0xFF406080u32; (screen.0 * screen.1) as usize];
                    // Two, because the driver sometimes mixed up a picture that was copied right before.
                    let [input, other] = [0; 2].map(|_| texture(&device, screen.0, screen.1, D3D11_BIND_RENDER_TARGET, Some(&gray)).unwrap());
                    let mut converter = Converter::new(&device, &context, screen.0, screen.1, video.0, video.1, stretch).unwrap();
                    let mut pointer = Pointer::new(&device, &context, HMONITOR::default()).unwrap();
                    let (_, about, data) = read(unsafe { LoadCursorW(None, cursor).unwrap() }).unwrap();
                    pointer.mouse.load(&device, &about, &data).unwrap();
                    (pointer.mouse.at, pointer.seen) = (POINT { x, y }, true);
                    let output = || crate::scale::texture(&device, [video.0, video.1], D3D11_BIND_RENDER_TARGET).unwrap();
                    let (empty, before, now) = (output(), output(), output());
                    converter.set_input(&input).unwrap();
                    converter.convert(&empty, 0).unwrap();
                    converter.set_input(&pointer.copy(&other).unwrap().unwrap()).unwrap();
                    converter.convert(&before, 0).unwrap();
                    converter.set_input(&input).unwrap();
                    converter.pointer = Some(pointer);
                    converter.convert(&now, 0).unwrap();
                    let [empty, before, now] = [&empty, &before, &now].map(|t| read_back(t, video));
                    let apart = |a: &[Vec<u8>], b: &[Vec<u8>]| a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>();
                    let (mouse, wrong) = (apart(&before, &empty), apart(&before, &now));
                    println!("{video:?} {name} at {x},{y}: mouse {mouse}, difference {wrong}");
                    // At another size it is a little sharper than what Windows makes of it.
                    assert!(mouse > 0 && wrong * (if video == screen { 20 } else { 2 }) < mouse, "{video:?} {name}");
                }
            }
        }
    }
}
