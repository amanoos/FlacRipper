//! The window's icon: a vinyl record with an amber-to-coral label, the same look as the page.
//! The pixels are drawn in `icon_pixels.rs` (shared with the build script, which embeds the same
//! picture in the `.exe` file). Windows uses this one in the window's title bar, in the task bar
//! and in Alt+Tab.

use tao::window::Icon;

use crate::icon_pixels::rgba;

/// Side of the square icon in pixels. Windows scales it down for the title bar and the task bar.
pub const SIZE: u32 = 128;

/// The window icon, or `None` if it could not be made (the window then has Windows' default).
pub fn window_icon() -> Option<Icon> {
    Icon::from_rgba(rgba(SIZE), SIZE, SIZE).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon_pixels::ico;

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

    #[test]
    fn the_ico_file_lists_every_size_and_its_offsets_land_inside_the_file() {
        let sizes = [16u32, 32, 48];
        let file = ico(&sizes);
        assert_eq!(&file[0..4], &[0, 0, 1, 0], "reserved, type icon");
        assert_eq!(u16::from_le_bytes([file[4], file[5]]), 3);
        let mut end = 0usize;
        for (n, size) in sizes.iter().enumerate() {
            let e = 6 + 16 * n;
            assert_eq!(u32::from(file[e]), *size);
            let len = u32::from_le_bytes(file[e + 8..e + 12].try_into().unwrap()) as usize;
            let off = u32::from_le_bytes(file[e + 12..e + 16].try_into().unwrap()) as usize;
            assert!(off + len <= file.len());
            end = end.max(off + len);
        }
        assert_eq!(end, file.len());
    }
}
