//! Screenshots: the newest picture of the screen, saved as a PNG.

use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromScan0, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectI, GdipGetImageGraphicsContext, GdipSaveImageToFile,
    GdipSetInterpolationMode, GdipSetPixelOffsetMode, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
    InterpolationModeHighQualityBicubic, Ok as FINE, PixelOffsetModeHalf, Status,
};
use windows::core::{Error, GUID, HSTRING, Result};

/// GDI+'s own PNG writer.
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
/// 32 bits a pixel, without see-through parts.
const RGB32: i32 = 0x22009;

/// A picture on its way from the graphics card to memory.
pub struct Shot {
    context: ID3D11DeviceContext,
    copy: ID3D11Texture2D,
    size: (u32, u32),
}

impl Shot {
    /// Only asks for the copy, so the video goes on.
    pub fn take(device: &ID3D11Device, picture: &ID3D11Texture2D) -> Result<Self> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            picture.GetDesc(&mut desc);
            let size = (desc.Width, desc.Height);
            desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut copy = None;
            device.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let (copy, context) = (copy.unwrap(), device.GetImmediateContext()?);
            context.CopyResource(&copy, picture);
            Ok(Shot { context, copy, size })
        }
    }

    /// Takes a moment, so not for the thread that makes the video. The picture gets the shape of the video.
    pub fn save(self, path: &Path, video: Option<(u32, u32)>) -> Result<()> {
        unsafe {
            let mut pixels = D3D11_MAPPED_SUBRESOURCE::default();
            let deadline = Instant::now() + Duration::from_secs(5);
            // Waiting inside this call would hold up the video too.
            while let Err(e) = self.context.Map(&self.copy, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut pixels)) {
                if e.code() != DXGI_ERROR_WAS_STILL_DRAWING || Instant::now() > deadline {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let result = write(path, pixels.pData as _, pixels.RowPitch as i32, self.size, shape(self.size, video));
            self.context.Unmap(&self.copy, 0);
            result
        }
    }
}

/// As high as the screen, and as wide as the video would show it.
fn shape((width, height): (u32, u32), video: Option<(u32, u32)>) -> (u32, u32) {
    (video.map_or(width, |(w, h)| (height * w + h / 2) / h), height)
}

unsafe fn write(path: &Path, pixels: *const u8, row: i32, from: (u32, u32), to: (u32, u32)) -> Result<()> {
    let ok = |s: Status| if s == FINE { Ok(()) } else { Err(Error::new(windows::Win32::Foundation::E_FAIL, format!("The picture can't be written ({})", s.0))) };
    unsafe {
        let mut gdi_plus = 0;
        ok(GdiplusStartup(&mut gdi_plus, &GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() }, std::ptr::null_mut()))?;
        let (mut picture, mut other) = (std::ptr::null_mut(), std::ptr::null_mut());
        let result = (|| {
            ok(GdipCreateBitmapFromScan0(from.0 as i32, from.1 as i32, row, RGB32, Some(pixels), &mut picture))?;
            if to != from {
                ok(GdipCreateBitmapFromScan0(to.0 as i32, to.1 as i32, 0, RGB32, None, &mut other))?;
                let mut graphics = std::ptr::null_mut();
                ok(GdipGetImageGraphicsContext(other as _, &mut graphics))?;
                GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
                GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
                let drawn = GdipDrawImageRectI(graphics, picture as _, 0, 0, to.0 as i32, to.1 as i32);
                GdipDeleteGraphics(graphics);
                ok(drawn)?;
            }
            let image = if other.is_null() { picture } else { other };
            ok(GdipSaveImageToFile(image as _, &HSTRING::from(path), &PNG, std::ptr::null()))
        })();
        for image in [picture, other] {
            if !image.is_null() {
                GdipDisposeImage(image as _);
            }
        }
        GdiplusShutdown(gdi_plus);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_has_the_shape_of_the_video() {
        assert_eq!(shape((1568, 1080), Some((1920, 1080))), (1920, 1080));
        assert_eq!(shape((2560, 1440), Some((1920, 1080))), (2560, 1440));
        assert_eq!(shape((1366, 768), None), (1366, 768));
    }

    #[test]
    fn writes_a_png() {
        let pixels = vec![0xFF3366CCu32; 64 * 32];
        for to in [(64, 32), (100, 32)] {
            let file = std::env::temp_dir().join(format!("aurora-shot-{}-{}.png", std::process::id(), to.0));
            unsafe { write(&file, pixels.as_ptr() as _, 64 * 4, (64, 32), to).unwrap() };
            let data = std::fs::read(&file).unwrap();
            std::fs::remove_file(&file).unwrap();
            assert_eq!(data[..8], [0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
            assert_eq!(data[16..24], [0, 0, 0, to.0 as u8, 0, 0, 0, to.1 as u8]);
        }
    }
}
