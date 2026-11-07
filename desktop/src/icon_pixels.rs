//! The pixels of the icon: a vinyl record with an amber-to-coral label, the same look as the page,
//! drawn from a few circles. No image file and no image library. This file is shared: the window
//! uses it for its own icon (`icon.rs`) and `build.rs` uses it to make the `.ico` that is embedded
//! in the `.exe`, so the file in Explorer, on the task bar and in the Start menu looks the same.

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

/// A Windows `.ico` file holding the icon at the given sizes (each at most 255 pixels), as
/// uncompressed 32-bit images: no PNG encoder is needed and every Windows version reads them.
// Only the build script calls this; the window itself does not.
#[allow(dead_code)]
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &size in sizes {
        let rgba = rgba(size);
        let mut img = Vec::new();
        // BITMAPINFOHEADER: the height counts the colour rows and the mask rows.
        img.extend(40u32.to_le_bytes());
        img.extend((size as i32).to_le_bytes());
        img.extend((size as i32 * 2).to_le_bytes());
        img.extend(1u16.to_le_bytes());
        img.extend(32u16.to_le_bytes());
        img.extend([0u8; 24]);
        // Colour rows, bottom to top, as BGRA.
        for y in (0..size).rev() {
            for x in 0..size {
                let i = ((y * size + x) * 4) as usize;
                img.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        // The AND mask (all zero: the alpha channel decides), rows padded to 4 bytes.
        let row = (size.div_ceil(32) * 4) as usize;
        img.extend(vec![0u8; row * size as usize]);
        images.push(img);
    }
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, img) in sizes.iter().zip(&images) {
        out.push(size as u8);
        out.push(size as u8);
        out.extend([0u8, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}
