use std::hash::{DefaultHasher, Hash, Hasher as _};

use iced::alignment::Horizontal;
use iced::widget::{button, container, rule, text, Container};
use iced::Color;
use iced_fonts::bootstrap::icon_to_string;
use iced_fonts::{Bootstrap, BOOTSTRAP_FONT};

mod base;
mod date_time_widget;
mod menu_helpers;
mod running_entry;
mod tag_editor;
mod text_editor_ext;

pub use base::CustomWidget;
pub use date_time_widget::{DateTimeEditMessage, DateTimeWidget};
pub use menu_helpers::{
    default_button_text, menu_button, menu_icon, menu_select_item, menu_text,
    menu_text_disabled, top_level_menu_text,
};
pub use running_entry::{RunningEntry, RunningEntryMessage};
pub use tag_editor::{TagEditor, TagEditorMessage};
pub use text_editor_ext::{TextEditorExt, TextEditorMessage};

pub fn icon_text<'a>(icon: Bootstrap) -> text::Text<'a> {
    text(icon_to_string(icon)).font(BOOTSTRAP_FONT)
}

pub fn icon_button<'a, T>(icon: Bootstrap) -> button::Button<'a, T> {
    // `text.align_x` on purpose: the glyph is wider than the padded button, and
    // only text alignment centers the overflow. Hover redraws the whole button,
    // or the whole history row (see `TimeEntry::view`), so the tiny-skia damage
    // bug (see `project_badge`) does not show here.
    button(
        icon_text(icon)
            .align_x(Horizontal::Center)
            .width(iced::Length::Fill),
    )
}

fn dark_day_background(theme: &iced::Theme) -> Color {
    let base = theme.extended_palette().background.base.color;
    Color::from_rgb(base.r * 0.6, base.g * 0.6, base.b * 0.6)
}

/// Line between history entries: same color as the day header in dark themes.
pub fn entry_separator_style(theme: &iced::Theme) -> rule::Style {
    let mut style = rule::default(theme);
    if theme.extended_palette().is_dark {
        style.color = dark_day_background(theme);
    }
    style
}

/// Day header in the history: darker than the window in dark themes.
pub fn day_summary_style(theme: &iced::Theme) -> container::Style {
    let palette = theme.extended_palette();
    let (background, text_color) = if palette.is_dark {
        (dark_day_background(theme), Color::WHITE)
    } else {
        (palette.secondary.weak.color, palette.secondary.weak.text)
    };
    container::Style {
        background: Some(background.into()),
        text_color: Some(text_color),
        ..container::Style::default()
    }
}

/// Invisible: tiny-skia redraws a moved row only if its background differs.
pub fn repaint_marker(row: impl Hash) -> Color {
    let mut hasher = DefaultHasher::new();
    row.hash(&mut hasher);
    let [r, g, b, ..] = hasher.finish().to_le_bytes();
    Color::from_rgba8(r, g, b, 0.0)
}

/// A bare icon in the primary color, with a tinted background on hover.
pub fn play_button(
    theme: &iced::Theme,
    status: button::Status,
) -> button::Style {
    let primary = theme.extended_palette().primary;
    let mut style = button::Style {
        text_color: primary.base.color,
        ..button::Style::default()
    };
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.text_color = primary.strong.color;
        style.background = Some(primary.base.color.scale_alpha(0.2).into());
        style.border.radius = 2.0.into();
    }
    style
}

pub fn close_button<'a, T: Clone + 'a>(message: T) -> Container<'a, T> {
    Container::new(
        button(icon_text(Bootstrap::X).size(24).width(iced::Length::Shrink))
            .on_press(message)
            .style(button::text),
    )
    .align_x(Horizontal::Right)
    .width(iced::Length::Fill)
}

pub fn link<'a, T: Clone + 'a>(
    text: &'a str,
    url: String,
    after_open: impl Fn(String) -> T,
) -> button::Button<'a, T> {
    button(text)
        .style(|theme: &iced::Theme, status| button::Style {
            text_color: theme.extended_palette().primary.base.color,
            ..button::text(theme, status)
        })
        .on_press(after_open(url))
        .padding([0, 0])
}

#[cfg(test)]
mod test {
    use iced::{Color, Theme};

    use super::{day_summary_style, entry_separator_style, repaint_marker};

    #[test]
    fn repaint_marker_is_invisible_and_differs_between_rows() {
        assert_eq!(repaint_marker(1u64), repaint_marker(1u64));
        assert_ne!(repaint_marker(1u64), repaint_marker(2u64));
        assert!(repaint_marker(1u64).a.abs() < f32::EPSILON);
    }

    #[test]
    fn day_summary_is_darker_than_window_only_in_dark_theme() {
        let dark = day_summary_style(&Theme::Dracula);
        let window = Theme::Dracula.palette().background;
        let Some(iced::Background::Color(background)) = dark.background else {
            panic!("no background");
        };
        assert!(background.r < window.r && background.b < window.b);
        assert_eq!(dark.text_color, Some(Color::WHITE));

        let light = day_summary_style(&Theme::Light);
        let weak = Theme::Light.extended_palette().secondary.weak;
        assert_eq!(light.background, Some(weak.color.into()));
        assert_eq!(light.text_color, Some(weak.text));
    }

    #[test]
    fn separator_matches_day_header_only_in_dark_theme() {
        let dark = entry_separator_style(&Theme::Dracula);
        assert_eq!(
            day_summary_style(&Theme::Dracula).background,
            Some(dark.color.into())
        );
        assert_eq!(
            entry_separator_style(&Theme::Light).color,
            iced::widget::rule::default(&Theme::Light).color
        );
    }
}
