use std::borrow::Cow;
use std::sync::Once;

use iced::advanced::graphics::text::{Paragraph, cosmic_text::fontdb, font_system};
use iced::advanced::text::{self, Paragraph as _};
use iced::alignment::Vertical;
use iced::font::{Style, Weight};
use iced::{Font, Pixels, Size};

use super::*;

const SIZE: f32 = 13.0;

fn shaped(content: &str, font: Font) -> Paragraph {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| {
        for bytes in fonts() {
            font_system().write().unwrap().load_font(Cow::Borrowed(bytes));
        }
    });
    Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(SIZE),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    })
}

fn faces(content: &str, font: Font) -> Vec<(String, u16, fontdb::Style)> {
    let paragraph = shaped(content, font);
    let ids: Vec<fontdb::ID> =
        paragraph.buffer().layout_runs().flat_map(|run| run.glyphs.iter().map(|glyph| glyph.font_id)).collect();
    let mut system = font_system().write().unwrap();
    let database = system.raw().db();
    ids.into_iter()
        .map(|id| {
            let face = database.face(id).unwrap();
            (face.families[0].0.clone(), face.weight.0, face.style)
        })
        .collect()
}

fn drawn_with(content: &str, font: Font, family: &str, weight: u16, style: fontdb::Style) {
    let found = faces(content, font);

    assert!(!found.is_empty());
    for face in found {
        assert_eq!((face.0.as_str(), face.1, face.2), (family, weight, style), "{content:?} in {font:?}");
    }
}

#[test]
fn interface_text_is_drawn_with_the_bundled_sans_in_english_and_greek() {
    for content in ["Settings 0123", "Ρυθμίσεις αρχείων"] {
        drawn_with(content, SANS, "IBM Plex Sans", 400, fontdb::Style::Normal);
        drawn_with(content, SANS_MEDIUM, "IBM Plex Sans", 500, fontdb::Style::Normal);
        drawn_with(content, SANS_SEMIBOLD, "IBM Plex Sans", 600, fontdb::Style::Normal);
    }
}

#[test]
fn every_terminal_style_has_its_own_mono_face_with_one_width() {
    let styles = [
        (Weight::Normal, Style::Normal, 400, fontdb::Style::Normal),
        (Weight::Medium, Style::Normal, 500, fontdb::Style::Normal),
        (Weight::Normal, Style::Italic, 400, fontdb::Style::Italic),
        (Weight::Medium, Style::Italic, 500, fontdb::Style::Italic),
    ];
    let cell = shaped("M", MONO).min_bounds().width;

    for (weight, style, number, drawn) in styles {
        let font = Font { weight, style, ..MONO };
        drawn_with("ls -lh /var/log", font, "IBM Plex Mono", number, drawn);
        for content in ["iiiiiiiiii", "MMMMMMMMMM"] {
            let width = shaped(content, font).min_bounds().width;
            assert!((width - cell * 10.0).abs() < 0.5, "{content} in {font:?}: {width} against cells of {cell}");
        }
    }
}

#[test]
fn greek_in_the_mono_font_falls_back_instead_of_going_missing() {
    let paragraph = shaped("αβγ", MONO);
    let glyphs: Vec<u16> =
        paragraph.buffer().layout_runs().flat_map(|run| run.glyphs.iter().map(|glyph| glyph.glyph_id)).collect();

    assert_eq!(glyphs.len(), 3);
}

#[test]
fn body_text_stays_within_the_width_the_views_budget_for_a_character() {
    const BUDGET: f32 = 7.5;

    for content in ["deploy-production_backup 2026-12-09.tar.gz", "/home/tester/Documents/reports"] {
        let average = shaped(content, SANS).min_bounds().width / content.chars().count() as f32;
        assert!(average <= BUDGET, "{content}: {average}");
    }
}
