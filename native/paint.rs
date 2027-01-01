//! Keep the web view's SVG transform in the software renderer, which ignores
//! arbitrary item rotations. Parse the 32 contours once per window.
use crate::{AppWindow, Desk};
use image::{imageops, RgbaImage};
use resvg::{tiny_skia, usvg};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;

// Keep one supersampled source per window. Large displays fall back to
// the original vector path instead of retaining more than 5 MiB.
#[derive(Default)]
struct WaveCache(Option<tiny_skia::Pixmap>);

impl WaveCache {
    fn frame(&mut self, tree: &usvg::Tree, width: u32, height: u32) -> Option<&tiny_skia::Pixmap> {
        let (w, h) = ((width * 3).div_ceil(2), (height * 3).div_ceil(2));
        if self.0.as_ref().is_none_or(|p| (p.width(), p.height()) != (w, h)) {
            self.0 = None;
            if w * h > 1_310_720 {
                return None;
            }
            let mut source = tiny_skia::Pixmap::new(w, h)?;
            let scale = tiny_skia::Transform::from_scale(w as f32 / 400.0, h as f32 / 220.0);
            resvg::render(tree, scale, &mut source.as_mut());
            self.0 = Some(source);
        }
        self.0.as_ref()
    }
}

fn wave(
    tree: &usvg::Tree,
    width: u32,
    height: u32,
    left: f32,
    right: f32,
    source: Option<&tiny_skia::Pixmap>,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let mut target = tiny_skia::PixmapMut::from_bytes(buffer.make_mut_bytes(), width, height).unwrap();
    let (sx, sy) = (width as f32 / 400.0, height as f32 / 220.0);
    let (sin, cos) = ((right - left) * 0.09).to_radians().sin_cos();
    let shift = (left + right) * 0.35;
    // Rotate around the 400 x 220 viewBox center before stretching to the pad.
    let matrix = tiny_skia::Transform::from_row(
        sx * cos,
        sy * sin,
        -sx * sin,
        sy * cos,
        sx * (200.0 * (1.0 - cos) + 110.0 * sin),
        sy * (110.0 * (1.0 - cos) - 200.0 * sin + shift),
    );
    if let Some(source) = source {
        let paint =
            tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        let matrix = matrix.pre_scale(400.0 / source.width() as f32, 220.0 / source.height() as f32);
        target.draw_pixmap(0, 0, source.as_ref(), &paint, matrix, None);
    } else {
        resvg::render(tree, matrix, &mut target);
    }
    buffer
}

// One 100 KiB tile behind the controls. Sharing it avoids generating a
// window-sized noise image on every resize, especially at high DPI.
fn paper_grain() -> SharedPixelBuffer<Rgba8Pixel> {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(160, 160);
    let mut seed = 0x31415926u32;
    for p in pixels.make_mut_bytes().as_chunks_mut::<4>().0 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        // Keep the small variation in the paper without darkening the entire shell.
        p[3] = (((seed >> 29) * 4 + 3) / 7) as u8;
    }
    pixels
}

pub fn install(ui: &AppWindow) {
    ui.global::<Desk>().set_grain(Image::from_rgba8_premultiplied(paper_grain()));
    let source = usvg::Tree::from_data(include_bytes!("ui/wave.svg"), &usvg::Options::default())
        .expect("embedded waveform");
    let cache = RefCell::new(WaveCache::default());
    ui.global::<Desk>().on_wave(move |w, h, l, r, moving| {
        let (w, h) = (w.clamp(1, 2600) as u32, h.clamp(1, 1600) as u32);
        let mut cache = cache.borrow_mut();
        // Always finish on the exact SVG, including reduced-motion updates.
        let frame = if moving { cache.frame(&source, w, h) } else { None };
        Image::from_rgba8_premultiplied(wave(&source, w, h, l, r, frame))
    });
}

// Capture only our own Slint surface, once when opening a dialog. Keep a
// half-size backdrop while open and release it as soon as the dialog closes.
pub fn backdrop(ui: &AppWindow, modal: &str) {
    let desk = ui.global::<Desk>();
    let previous = desk.get_data().modal;
    if previous == modal {
        return;
    }
    desk.set_backdrop(Image::default());
    if !matches!(modal, "settings" | "help" | "top-key" | "bottom-key" | "tray-keys") || desk.get_contrast() {
        return;
    }
    let size = ui.window().size();
    if size.width.saturating_mul(size.height) > 3_000_000 {
        return;
    }
    let Ok(frame) = ui.window().take_snapshot() else { return };
    let (w, h) = (frame.width(), frame.height());
    if w < 2 || h < 2 {
        return;
    }
    let Some(rgba) = RgbaImage::from_raw(w, h, frame.as_bytes().to_vec()) else { return };
    let small = imageops::thumbnail(&rgba, w / 2, h / 2);
    let blur = imageops::fast_blur(&small, 2.0 * ui.window().scale_factor());
    let buffer = SharedPixelBuffer::clone_from_slice(blur.as_raw(), w / 2, h / 2);
    desk.set_backdrop(Image::from_rgba8(buffer));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_texture_is_repeatable_and_limits_the_darkening() {
        let tile = paper_grain();
        assert_eq!(tile.as_bytes(), paper_grain().as_bytes());
        let alphas = tile.as_slice().iter().map(|p| p.a);
        assert_eq!(alphas.clone().min(), Some(0));
        assert_eq!(alphas.max(), Some(4));
    }

    #[test]
    fn moving_contours_match_vector_positions_after_resize() {
        let tree = usvg::Tree::from_data(include_bytes!("ui/wave.svg"), &usvg::Options::default()).unwrap();
        let mut cache = WaveCache::default();
        for (w, h) in [(381, 269), (257, 161), (400, 220)] {
            for (l, r) in [(-50.0, 50.0), (45.0, -45.0), (50.0, 50.0)] {
                let source = cache.frame(&tree, w, h).unwrap();
                let exact = wave(&tree, w, h, l, r, None);
                let moving = wave(&tree, w, h, l, r, Some(source));
                let error: u64 = exact
                    .as_slice()
                    .iter()
                    .zip(moving.as_slice())
                    .map(|(a, b)| u64::from(a.a.abs_diff(b.a)))
                    .sum();
                let ink: u64 = exact.as_slice().iter().map(|a| u64::from(a.a)).sum();
                assert!(ink > 0 && error * 2 < ink, "{w}x{h}, {l}/{r}: {error} of {ink}");
            }
        }
        assert!(cache.frame(&tree, 2600, 1600).is_none());
        assert!(cache.0.is_none());
    }

    #[test]
    fn the_two_ends_tilt_in_opposite_directions() {
        let tree = usvg::Tree::from_data(include_bytes!("ui/wave.svg"), &usvg::Options::default()).unwrap();
        let mass = |left, right, range: std::ops::Range<usize>| {
            let raster = wave(&tree, 400, 220, left, right, None);
            let mut weighted = 0u64;
            let mut total = 0u64;
            for (y, row) in raster.as_slice().as_chunks::<400>().0.iter().enumerate() {
                for pixel in &row[range.clone()] {
                    weighted += y as u64 * u64::from(pixel.a);
                    total += u64::from(pixel.a);
                }
            }
            weighted / total
        };
        assert!(mass(40.0, -40.0, 40..80) > mass(-40.0, 40.0, 40..80) + 15);
        assert!(mass(40.0, -40.0, 320..360) + 15 < mass(-40.0, 40.0, 320..360));
    }
}
