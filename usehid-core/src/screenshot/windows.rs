//! Windows screenshots using DPI-aware Win32 GDI capture.

use super::{from_png, Capture};
use crate::error::{Error, Result};
use crate::geometry::LogicalRect;
use crate::screen::{display_by_id, display_for_rect, primary_display};
use crate::windows_dpi::with_dpi_awareness;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    SRCCOPY,
};

pub fn capture_screen(display: Option<&str>) -> Result<Capture> {
    with_dpi_awareness(|| {
        let display = match display {
            Some(id) => display_by_id(id)?,
            None => primary_display()?,
        };
        let png = capture_bounds(display.bounds)?;
        from_png(png, display.bounds, Some(display.id))
    })
}

pub fn capture_region(x: i32, y: i32, width: u32, height: u32) -> Result<Capture> {
    with_dpi_awareness(|| {
        let bounds = LogicalRect {
            x,
            y,
            width,
            height,
        };
        let display_id = display_for_rect(bounds)?.map(|display| display.id);
        let png = capture_bounds(bounds)?;
        from_png(png, bounds, display_id)
    })
}

fn capture_bounds(bounds: LogicalRect) -> Result<Vec<u8>> {
    let width = i32::try_from(bounds.width).map_err(|_| {
        Error::ScreenshotFailed("Screenshot width exceeds the Win32 supported range".into())
    })?;
    let height = i32::try_from(bounds.height).map_err(|_| {
        Error::ScreenshotFailed("Screenshot height exceeds the Win32 supported range".into())
    })?;
    if width <= 0 || height <= 0 {
        return Err(Error::ScreenshotFailed(
            "Screenshot dimensions must be greater than zero".into(),
        ));
    }
    let pixel_len = checked_pixel_len(bounds.width, bounds.height)?;

    unsafe {
        let screen = ScreenDc::acquire()?;
        capture_dc(screen.0, bounds.x, bounds.y, width, height, pixel_len)
    }
}

struct ScreenDc(HDC);

impl ScreenDc {
    unsafe fn acquire() -> Result<Self> {
        let dc = GetDC(HWND::default());
        if dc.is_invalid() {
            return Err(Error::ScreenshotFailed("GetDC(NULL) failed".into()));
        }
        Ok(Self(dc))
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(HWND::default(), self.0);
        }
    }
}

unsafe fn capture_dc(
    source: HDC,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    pixel_len: usize,
) -> Result<Vec<u8>> {
    let memory = CreateCompatibleDC(source);
    if memory.is_invalid() {
        return Err(Error::ScreenshotFailed("CreateCompatibleDC failed".into()));
    }

    let bitmap = CreateCompatibleBitmap(source, width, height);
    if bitmap.is_invalid() {
        let _ = DeleteDC(memory);
        return Err(Error::ScreenshotFailed(
            "CreateCompatibleBitmap failed".into(),
        ));
    }

    let previous = SelectObject(memory, bitmap);
    if previous.is_invalid() {
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(memory);
        return Err(Error::ScreenshotFailed("SelectObject failed".into()));
    }

    let capture_result = BitBlt(memory, 0, 0, width, height, source, x, y, SRCCOPY)
        .map_err(|error| Error::ScreenshotFailed(format!("BitBlt failed: {error}")));
    let restored = SelectObject(memory, previous);
    let result = capture_result.and_then(|()| {
        if restored.is_invalid() {
            return Err(Error::ScreenshotFailed(
                "Failed to restore the memory DC bitmap".into(),
            ));
        }
        capture_pixels(memory, bitmap, width, height, pixel_len)
    });
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(memory);
    result
}

unsafe fn capture_pixels(
    memory: HDC,
    bitmap: HBITMAP,
    width: i32,
    height: i32,
    pixel_len: usize,
) -> Result<Vec<u8>> {
    let mut bitmap_info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(pixel_len).map_err(|error| {
        Error::ScreenshotFailed(format!("Failed to allocate screenshot pixels: {error}"))
    })?;
    pixels.resize(pixel_len, 0_u8);

    let copied = GetDIBits(
        memory,
        bitmap,
        0,
        height as u32,
        Some(pixels.as_mut_ptr().cast()),
        &mut bitmap_info,
        DIB_RGB_COLORS,
    );
    if copied != height {
        return Err(Error::ScreenshotFailed(format!(
            "GetDIBits returned {copied} scan lines; expected {height}"
        )));
    }

    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }

    let width = width as u32;
    let height = height as u32;
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| Error::ScreenshotFailed(format!("PNG encode error: {error}")))?;
        writer
            .write_image_data(&pixels)
            .map_err(|error| Error::ScreenshotFailed(format!("PNG write error: {error}")))?;
    }
    Ok(png)
}

fn checked_pixel_len(width: u32, height: u32) -> Result<usize> {
    usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::ScreenshotFailed("Screenshot pixel buffer is too large".into()))
}
