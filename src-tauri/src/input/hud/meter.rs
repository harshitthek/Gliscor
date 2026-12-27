use super::Indicator;
use std::mem::size_of;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::*,
        },
    },
};

// DIB colors use 0xAARRGGBB. Win32 COLORREF uses 0x00BBGGRR.
fn swap_rgb(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

// UpdateLayeredWindow expects premultiplied BGRA. Keep the small symbols
// and type opaque even when the panel below them is translucent.
fn premultiply(rgb: u32, alpha: u32) -> u32 {
    let channel = |shift: u32| ((((rgb >> shift) & 255) * alpha + 127) / 255) << shift;
    alpha << 24 | channel(16) | channel(8) | channel(0)
}

fn composite(background: u32, ink: u32, coverage: u32) -> u32 {
    blend(background, ink | 0xff000000, coverage)
}

// Interpolate two premultiplied pixels at a subpixel edge.
fn blend(background: u32, foreground: u32, coverage: u32) -> u32 {
    if coverage == 0 {
        return background;
    }
    if coverage == 255 {
        return foreground;
    }
    let channel = |shift: u32| {
        let base = (background >> shift) & 255;
        let color = (foreground >> shift) & 255;
        ((base * (255 - coverage) + color * coverage + 127) / 255) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
}

fn coverage(inset: f32, scale: f32) -> u32 {
    ((inset * scale + 0.5).clamp(0.0, 1.0) * 255.0).round() as u32
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Colors {
    surface: u32,
    opacity: u8,
    rim: u32,
    text: u32,
    track: u32,
    fill: u32,
    icon: u32,
}

impl Colors {
    const STANDARD: Self = Self {
        surface: 0x151616,
        opacity: 230,
        rim: 0xffffff,
        text: 0xfcfcf8,
        track: 0x565755,
        fill: 0xff672b,
        icon: 0xe5e4de,
    };

    fn current() -> Self {
        let mut mode = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        unsafe {
            if SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                mode.cbSize,
                Some(std::ptr::addr_of_mut!(mode).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
                && mode.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
            {
                let bg = swap_rgb(GetSysColor(COLOR_WINDOW));
                let fg = swap_rgb(GetSysColor(COLOR_WINDOWTEXT));
                return Self { surface: bg, opacity: 255, rim: fg, text: fg, track: bg, fill: fg, icon: fg };
            }
        }
        Self::STANDARD
    }
}

// The 264 x 48 capsule sits inside a transparent margin for its shadow.
// Geometry is in device-independent pixels, sampled at pixel centers.
const WIDTH: i32 = 292;
const HEIGHT: i32 = 80;
const CENTER: f32 = HEIGHT as f32 / 2.0;

fn backdrop(size: SIZE, scale: f32, colors: Colors) -> Vec<u32> {
    let contrast = colors.opacity == 255;
    let mut pixels = Vec::with_capacity((size.cx * size.cy) as usize);
    for y in 0..size.cy {
        let dy = (y as f32 + 0.5) / scale - CENTER;
        let light = (0.5 - dy / 48.0).clamp(0.0, 1.0);
        let lift = if contrast { 0 } else { (light * 14.0).round() as u32 };
        let face = premultiply(colors.surface + lift * 0x010101, u32::from(colors.opacity));
        let rim = if contrast { 255 } else { (16.0 + 41.0 * light) as u32 };
        for x in 0..size.cx {
            let x = (x as f32 + 0.5) / scale;
            let dx = x - x.clamp(38.0, WIDTH as f32 - 38.0);
            let inset = 24.0 - dx.hypot(dy);
            let shadow = if contrast || inset >= 1.0 {
                0
            } else {
                let fade = ((36.0 - dx.hypot(dy - 3.0)) / 12.0).clamp(0.0, 1.0);
                ((52.0 * fade * fade) as u32) << 24
            };
            let edge = 255 - coverage(inset - 1.0, scale);
            let surface = composite(face, colors.rim, rim * edge / 255);
            pixels.push(blend(shadow, surface, coverage(inset, scale)));
        }
    }
    pixels
}

fn paint_track(pixels: &mut [u32], width: usize, scale: f32, colors: Colors, value: i32, muted: bool) {
    let (left, right, radius) = (66.0, 210.0, 3.0);
    let end = left + (right - left) * value.clamp(0, 100) as f32 / 100.0;
    let fill = if muted { colors.icon } else { colors.fill };
    for y in ((CENTER - radius) * scale).floor() as usize..((CENTER + radius) * scale).ceil() as usize {
        let dy = (y as f32 + 0.5) / scale - CENTER;
        for x in (left * scale).floor() as usize..(right * scale).ceil() as usize {
            let px = (x as f32 + 0.5) / scale;
            let inset = radius - (px - px.clamp(left + radius, right - radius)).hypot(dy);
            let tip = radius - (px - end + radius).max(0.0).hypot(dy);
            let amount = if (colors.opacity == 255 && inset < 1.0) || value >= 100 {
                255
            } else if value <= 0 {
                0
            } else {
                coverage(tip, scale)
            };
            let color = composite(colors.track | 0xff000000, fill, amount);
            let pixel = &mut pixels[y * width + x];
            *pixel = blend(*pixel, color, coverage(inset, scale));
        }
    }
}

/// A reusable top-down bitmap. SelectObject keeps the bitmap alive in this
/// private memory DC until it is deselected in Drop.
pub(super) struct Meter {
    pub dpi: i32,
    pub size: SIZE,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    label: HFONT,
    symbol: HFONT,
    background: Option<(Colors, Vec<u32>)>,
}

impl Meter {
    pub fn new(dpi: i32) -> Option<Self> {
        let px = |v: i32| (v * dpi + 48) / 96;
        let size = SIZE { cx: px(WIDTH), cy: px(HEIGHT) };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() || bits.is_null() {
                if !dc.is_invalid() {
                    let _ = DeleteDC(dc);
                }
                let _ = DeleteObject(bitmap.into());
                return None;
            }
            let old = SelectObject(dc, bitmap.into());
            if old.is_invalid() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
                return None;
            }
            let font = |height, weight, face| {
                CreateFontW(
                    -px(height),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    0,
                    face,
                )
            };
            let meter = Self {
                dpi,
                size,
                dc,
                old,
                bitmap,
                bits: bits.cast(),
                label: font(16, FW_SEMIBOLD.0 as i32, w!("Segoe UI Semibold")),
                symbol: font(20, FW_NORMAL.0 as i32, w!("Segoe Fluent Icons")),
                background: None,
            };
            if meter.label.is_invalid() || meter.symbol.is_invalid() {
                return None;
            }
            let _ = SetBkMode(dc, TRANSPARENT);
            Some(meter)
        }
    }

    fn text_mask(&self, value: &str, x: i32, right: i32, icon: bool) {
        let mut rect =
            RECT { left: x * self.dpi / 96, right: right * self.dpi / 96, top: 0, bottom: self.size.cy };
        let mut utf16: Vec<_> = value.encode_utf16().collect();
        let align = if icon { DT_CENTER } else { DT_RIGHT };
        unsafe {
            let previous = SelectObject(self.dc, (if icon { self.symbol } else { self.label }).into());
            if previous.is_invalid() {
                return;
            }
            let _ = SetTextColor(self.dc, COLORREF(0xffffff));
            DrawTextW(self.dc, &mut utf16, &mut rect, DT_SINGLELINE | DT_VCENTER | align);
            SelectObject(self.dc, previous);
        }
    }

    fn paint(&mut self, indicator: Indicator, colors: Colors) {
        let width = self.size.cx as usize;
        let height = self.size.cy as usize;
        let scale = self.dpi as f32 / 96.0;
        // Only this DC uses the DIB. Finish any queued GDI work before
        // directly accessing its pixels, including after drawing text.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, width * height).fill(0);
        }
        self.text_mask(indicator.glyph(), 26, 58, true);
        if let Some((value, _)) = indicator.result {
            self.text_mask(&format!("{value}%"), 214, 258, false);
        } else {
            self.text_mask(&indicator.label(), 60, 254, false);
        }
        if self.background.as_ref().map(|(palette, _)| *palette) != Some(colors) {
            self.background = Some((colors, backdrop(self.size, scale, colors)));
        }
        let (_, background) = self.background.as_ref().unwrap();
        let pixels = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, width * height)
        };
        // GDI draws an antialiased white mask on black. Its intensity is
        // glyph coverage, independent of the alpha of the surrounding panel.
        let icon_end = (59 * self.dpi / 96) as usize;
        for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                let ink = if x < icon_end || indicator.pending { colors.icon } else { colors.text };
                *pixel = composite(background[y * width + x], ink, *pixel & 255);
            }
        }
        if let Some((value, muted)) = indicator.result {
            paint_track(pixels, width, scale, colors, value, muted);
        }
    }

    pub fn show(&mut self, window: HWND, position: POINT, indicator: Indicator) -> Result<()> {
        self.paint(indicator, Colors::current());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&position),
                Some(&self.size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
            if !self.label.is_invalid() {
                let _ = DeleteObject(self.label.into());
            }
            if !self.symbol.is_invalid() {
                let _ = DeleteObject(self.symbol.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::Action;

    fn pixel(meter: &Meter, x: usize, y: usize) -> u32 {
        let width = meter.size.cx as usize;
        assert!(x < width && y < meter.size.cy as usize);
        // paint() flushed GDI before handing back this in-memory bitmap.
        unsafe { *meter.bits.add(y * width + x) }
    }

    #[test]
    fn only_the_backdrop_is_translucent_and_contrast_mode_is_opaque() {
        let mut colors = Colors::STANDARD;
        let surface = premultiply(colors.surface, u32::from(colors.opacity));
        assert_eq!(surface, 0xe6131414);
        assert_eq!(composite(surface, colors.text, 0), surface);
        assert_eq!(composite(surface, colors.text, 255), 0xfffcfcf8);
        assert_eq!(composite(surface, 0xffffff, 128) >> 24, 243);
        let mut meter = Meter::new(96).expect("in-memory indicator");
        let value = Indicator::pending(Action::Brightness, 50, false);
        for alpha in [230, 255] {
            colors.opacity = alpha;
            meter.paint(value, colors);
            assert_eq!(pixel(&meter, 120, 23) >> 24, u32::from(alpha));
            assert_eq!(pixel(&meter, 80, 40), 0xffff672b);
            assert_eq!(pixel(&meter, 176, 40), 0xff565755);
            assert_eq!(pixel(&meter, 120, 67) != 0, alpha != 255);
            assert_eq!(pixel(&meter, 120, 23) != pixel(&meter, 120, 57), alpha != 255);
            assert_eq!(pixel(&meter, 0, 0), 0);
        }
    }

    #[test]
    fn meter_repaints_levels_mute_and_missing_values_at_two_scales() {
        let colors =
            Colors { surface: 1, opacity: 200, rim: 2, text: 0xffffff, track: 0xff00ff, fill: 4, icon: 5 };
        for scale in [1usize, 2] {
            let mut meter = Meter::new(96 * scale as i32).expect("in-memory indicator");
            assert_eq!(meter.size.cx as usize, 292 * scale);
            assert_eq!(meter.size.cy as usize, 80 * scale);
            for (level, muted, left, right) in [
                (100, false, colors.fill, colors.fill),
                (50, false, colors.fill, colors.track),
                (50, true, colors.icon, colors.track),
                (0, false, colors.track, colors.track),
            ] {
                meter.paint(Indicator::confirmed(Action::Volume, Some((level, muted))), colors);
                assert_eq!(pixel(&meter, 0, 0), 0);
                assert_eq!(pixel(&meter, 80 * scale, 40 * scale), 0xff000000 | left);
                assert_eq!(pixel(&meter, 176 * scale, 40 * scale), 0xff000000 | right);
            }
            meter.paint(Indicator::confirmed(Action::Brightness, None), colors);
            assert!((66 * scale..210 * scale)
                .all(|x| pixel(&meter, x, 40 * scale) != (0xff000000 | colors.track)));
        }
    }

    #[test]
    fn fractional_dpi_preserves_subpixel_edges_and_zero_is_empty() {
        let colors = Colors::STANDARD;
        for dpi in [96, 120, 144, 168, 192] {
            let mut meter = Meter::new(dpi).unwrap();
            let px = |dip: usize| dip * dpi as usize / 96;
            for (level, expected) in [(0, colors.track), (1, colors.fill), (100, colors.fill)] {
                meter.paint(Indicator::confirmed(Action::Brightness, Some((level, false))), colors);
                let first = pixel(&meter, px(67), px(40));
                if level == 1 {
                    assert_ne!(pixel(&meter, px(66), px(40)), 0xff000000 | colors.track);
                } else {
                    assert_eq!(first, 0xff000000 | expected);
                }
                assert!((px(65)..px(71)).any(|x| {
                    let alpha = pixel(&meter, x, px(38)) >> 24;
                    alpha > 230 && alpha < 255
                }));
            }
        }
    }
}
