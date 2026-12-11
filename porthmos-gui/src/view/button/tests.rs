use iced::Color;
use iced::widget::button::Status;

use super::flat;
use crate::theme::{Palette, ThemeSettings, palette_for};
use porthmos_core::theme::{ColorScheme, Rgb};
use porthmos_ui::button::{Kind, face};

fn palette() -> Palette {
    palette_for(&ThemeSettings::default())
}

fn background(style: &iced::widget::button::Style) -> Color {
    match style.background {
        Some(iced::Background::Color(color)) => color,
        other => panic!("expected a plain color, got {other:?}"),
    }
}

#[test]
fn only_a_chosen_button_has_an_outline() {
    let palette = palette();

    for status in [Status::Active, Status::Hovered, Status::Pressed] {
        for kind in [Kind::Ghost, Kind::Subtle, Kind::Primary, Kind::Danger] {
            assert_eq!(face(&palette, kind, status).border.width, 0.0, "{kind:?} {status:?}");
        }
        assert_eq!(face(&palette, Kind::Chosen, status).border.width, 1.0);
        assert_eq!(face(&palette, Kind::Chosen, status).border.color, palette.accent);
    }
}

#[test]
fn a_ghost_button_has_no_fill_until_hovered() {
    let palette = palette();

    assert_eq!(background(&face(&palette, Kind::Ghost, Status::Active)), Color::TRANSPARENT);
    assert!(background(&face(&palette, Kind::Ghost, Status::Hovered)).a > 0.0);
    assert!(
        background(&face(&palette, Kind::Ghost, Status::Pressed)).a
            > background(&face(&palette, Kind::Ghost, Status::Hovered)).a
    );
}

#[test]
fn the_fills_tell_the_kinds_apart_and_deepen_on_hover_and_press() {
    let palette = palette();
    let rest = |kind| background(&face(&palette, kind, Status::Active));

    assert_eq!(rest(Kind::Subtle), palette.raised);
    assert_eq!(rest(Kind::Primary), palette.accent);
    for kind in [Kind::Subtle, Kind::Primary, Kind::Chosen] {
        let hovered = background(&face(&palette, kind, Status::Hovered));
        let pressed = background(&face(&palette, kind, Status::Pressed));
        assert_ne!(hovered, rest(kind), "{kind:?}");
        assert_ne!(pressed, hovered, "{kind:?}");
    }
    assert_eq!(face(&palette, Kind::Danger, Status::Active).text_color, palette.err);
}

#[test]
fn a_disabled_button_is_dim_and_never_looks_primary() {
    let palette = palette();

    for kind in [Kind::Ghost, Kind::Subtle, Kind::Primary, Kind::Danger, Kind::Chosen] {
        let style = face(&palette, kind, Status::Disabled);
        assert_eq!(style.text_color, palette.fg_dim);
        assert_ne!(background(&style), palette.accent);
    }
}

#[test]
fn button_text_is_readable_on_every_fill_of_every_scheme() {
    let to_rgb = |color: Color| {
        Rgb((color.r * 255.0).round() as u8, (color.g * 255.0).round() as u8, (color.b * 255.0).round() as u8)
    };

    for scheme in [ColorScheme::dark(), ColorScheme::light(), ColorScheme::high_contrast()] {
        let palette = palette_for(&ThemeSettings::default().with_scheme(scheme));
        for kind in [Kind::Subtle, Kind::Primary, Kind::Danger, Kind::Chosen] {
            for status in [Status::Active, Status::Hovered, Status::Pressed] {
                let style = face(&palette, kind, status);
                let ratio = to_rgb(style.text_color).contrast(to_rgb(background(&style)));
                assert!(ratio >= 4.5, "{kind:?} {status:?} light={} is {ratio:.2}", palette.light);
            }
        }
    }
}

#[test]
fn flat_buttons_are_transparent_until_hovered() {
    let style = flat(&palette(), Color::WHITE, true);

    assert_eq!(background(&style(&iced::Theme::Dark, Status::Active)), Color::TRANSPARENT);
    assert_ne!(background(&style(&iced::Theme::Dark, Status::Hovered)), Color::TRANSPARENT);
}

#[test]
fn a_flat_button_that_cannot_act_never_highlights() {
    let style = flat(&palette(), Color::WHITE, false);

    assert_eq!(background(&style(&iced::Theme::Dark, Status::Hovered)), Color::TRANSPARENT);
}

fn palette_with_surface(surface: Rgb) -> Palette {
    let scheme = ColorScheme { surface, ..ColorScheme::dark() };
    palette_for(&ThemeSettings::default().with_scheme(scheme))
}

#[test]
fn the_flat_hover_fill_comes_from_the_palette() {
    let palette = palette_with_surface(Rgb(0x30, 0x10, 0x50));
    let style = flat(&palette, Color::WHITE, true);

    let hovered = background(&style(&iced::Theme::Dark, Status::Hovered));

    assert!(hovered.b > palette.surface.b);
}

mod nav {
    use iced::widget::button::Status;

    use super::{background, palette, palette_with_surface};
    use crate::view::button::nav_face;
    use porthmos_core::theme::Rgb;

    #[test]
    fn an_unselected_item_is_transparent_until_hovered() {
        let palette = palette();

        assert_eq!(background(&nav_face(&palette, false, Status::Active)), iced::Color::TRANSPARENT);
        assert_ne!(background(&nav_face(&palette, false, Status::Hovered)), iced::Color::TRANSPARENT);
    }

    #[test]
    fn the_selected_item_is_filled_like_the_selected_row_of_a_file_list() {
        let palette = palette();

        for status in [Status::Active, Status::Hovered, Status::Pressed] {
            assert_eq!(background(&nav_face(&palette, true, status)), palette.row_focus);
        }
    }

    #[test]
    fn text_is_bright_for_the_selected_item_and_normal_for_the_rest() {
        let palette = palette();

        assert_eq!(nav_face(&palette, true, Status::Active).text_color, palette.fg_focus);
        assert_eq!(nav_face(&palette, false, Status::Active).text_color, palette.fg);
    }

    #[test]
    fn the_hover_fill_comes_from_the_palette() {
        let palette = palette_with_surface(Rgb(0x30, 0x10, 0x50));

        let hovered = background(&nav_face(&palette, false, Status::Hovered));

        assert!(hovered.b > palette.surface.b);
    }

    #[test]
    fn a_selected_item_has_control_corners() {
        let palette = palette();

        assert_eq!(nav_face(&palette, true, Status::Active).border.radius, crate::view::radius::CONTROL.into());
    }

    #[test]
    fn an_item_has_no_border() {
        let palette = palette();

        for selected in [false, true] {
            assert_eq!(nav_face(&palette, selected, Status::Active).border.width, 0.0);
        }
    }
}

#[test]
fn the_send_button_is_a_square_in_the_accent_and_fades_when_it_cannot_be_pressed() {
    let palette = palette();

    let ready = super::round_face(&palette, true, Status::Active);
    let idle = super::round_face(&palette, false, Status::Disabled);

    assert_eq!(ready.background, Some(palette.accent.into()));
    assert_eq!(ready.text_color, palette.bg);
    assert_eq!(ready.border.radius.top_left, 0.0);
    assert_eq!(idle.background, Some(palette.surface.into()));
    assert_eq!(idle.border.color, palette.line);
}
