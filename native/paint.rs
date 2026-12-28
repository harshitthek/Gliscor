//! Keep the web view's SVG transform in the software renderer, which ignores
//! arbitrary item rotations. Parse the 32 contours once per window.
use crate::{AppWindow, Desk};
use image::{imageops, RgbaImage};
use resvg::{tiny_skia, usvg};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

fn wave(tree: &usvg::Tree, width: i32, height: i32, left: f32, right: f32) -> SharedPixelBuffer<Rgba8Pixel> {
    let (width, height) = (width.clamp(1, 2600) as u32, height.clamp(1, 1600) as u32);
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
    resvg::render(tree, matrix, &mut target);
    buffer
}

pub fn install(ui: &AppWindow) {
    let source = usvg::Tree::from_data(include_bytes!("ui/wave.svg"), &usvg::Options::default())
        .expect("embedded waveform");
    ui.global::<Desk>().on_wave(move |w, h, l, r| {
        Image::from_rgba8_premultiplied(wave(&source, w, h, l, r))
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
    if !matches!(modal, "settings" | "help" | "top-key" | "bottom-key") || desk.get_contrast() {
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
    fn the_two_ends_tilt_in_opposite_directions() {
        let tree = usvg::Tree::from_data(include_bytes!("ui/wave.svg"), &usvg::Options::default()).unwrap();
        let mass = |left, right, range: std::ops::Range<usize>| {
            let raster = wave(&tree, 400, 220, left, right);
            let mut weighted = 0u64;
            let mut total = 0u64;
            for (y, row) in raster.as_slice().chunks_exact(400).enumerate() {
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
