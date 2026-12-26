//! Where a dragged tab goes.

use paseo_workspaces::{DropPlace, Insertion, Side};

#[test]
fn the_middle_takes_the_tab_and_the_sides_split() {
    let at = |x, y| DropPlace::at((x, y), (1000., 500.));
    assert_eq!(at(500., 250.), DropPlace::Middle);
    assert_eq!(at(300., 150.), DropPlace::Middle);
    for (x, y, side) in [
        (200., 250., Side::Left),
        (900., 250., Side::Right),
        (500., 20., Side::Above),
        (500., 480., Side::Below),
        // In a corner, left and right win.
        (150., 1., Side::Left),
        (850., 499., Side::Right),
        // Between the edge and the middle, the nearest end wins.
        (200., 100., Side::Above),
        (160., 170., Side::Left),
    ] {
        assert_eq!(at(x, y), DropPlace::Beside(side), "{x}, {y}");
    }
}

#[test]
fn a_tab_goes_before_or_after_the_one_below_the_mouse() {
    let to = |over, is_after, from| {
        let Insertion { mark, index } = Insertion::new(over, is_after, from);
        (mark, index)
    };
    assert_eq!(to(2, false, None), (2, 2));
    assert_eq!(to(2, true, None), (3, 3));
    // In its own row it leaves a gap.
    assert_eq!(to(3, true, Some(1)), (4, 3));
    assert_eq!(to(0, false, Some(2)), (0, 0));
    assert_eq!(to(2, false, Some(2)), (2, 2));
    assert_eq!(to(2, true, Some(2)), (3, 2));
}
