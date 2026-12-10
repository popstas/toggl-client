use iced::widget::{container, text, Container};
use iced::Color;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectId(u64);

impl ProjectId {
    #[cfg(test)]
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
}

impl std::fmt::Display for ProjectId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Minimal WCAG contrast for small text.
const MIN_CONTRAST: f32 = 4.5;

fn contrast(a: Color, b: Color) -> f32 {
    let luminance = |c: Color| {
        let [red, green, blue, _] = c.into_linear();
        0.0722f32.mul_add(blue, 0.2126f32.mul_add(red, 0.7152 * green))
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn mix(from: Color, to: Color, share: f32) -> Color {
    Color::from_rgb(
        (to.r - from.r).mul_add(share, from.r),
        (to.g - from.g).mul_add(share, from.g),
        (to.b - from.b).mul_add(share, from.b),
    )
}

/// White or black, whichever is more visible on `background`.
fn foreground_for(background: Color) -> Color {
    if contrast(Color::WHITE, background) > contrast(Color::BLACK, background) {
        Color::WHITE
    } else {
        Color::BLACK
    }
}

/// `color` itself if it is readable on `background`, otherwise lightened
/// (or darkened) just enough to be.
fn readable_on(color: Color, background: Color) -> Color {
    let target = foreground_for(background);
    (0u8..10)
        .map(|step| mix(color, target, f32::from(step) / 10.0))
        .find(|c| contrast(*c, background) >= MIN_CONTRAST)
        .unwrap_or(target)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub active: bool,
    pub color: String,
}

impl std::fmt::Display for Project {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

impl Project {
    pub fn parsed_color(&self) -> iced::Color {
        iced::Color::parse(&self.color).expect("Project color must be valid")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum MaybeProject {
    Some(Project),
    #[default]
    None,
}

impl std::fmt::Display for MaybeProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Some(p) => p.fmt(f),
            Self::None => f.write_str("---"),
        }
    }
}

impl From<Project> for MaybeProject {
    fn from(value: Project) -> Self {
        Self::Some(value)
    }
}

impl From<Option<Project>> for MaybeProject {
    fn from(value: Option<Project>) -> Self {
        value.map_or(Self::None, Self::Some)
    }
}

impl From<MaybeProject> for Option<Project> {
    fn from(val: MaybeProject) -> Self {
        match val {
            MaybeProject::Some(p) => Some(p),
            MaybeProject::None => None,
        }
    }
}

impl MaybeProject {
    pub const fn id(&self) -> Option<ProjectId> {
        match self {
            Self::Some(p) => Some(p.id),
            Self::None => None,
        }
    }

    /// Project name in the project color. `background` is what the text is
    /// drawn on, `None` for the theme background.
    pub fn project_badge<'a, T: 'a>(
        &self,
        background: Option<Color>,
    ) -> Container<'a, T> {
        let (name, color) = match self {
            Self::Some(p) => (p.name.clone(), Some(p.parsed_color())),
            Self::None => ("No project".to_owned(), None),
        };
        let label = text(name).size(12).wrapping(text::Wrapping::None).style(
            move |theme: &iced::Theme| {
                let background =
                    background.unwrap_or_else(|| theme.palette().background);
                let color = color.map_or_else(
                    || mix(foreground_for(background), background, 0.35),
                    |c| readable_on(c, background),
                );
                text::Style { color: Some(color) }
            },
        );
        // Align with a container, never the text itself: iced 0.13 tiny-skia
        // ignores text alignment in damage bounds and erases parts on hover
        container(label).center_y(22)
    }
}

#[cfg(test)]
mod test {
    use iced::{color, Color};

    use super::{contrast, readable_on, MIN_CONTRAST};

    #[test]
    fn readable_color_is_kept() {
        let yellow = color!(0xf5c518);
        assert_eq!(readable_on(yellow, color!(0x161616)), yellow);
    }

    #[test]
    fn unreadable_color_is_adjusted() {
        for (color, background) in [
            (color!(0x525266), color!(0x161616)),
            (color!(0x465bb3), color!(0x333333)),
            (color!(0xc7af14), Color::WHITE),
        ] {
            let adjusted = readable_on(color, background);
            assert_ne!(adjusted, color);
            assert!(contrast(adjusted, background) >= MIN_CONTRAST);
        }
    }
}
