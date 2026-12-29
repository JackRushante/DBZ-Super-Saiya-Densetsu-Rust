//! The Dragon Radar: the original draws the radar itself (a round map with its dots, which A zooms and B leaves), and
//! that picture stays. The HD gives it a frame with its name and its keys.

use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{LARGE_TEXT, SMALL_TEXT, palette};
use crate::options::video::Aspect;

use super::parts::ground;

/// The radar's picture in the 1280 x 720 space: the box around the device the original draws.
pub const PICTURE: Rect = Rect::new(370.0, 106.0, 540.0, 464.0);

/// The plain ground shown while the radar is on its way, over the original's windows.
#[must_use]
pub fn radar_cover() -> DrawList {
    let mut list = DrawList::new();
    ground(&mut list);
    list
}

/// The frame around the radar. Nothing is drawn over [`PICTURE`].
#[must_use]
pub fn radar_screen(aspect: Aspect) -> DrawList {
    let mut list = DrawList::new();
    let picture = super::over_picture(PICTURE, aspect);
    let outer = picture.grow(14.0);
    // The frame as four bands, so the picture inside stays clear: dark red, orange, dark red, like a window's.
    for (grow, colour) in
        [(14.0, palette::DARK_RED), (12.0, palette::ORANGE), (4.0, palette::DARK_RED)]
    {
        let rect = picture.grow(grow);
        let width = if grow > 12.0 {
            2.0
        } else if grow > 4.0 {
            8.0
        } else {
            4.0
        };
        list.push(Op::Outline { rect, width, color: colour });
    }
    let title = Rect::new(outer.x + 30.0, outer.y - 76.0, outer.w - 60.0, 66.0);
    list.push(Op::Window { rect: title });
    list.text(640.0, title.middle_y(), "Dragon Radar", LARGE_TEXT, palette::BLACK, Align::Centre);
    let keys = Rect::new(outer.x + 30.0, outer.bottom() + 10.0, outer.w - 60.0, 56.0);
    list.push(Op::Window { rect: keys });
    list.text(
        640.0,
        keys.middle_y(),
        "A  Zoom        B  Close",
        SMALL_TEXT,
        palette::DARK_RED,
        Align::Centre,
    );
    list
}
