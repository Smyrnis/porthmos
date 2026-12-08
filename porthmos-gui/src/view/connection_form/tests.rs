use super::*;
use crate::connections::form::{FieldKind, FieldView, environment_choice};

fn field(label: &str, required: bool) -> FieldView {
    FieldView { key: "k".to_string(), label: label.to_string(), required, kind: FieldKind::Text(String::new()) }
}

#[test]
fn required_fields_get_a_star() {
    assert_eq!(field_label(&field("Host", true)), "Host *");
    assert_eq!(field_label(&field("Port", false)), "Port");
}

#[test]
fn the_missing_host_title_says_why() {
    assert_eq!(missing_title("web", false), "web is no longer in ~/.ssh/config");
    assert_eq!(missing_title("web", true), "web is hidden by a saved connection");
}

#[test]
fn the_secret_placeholder_follows_the_state() {
    assert_eq!(secret_placeholder(true, false), "Saved. Type to replace");
    assert_eq!(secret_placeholder(true, true), "Will be removed when you save");
    assert_eq!(secret_placeholder(false, false), "");
}

#[test]
fn the_chosen_environment_is_the_tier_shown_beside_the_title() {
    let environment = |value: &str| FieldView {
        key: "environment".to_string(),
        label: "Environment".to_string(),
        required: false,
        kind: FieldKind::Choice { choices: Vec::new(), selected: environment_choice(value) },
    };

    assert_eq!(chosen_tier(&[field("Host", true), environment("prod")]), Some(porthmos_core::EnvironmentTier::Prod));
    assert_eq!(chosen_tier(&[environment("")]), None);
    assert_eq!(chosen_tier(&[field("Host", true)]), None);
}

#[test]
fn the_chosen_swatch_has_the_accent_edge() {
    let palette = crate::theme::Palette::new(&crate::theme::ThemeSettings::default());
    let status = iced::widget::button::Status::Active;
    let color = palette.server[0];

    assert_eq!(swatch_face(color, true, &palette, status).border.color, palette.accent);
    assert_eq!(swatch_face(color, false, &palette, status).border.color, palette.line_strong);
}
