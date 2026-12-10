use std::sync::OnceLock;

use iced::Font;
use iced::font::{Family, Weight};

pub const SANS: Font = Font::with_name("IBM Plex Sans");
pub const SANS_MEDIUM: Font = Font { weight: Weight::Medium, ..SANS };
pub const SANS_SEMIBOLD: Font = Font { weight: Weight::Semibold, ..SANS };
pub const MONO: Font = Font { family: Family::Name("IBM Plex Mono"), ..Font::MONOSPACE };

static TERMINAL: OnceLock<Font> = OnceLock::new();
static CODE: OnceLock<Font> = OnceLock::new();

fn named(family: &str) -> Font {
    // The name lives for the whole run and is set at most once per role, so leaking it is bounded.
    Font { family: Family::Name(Box::leak(family.to_string().into_boxed_str())), ..Font::MONOSPACE }
}

/// Chooses the monospace fonts for the terminal and for code views. Call once at startup;
/// a later call is ignored. `None` keeps the bundled IBM Plex Mono.
pub fn set_mono_fonts(terminal: Option<&str>, code: Option<&str>) {
    if let Some(name) = terminal {
        let _ = TERMINAL.set(named(name));
    }
    if let Some(name) = code {
        let _ = CODE.set(named(name));
    }
}

pub fn terminal_mono() -> Font {
    TERMINAL.get().copied().unwrap_or(MONO)
}

pub fn code_mono() -> Font {
    CODE.get().copied().unwrap_or(MONO)
}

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
