//! System tray icon (Windows only, see `Tray`); the icon drawing and the
//! show/hide decision are platform-independent so they are tested everywhere.

use iced::window;

pub const SIZE: u16 = 32;
/// Dracula primary, matches the dark theme accent.
pub const RUNNING_COLOR: [u8; 3] = [0xbd, 0x93, 0xf9];
pub const IDLE_COLOR: [u8; 3] = [0x9a, 0x9a, 0x9a];

pub const fn color(running: bool) -> [u8; 3] {
    if running {
        RUNNING_COLOR
    } else {
        IDLE_COLOR
    }
}

/// Filled anti-aliased circle, `SIZE`x`SIZE` RGBA.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn icon_rgba(running: bool) -> Vec<u8> {
    let [r, g, b] = color(running);
    let center = f32::from(SIZE) / 2.0;
    let radius = center - 1.0;
    (0..SIZE)
        .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let dx = f32::from(x) + 0.5 - center;
            let dy = f32::from(y) + 0.5 - center;
            let alpha = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            [r, g, b, (alpha * 255.0).round() as u8]
        })
        .collect()
}

/// A tray click hides a window the user can see; a hidden or minimized
/// window is brought back instead.
pub fn should_hide(mode: window::Mode, minimized: Option<bool>) -> bool {
    mode != window::Mode::Hidden && minimized != Some(true)
}

#[cfg(windows)]
pub use imp::{clicks, Tray};
#[cfg(not(windows))]
pub use stub::{clicks, Tray};

#[cfg(windows)]
mod imp {
    use tokio::sync::Notify;
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder,
        TrayIconEvent,
    };

    use super::{icon_rgba, SIZE};

    /// Left clicks; clicks arriving before the UI reads them merge into one.
    static CLICKS: Notify = Notify::const_new();

    fn icon(running: bool) -> Option<Icon> {
        let size = u32::from(SIZE);
        Icon::from_rgba(icon_rgba(running), size, size)
            .inspect_err(|e| log::error!("Failed to build tray icon: {e}"))
            .ok()
    }

    /// Must be created on the thread that runs the event loop: the tray
    /// receives its messages through that thread's message pump.
    #[derive(Default)]
    pub struct Tray(Option<TrayIcon>);

    impl std::fmt::Debug for Tray {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_tuple("Tray").field(&self.0.is_some()).finish()
        }
    }

    impl Tray {
        pub fn new() -> Self {
            // Set before the icon exists: tray-icon locks in "no handler"
            // forever on its first event, so a later set would be ignored.
            // Runs on the UI thread, must not block.
            TrayIconEvent::set_event_handler(Some(|event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    CLICKS.notify_one();
                }
            }));
            let mut builder =
                TrayIconBuilder::new().with_tooltip("Toggl Tracker");
            if let Some(icon) = icon(false) {
                builder = builder.with_icon(icon);
            }
            Self(
                builder
                    .build()
                    .inspect_err(|e| {
                        log::error!("Failed to create tray icon: {e}");
                    })
                    .ok(),
            )
        }

        pub fn set_running(&self, running: bool) {
            if let Some(tray) = &self.0 {
                if let Err(e) = tray.set_icon(icon(running)) {
                    log::error!("Failed to update tray icon: {e}");
                }
            }
        }
    }

    /// Emits on left-button clicks (on release) on the tray icon.
    pub fn clicks() -> iced::Subscription<()> {
        iced::Subscription::run(|| {
            iced::futures::stream::unfold((), |()| async {
                CLICKS.notified().await;
                Some(((), ()))
            })
        })
    }
}

#[cfg(not(windows))]
mod stub {
    #[derive(Debug, Default)]
    pub struct Tray;

    impl Tray {
        pub const fn new() -> Self {
            Self
        }

        #[expect(clippy::unused_self)]
        pub const fn set_running(&self, _running: bool) {}
    }

    pub fn clicks() -> iced::Subscription<()> {
        iced::Subscription::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], x: u16, y: u16) -> &[u8] {
        let i = (usize::from(y) * usize::from(SIZE) + usize::from(x)) * 4;
        &rgba[i..i + 4]
    }

    #[test]
    fn icon_is_a_colored_circle() {
        for running in [false, true] {
            let rgba = icon_rgba(running);
            assert_eq!(rgba.len(), usize::from(SIZE) * usize::from(SIZE) * 4);
            let [r, g, b] = color(running);
            assert_eq!(pixel(&rgba, SIZE / 2, SIZE / 2), [r, g, b, 255]);
            assert_eq!(pixel(&rgba, 0, 0)[3], 0, "corner is transparent");
        }
    }

    #[test]
    fn running_is_purple_idle_is_gray() {
        assert_eq!(color(true), [0xbd, 0x93, 0xf9]);
        let [r, g, b] = color(false);
        assert!(r == g && g == b, "idle icon is gray");
    }

    #[test]
    fn click_hides_only_a_visible_window() {
        use window::Mode::*;
        assert!(should_hide(Windowed, Some(false)));
        assert!(should_hide(Fullscreen, None));
        assert!(!should_hide(Windowed, Some(true)), "minimized -> show");
        assert!(!should_hide(Hidden, Some(false)), "hidden -> show");
        assert!(!should_hide(Hidden, None));
    }
}
