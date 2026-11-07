//! The window's icon: a vinyl record with an amber-to-coral label, the same look as the page.
//! It is drawn here from a few circles, so it needs no image file and no extra library. Windows
//! uses it in the window's title bar, in the task bar and in Alt+Tab.

use tao::window::Icon;

/// Side of the square icon in pixels. Windows scales it down for the title bar and the task bar.
pub const SIZE: u32 = 128;

const DISC: [f32; 3] = [27.0, 23.0, 36.0];
const GROOVE: [f32; 3] = [48.0, 43.0, 62.0];
const RIM: [f32; 3] = [120.0, 110.0, 150.0];
const AMBER: [f32; 3] = [245.0, 158.0, 11.0];
const CORAL: [f32; 3] = [232.0, 69.0, 96.0];

/// Colour and opacity (0 to 1) of the icon at a point, with x and y in -1..1 across the square.
fn sample(x: f32, y: f32) -> ([f32; 3], f32) {
    let r = (x * x + y * y).sqrt();
    if r > 0.94 {
        return (DISC, 0.0);
    }
    if r < 0.075 {
        return (DISC, 0.0); // the spindle hole
    }
    if r < 0.38 {
        // The label: amber at the top left to coral at the bottom right.
        let t = ((x + y) * 0.5 / 0.38 * 0.5 + 0.5).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        return (
            [
                mix(AMBER[0], CORAL[0]),
                mix(AMBER[1], CORAL[1]),
                mix(AMBER[2], CORAL[2]),
            ],
            1.0,
        );
    }
    if r > 0.89 {
        return (RIM, 1.0); // a thin light edge, so the record stands out on a dark task bar
    }
    // The record: a dark disc with a few lighter grooves and a soft sheen at the top left.
    let groove = (0.46..0.88).contains(&r) && ((r - 0.46) * 17.0).fract() < 0.22;
    let base = if groove { GROOVE } else { DISC };
    let sheen = ((-x - y) * 0.7).clamp(0.0, 1.0) * 0.18 * ((r - 0.38) / 0.5).clamp(0.0, 1.0);
    let lit = |c: f32| c + (255.0 - c) * sheen;
    ([lit(base[0]), lit(base[1]), lit(base[2])], 1.0)
}

/// The icon as straight RGBA bytes, `size` by `size`, antialiased by taking 3 by 3 samples a pixel.
pub fn rgba(size: u32) -> Vec<u8> {
    const N: u32 = 3;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
            for sy in 0..N {
                for sx in 0..N {
                    let x = ((px * N + sx) as f32 + 0.5) / (size * N) as f32 * 2.0 - 1.0;
                    let y = ((py * N + sy) as f32 + 0.5) / (size * N) as f32 * 2.0 - 1.0;
                    let (col, alpha) = sample(x, y);
                    for i in 0..3 {
                        c[i] += col[i] * alpha;
                    }
                    a += alpha;
                }
            }
            let n = (N * N) as f32;
            let covered = a.max(f32::MIN_POSITIVE);
            out.extend(c.iter().map(|v| (v / covered).round() as u8));
            out.push((a / n * 255.0).round() as u8);
        }
    }
    out
}

/// The window icon, or `None` if it could not be made (the window then has Windows' default).
pub fn window_icon() -> Option<Icon> {
    Icon::from_rgba(rgba(SIZE), SIZE, SIZE).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn the_icon_has_the_right_size_and_builds_a_window_icon() {
        assert_eq!(rgba(SIZE).len(), (SIZE * SIZE * 4) as usize);
        assert!(window_icon().is_some());
    }

    #[test]
    fn the_corners_and_the_spindle_hole_are_transparent() {
        let s = 64;
        let buf = rgba(s);
        assert_eq!(pixel(&buf, s, 0, 0)[3], 0);
        assert_eq!(pixel(&buf, s, s - 1, s - 1)[3], 0);
        assert_eq!(pixel(&buf, s, s / 2, s / 2)[3], 0);
    }

    #[test]
    fn the_record_is_solid_and_the_label_is_warm() {
        let s = 64;
        let buf = rgba(s);
        // On the record, outside the label.
        let on_disc = pixel(&buf, s, s / 2, 4);
        assert_eq!(on_disc[3], 255);
        // On the label, clear of the hole: red clearly above blue.
        let label = pixel(&buf, s, s / 2 + 10, s / 2);
        assert_eq!(label[3], 255);
        assert!(label[0] > label[2], "{label:?}");
    }
}
