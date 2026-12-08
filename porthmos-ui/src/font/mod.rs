use iced::Font;
use iced::font::{Family, Weight};

pub const SANS: Font = Font::with_name("IBM Plex Sans");
pub const SANS_MEDIUM: Font = Font { weight: Weight::Medium, ..SANS };
pub const SANS_SEMIBOLD: Font = Font { weight: Weight::Semibold, ..SANS };
pub const MONO: Font = Font { family: Family::Name("IBM Plex Mono"), ..Font::MONOSPACE };

pub fn fonts() -> [&'static [u8]; 7] {
    [
        include_bytes!("../../fonts/IBMPlexSans-Regular.ttf"),
        include_bytes!("../../fonts/IBMPlexSans-Medium.ttf"),
        include_bytes!("../../fonts/IBMPlexSans-SemiBold.ttf"),
        include_bytes!("../../fonts/IBMPlexMono-Regular.ttf"),
        include_bytes!("../../fonts/IBMPlexMono-Medium.ttf"),
        include_bytes!("../../fonts/IBMPlexMono-Italic.ttf"),
        include_bytes!("../../fonts/IBMPlexMono-MediumItalic.ttf"),
    ]
}

#[cfg(test)]
mod tests;
