//! Device geometry used for both immediate growth and interactive tracking.

use super::{WindowBorderOffset, minimum_frame_size};
use gpui::{px, size};

/// A cached physical limit or scaling the border twice would change the minimum after a DPI move.
#[test]
fn min_size_uses_current_dpi_and_native_borders() {
    let frame = WindowBorderOffset::default();
    let minimum = size(px(501.), px(301.));
    for (scale, border_width, border_height, expected) in [
        (1., 16, 39, size(517, 340)),
        (1.5, 24, 58, size(775, 509)),
        (2., 32, 78, size(1034, 680)),
    ] {
        frame.width_offset.set(border_width);
        frame.height_offset.set(border_height);
        assert_eq!(minimum_frame_size(minimum, scale, &frame), expected);
    }
}
