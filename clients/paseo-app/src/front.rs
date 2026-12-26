//! Decides which window an opened link or a clicked notice goes to.

use gpui::{AnyWindowHandle, App};

/// As in Paseo: the wanted one if it is still open, else the one with the focus, else the first that
/// can be seen, else the first.
fn choose<W: Copy + PartialEq>(
    wanted: Option<W>,
    focused: Option<W>,
    visible: &[W],
    open: &[W],
) -> Option<W> {
    let is_open = |window: &W| open.contains(window);
    wanted
        .filter(is_open)
        .or(focused.filter(is_open))
        .or_else(|| visible.iter().copied().find(is_open))
        .or_else(|| open.first().copied())
}

/// Shows the window and gives it the focus. `None` if the app has none.
pub(crate) fn bring(wanted: Option<AnyWindowHandle>, cx: &mut App) -> Option<AnyWindowHandle> {
    let visible = cx.window_stack().unwrap_or_default();
    let window = choose(wanted, cx.active_window(), &visible, &cx.windows())?;
    cx.activate(true);
    window
        .update(cx, |_, window, _| window.activate_window())
        .ok()?;
    Some(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wanted_window_comes_first_and_any_window_is_better_than_none() {
        let open = [1, 2, 3, 4];
        assert_eq!(choose(Some(4), Some(3), &[2], &open), Some(4));
        assert_eq!(choose(Some(9), Some(3), &[2], &open), Some(3));
        assert_eq!(choose(None, Some(9), &[9, 2], &open), Some(2));
        assert_eq!(choose(None, None, &[], &open), Some(1));
        assert_eq!(choose(Some(1), Some(1), &[1], &[]), None);
    }
}
