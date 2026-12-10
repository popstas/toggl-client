//! System tray icon (Windows only, see `Tray`); the icon drawing and the
//! show/hide decision are platform-independent so they are tested everywhere.

use std::time::{Duration, Instant};

use iced::window;

use crate::entities::Project;
use crate::time_entry::TimeEntry;

#[cfg(any(windows, test))]
pub const SIZE: u16 = 32;
#[cfg(any(windows, test))]
/// Dracula primary, matches the dark theme accent.
pub const RUNNING_COLOR: [u8; 3] = [0xbd, 0x93, 0xf9];
#[cfg(any(windows, test))]
pub const IDLE_COLOR: [u8; 3] = [0x9a, 0x9a, 0x9a];
const IDLE_TOOLTIP: &str = "Toggl Tracker";
/// Windows truncates longer tray tooltips; counted in UTF-16 units.
const TOOLTIP_LIMIT: usize = 127;

#[cfg(any(windows, test))]
pub const fn color(running: bool) -> [u8; 3] {
    if running {
        RUNNING_COLOR
    } else {
        IDLE_COLOR
    }
}

/// Tray hover text: what is being tracked right now.
pub fn tooltip(running: Option<&TimeEntry>, projects: &[Project]) -> String {
    let Some(entry) = running else {
        return IDLE_TOOLTIP.to_owned();
    };
    let description = entry
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .unwrap_or("(no description)");
    let text = Option::<Project>::from(entry.project(projects)).map_or_else(
        || description.to_owned(),
        |p| format!("{description} — {}", p.name),
    );
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= TOOLTIP_LIMIT
        })
        .collect()
}

#[cfg(any(windows, test))]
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

/// How far apart losing focus and pressing the tray icon may be for the
/// window to still count as focused at the press.
const FOCUS_STEAL_GAP: Duration = Duration::from_millis(500);

/// Was the window focused when the tray icon was pressed? Windows hands
/// focus to the taskbar on the press itself, so a window that lost focus
/// around the press time counts as focused.
pub fn was_focused(
    focused: bool,
    unfocused_at: Option<Instant>,
    pressed_at: Instant,
) -> bool {
    focused
        || unfocused_at.is_some_and(|t| {
            t.max(pressed_at).duration_since(t.min(pressed_at))
                < FOCUS_STEAL_GAP
        })
}

/// A tray click hides only a visible window that had focus; a window under
/// others is brought to front, a hidden or minimized one is shown.
pub fn should_hide(
    mode: window::Mode,
    minimized: Option<bool>,
    focused: bool,
) -> bool {
    focused && mode != window::Mode::Hidden && minimized != Some(true)
}

#[cfg(windows)]
pub use imp::{clicks, Tray};
#[cfg(not(windows))]
pub use stub::{clicks, Tray};

#[cfg(windows)]
mod imp {
    use std::sync::{Mutex, PoisonError};
    use std::time::Instant;

    use tokio::sync::Notify;
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder,
        TrayIconEvent,
    };

    use super::{icon_rgba, IDLE_TOOLTIP, SIZE};

    /// Left clicks; clicks arriving before the UI reads them merge into one.
    static CLICKS: Notify = Notify::const_new();
    /// When the left button went down on the icon: focus is lost by then.
    static PRESSED_AT: Mutex<Option<Instant>> = Mutex::new(None);

    fn pressed_at() -> std::sync::MutexGuard<'static, Option<Instant>> {
        PRESSED_AT.lock().unwrap_or_else(PoisonError::into_inner)
    }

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
                    button_state,
                    ..
                } = event
                {
                    match button_state {
                        MouseButtonState::Down => {
                            *pressed_at() = Some(Instant::now());
                        }
                        MouseButtonState::Up => CLICKS.notify_one(),
                    }
                }
            }));
            let mut builder = TrayIconBuilder::new().with_tooltip(IDLE_TOOLTIP);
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

        pub fn set_tooltip(&self, text: &str) {
            if let Some(tray) = &self.0 {
                if let Err(e) = tray.set_tooltip(Some(text)) {
                    log::error!("Failed to update tray tooltip: {e}");
                }
            }
        }
    }

    /// Emits on left-button clicks (on release) on the tray icon, with the
    /// time the button was pressed.
    pub fn clicks() -> iced::Subscription<Instant> {
        iced::Subscription::run(|| {
            iced::futures::stream::unfold((), |()| async {
                CLICKS.notified().await;
                let at = pressed_at().take().unwrap_or_else(Instant::now);
                Some((at, ()))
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

        #[expect(clippy::unused_self)]
        pub const fn set_tooltip(&self, _text: &str) {}
    }

    pub fn clicks() -> iced::Subscription<std::time::Instant> {
        iced::Subscription::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::ProjectId;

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
    fn click_hides_only_a_visible_focused_window() {
        use window::Mode::*;
        assert!(should_hide(Windowed, Some(false), true));
        assert!(should_hide(Fullscreen, None, true));
        assert!(
            !should_hide(Windowed, Some(false), false),
            "behind -> front"
        );
        assert!(
            !should_hide(Windowed, Some(true), true),
            "minimized -> show"
        );
        assert!(!should_hide(Hidden, Some(false), true), "hidden -> show");
        assert!(!should_hide(Hidden, None, false));
    }

    #[test]
    fn focus_lost_around_the_press_still_counts() {
        let press = Instant::now() + Duration::from_secs(10);
        let ms = Duration::from_millis;
        let before = |d| press.checked_sub(ms(d));
        assert!(was_focused(true, None, press));
        assert!(!was_focused(false, None, press));
        // The taskbar takes focus on the press; the app may see it a bit
        // before or after the press time
        assert!(was_focused(false, before(20), press));
        assert!(was_focused(false, Some(press + ms(20)), press));
        assert!(!was_focused(false, before(2000), press));
        assert!(!was_focused(false, Some(press + ms(2000)), press));
    }

    fn entry(description: Option<&str>, project: Option<u64>) -> TimeEntry {
        TimeEntry {
            description: description.map(str::to_owned),
            project_id: project.map(ProjectId::new),
            ..Default::default()
        }
    }

    #[test]
    fn tooltip_names_the_running_entry() {
        let projects = [Project {
            id: ProjectId::new(1),
            name: "Work".to_owned(),
            active: true,
            color: "#000000".to_owned(),
        }];
        let tip = |d, p| tooltip(Some(&entry(d, p)), &projects);
        assert_eq!(tooltip(None, &projects), "Toggl Tracker");
        assert_eq!(tip(Some("Fix bug"), None), "Fix bug");
        assert_eq!(tip(Some("Fix bug"), Some(1)), "Fix bug — Work");
        assert_eq!(tip(Some("Fix bug"), Some(2)), "Fix bug");
        assert_eq!(tip(None, None), "(no description)");
        assert_eq!(tip(Some("  "), Some(1)), "(no description) — Work");
    }

    #[test]
    fn tooltip_fits_the_windows_limit_in_utf16() {
        let tip = |d: &str| tooltip(Some(&entry(Some(d), None)), &[]);
        assert_eq!(tip(&"я".repeat(200)), "я".repeat(127));
        // Each emoji takes two UTF-16 units: 63 fit, the 64th is not split
        assert_eq!(tip(&"🦀".repeat(100)), "🦀".repeat(63));
    }
}
