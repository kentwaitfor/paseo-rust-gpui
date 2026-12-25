//! Whether the system wants less motion on the screen. Then nothing fades, turns or shimmers.

use gpui::{Context, Window};
use paseo_ui::shell::Shell;

/// People change it in another program, so it is read again when they come back to this one.
pub(crate) fn follow(window: &mut Window, cx: &mut Context<Shell>) {
    read(cx);
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            read(cx);
        }
    })
    .detach();
}

#[cfg(not(target_os = "linux"))]
fn read(cx: &mut Context<Shell>) {
    cx.set_reduce_motion(is_reduced());
}

#[cfg(target_os = "macos")]
fn is_reduced() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(target_os = "ios")]
fn is_reduced() -> bool {
    objc2_ui_kit::UIAccessibilityIsReduceMotionEnabled()
}

#[cfg(target_family = "wasm")]
fn is_reduced() -> bool {
    web_sys::window()
        .and_then(|window| {
            window
                .match_media("(prefers-reduced-motion: reduce)")
                .ok()?
        })
        .is_some_and(|query| query.matches())
}

/// The desktop answers later. One that doesn't know the question changes nothing.
#[cfg(target_os = "linux")]
fn read(cx: &mut Context<Shell>) {
    use gpui::AppContext as _;

    let asked = cx.background_spawn(is_reduced());
    cx.spawn(async move |_, cx| {
        if let Some(is_reduced) = asked.await {
            cx.update(|cx| cx.set_reduce_motion(is_reduced));
        }
    })
    .detach();
}

#[cfg(target_os = "linux")]
async fn is_reduced() -> Option<bool> {
    use ashpd::desktop::settings::{ReducedMotion, Settings};

    let settings = Settings::new().await.ok()?;
    if let Ok(told) = settings.reduced_motion().await {
        return Some(told == ReducedMotion::ReducedMotion);
    }
    // Older desktops only have GNOME's switch for all animations.
    let animates = settings
        .read::<bool>("org.gnome.desktop.interface", "enable-animations")
        .await;
    animates.ok().map(|animates| !animates)
}
