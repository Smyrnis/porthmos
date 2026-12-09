use crate::view::radius;
use iced::widget::button::{self, Status};
use iced::widget::{
    button as button_widget, checkbox, column, container, mouse_area, pick_list, row, scrollable, space, stack,
    text_input, tooltip,
};
use iced::{Alignment, Background, Border, Color, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{EnvironmentTier, ServerColor};
use porthmos_ui::SANS;
use porthmos_ui::card::{card, heading};
use porthmos_ui::elevation::{Level, floating};

use super::button::{Look, compact_button, flat, hinted, text_button};
use super::{bold_label, label, wrapped_label};
use crate::app::{App, Message};
use crate::connections::form::{
    Choice, FieldKind, FieldView, FormState, Section, color_choice, color_choices, environment_choice,
    environment_choices, policy_choice, policy_choices,
};
use crate::connections::trial::{TestPrompt, TestState, describe};
use crate::connections::{LabelsState, MissingChoice, Screen};
use crate::dialogs::Typed;
use crate::theme::{Palette, server_color};
use crate::view::spacing::{LG, MD, SM, TIGHT};

const SWATCH: f32 = 20.0;
const CHOSEN_EDGE: f32 = 1.5;
const SMALL_WIDTH: f32 = 440.0;
const MARGIN: f32 = 16.0;
const LABEL_WIDTH: f32 = 130.0;
const DIALOG_CHROME: f32 = 160.0;

pub fn chosen_tier(fields: &[FieldView]) -> Option<EnvironmentTier> {
    fields.iter().filter(|field| field.key == "environment").find_map(|field| match &field.kind {
        FieldKind::Choice { selected, .. } => EnvironmentTier::parse(&selected.value),
        _ => None,
    })
}

pub fn field_label(field: &FieldView) -> String {
    let shown = tr(&field.label);
    if field.required { i18n::text_with("gui.form.required", &[("label", &shown)]) } else { shown }
}

pub fn missing_title(name: &str, shadowed: bool) -> String {
    if shadowed {
        i18n::text_with("missing.item_hidden", &[("name", name)])
    } else {
        i18n::text_with("connection.no_longer_in_ssh_config", &[("name", name)])
    }
}

pub fn secret_placeholder(saved: bool, forgotten: bool) -> String {
    match (saved, forgotten) {
        (true, true) => tr("Will be removed when you save"),
        (true, false) => tr("Saved. Type to replace"),
        (false, _) => String::new(),
    }
}

fn input<'a>(placeholder: &str, value: &str, palette: &Palette) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value).size(porthmos_ui::text::BODY).font(SANS).style(crate::view::input::style(palette))
}

fn control<'a>(state: &'a FormState, field: &FieldView, palette: &Palette) -> Element<'a, Message> {
    let key = field.key.clone();
    match &field.kind {
        FieldKind::Text(value) => input("", value, palette)
            .id(App::form_input_id(&key))
            .on_input(move |typed| Message::FormTextTyped(key.clone(), typed))
            .on_submit(Message::FormSavePressed)
            .into(),
        FieldKind::Secret { saved, forgotten, .. } => {
            let secret_key = key.clone();
            let field_input = input(&secret_placeholder(*saved, *forgotten), state.secret_text(&key), palette)
                .id(App::form_input_id(&key))
                .secure(true)
                .on_input(move |typed| Message::FormSecretTyped(secret_key.clone(), Typed::new(typed)))
                .on_submit(Message::FormSavePressed);
            let mut line = row![field_input].spacing(SM).align_y(Alignment::Center);
            if *saved && !*forgotten {
                line = line.push(compact_button(&tr("Forget"), Some(Message::FormSecretForgotten(key)), palette));
            } else if *forgotten {
                line = line.push(compact_button(&tr("Keep saved"), Some(Message::FormSecretRestored(key)), palette));
            }
            line.into()
        }
        FieldKind::Choice { choices, selected } => {
            pick_list(choices.clone(), Some(selected.clone()), move |choice: Choice| {
                Message::FormChoiceChanged(key.clone(), choice.value)
            })
            .text_size(13.0)
            .padding([TIGHT, SM])
            .style(crate::view::dropdown::style(palette))
            .menu_style(crate::view::dropdown::menu_style(palette))
            .width(Length::Fill)
            .into()
        }
        FieldKind::Toggle(on) => checkbox(*on)
            .on_toggle(move |value| Message::FormToggled(key.clone(), value))
            .style(crate::view::checkbox::style(palette))
            .into(),
    }
}

fn field_line<'a>(state: &'a FormState, field: &FieldView, palette: &Palette) -> Element<'a, Message> {
    row![
        wrapped_label(field_label(field), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)),
        container(control(state, field, palette)).width(Length::Fill),
    ]
    .align_y(Alignment::Center)
    .spacing(SM)
    .into()
}

fn section_card<'a>(
    state: &'a FormState, section: Section, fields: &[FieldView], palette: &Palette,
) -> Option<Element<'a, Message>> {
    let mine: Vec<&FieldView> =
        fields.iter().filter(|field| Section::of(&field.key, field.required) == section).collect();
    if mine.is_empty() {
        return None;
    }
    let lines = || {
        let mut lines = column![].spacing(SM);
        for field in &mine {
            lines = lines.push(field_line(state, field, palette));
        }
        Element::from(lines)
    };
    if section != Section::Advanced {
        return Some(card(heading(section.title(), palette), Some(lines()), palette));
    }
    let mark = if state.advanced { "\u{25be}" } else { "\u{25b8}" };
    let title = format!("{mark} {}", section.title());
    let toggle = button_widget(heading(title, palette))
        .padding(0)
        .width(Length::Fill)
        .on_press(Message::FormAdvancedToggled)
        .style(flat(palette, palette.fg_bright, true));
    Some(card(toggle.into(), state.advanced.then(lines), palette))
}

pub(super) fn form_body<'a>(app: &'a App, state: &'a FormState) -> (Element<'a, Message>, Element<'a, Message>) {
    let palette = app.palette();
    let mut body = column![].spacing(MD);
    let fields = state.fields();
    for section in Section::ALL {
        if let Some(card) = section_card(state, section, &fields, palette) {
            body = body.push(card);
        }
    }
    if let Some(hint) = app.keyring_hint() {
        body = body.push(wrapped_label(hint, palette.fg_dim));
    }
    let mut footer = column![].spacing(SM);
    if let Some(error) = &state.error {
        footer = footer.push(wrapped_label(error.clone(), palette.err));
    }
    if state.discard_armed {
        let warning = porthmos_core::i18n::text("gui.form.discard_again");
        footer = footer.push(wrapped_label(warning, palette.err));
    }
    if let Some(line) = test_line(app, state) {
        footer = footer.push(line);
    }
    let test_button = match state.test {
        Some(TestState::Running) => {
            text_button(&tr("Cancel test"), Some(Message::FormTestCancelled), Look::Normal, palette)
        }
        _ => text_button(
            &tr("Test connection"),
            state.check().is_ok().then_some(Message::FormTestPressed),
            Look::Normal,
            palette,
        ),
    };
    let buttons = row![
        text_button(&tr("Save"), Some(Message::FormSavePressed), Look::Primary, palette),
        text_button(&tr("Cancel"), Some(Message::ScreenCancelled), Look::Normal, palette),
        test_button,
    ]
    .spacing(SM)
    .wrap();
    (body.into(), footer.push(buttons).into())
}

fn test_line<'a>(app: &App, state: &FormState) -> Option<Element<'a, Message>> {
    let palette = app.palette();
    match &state.test {
        None => None,
        Some(TestState::Running) => Some(label(tr("Testing\u{2026}"), palette.fg_muted).into()),
        Some(TestState::Finished(outcome)) => {
            let line = describe(outcome)?;
            let color = if line.good { palette.ok } else { palette.err };
            Some(row![super::dot("\u{25cf}", color), wrapped_label(line.text, palette.fg)].spacing(SM).into())
        }
    }
}

fn prompt_dialog<'a>(app: &App, prompt: &TestPrompt) -> Element<'a, Message> {
    let palette = app.palette();
    let field = input("", prompt.text.as_str(), palette)
        .id(App::test_password_id())
        .secure(true)
        .on_input(|typed| Message::TestPasswordTyped(Typed::new(typed)))
        .on_submit(Message::TestPasswordSubmitted);
    let buttons = row![
        space().width(Length::Fill),
        text_button(&tr("Cancel"), Some(Message::TestPasswordCancelled), Look::Normal, palette),
        text_button(&tr("OK"), Some(Message::TestPasswordSubmitted), Look::Primary, palette),
    ]
    .spacing(SM);
    let content =
        column![bold_label(prompt.secret, palette.fg_bright), label(prompt.heading(), palette.fg), field, buttons]
            .spacing(MD);
    let frame = floating(Level::Modal, radius::FLOATING, palette);
    let boxed = container(content).padding(LG).width(Length::Fixed(SMALL_WIDTH)).style(move |_| frame);
    let blocked = mouse_area(boxed).on_press(Message::ManagerIgnored);
    let backdrop = mouse_area(crate::view::scrim(palette)).on_press(Message::ManagerIgnored);
    let placed = container(blocked)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Center)
        .align_y(alignment::Vertical::Center);
    stack![backdrop, placed].into()
}

fn environment_line<'a>(selected: &str, palette: &Palette) -> Element<'a, Message> {
    let picker = pick_list(environment_choices(), Some(environment_choice(selected)), |choice: Choice| {
        Message::LabelsEnvironmentChosen(choice.value)
    })
    .text_size(13.0)
    .padding([TIGHT, SM])
    .style(crate::view::dropdown::style(palette))
    .menu_style(crate::view::dropdown::menu_style(palette))
    .width(Length::Fill);
    row![label(tr("Environment"), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), picker]
        .align_y(Alignment::Center)
        .spacing(SM)
        .into()
}

pub fn swatch_face(color: Color, chosen: bool, palette: &Palette, status: Status) -> button::Style {
    let hovered = matches!(status, Status::Hovered | Status::Pressed);
    let (edge, width) = match (chosen, hovered) {
        (true, _) => (palette.accent, CHOSEN_EDGE),
        (false, true) => (palette.fg_muted, 1.0),
        (false, false) => (palette.line_strong, 1.0),
    };
    button::Style {
        background: Some(Background::Color(color)),
        border: Border { color: edge, width, radius: radius::CONTROL.into() },
        ..button::Style::default()
    }
}

fn swatch<'a>(choice: Choice, color: ServerColor, chosen: bool, palette: &Palette) -> Element<'a, Message> {
    let (look, face) = (*palette, server_color(color, palette));
    let pick = button_widget(space())
        .width(Length::Fixed(SWATCH))
        .height(Length::Fixed(SWATCH))
        .on_press(Message::LabelsColorChosen(choice.value))
        .style(move |_, status| swatch_face(face, chosen, &look, status));
    hinted(pick.into(), choice.label, tooltip::Position::Top, palette)
}

fn color_line<'a>(selected: &str, palette: &Palette) -> Element<'a, Message> {
    let current = color_choice(selected);
    let mut swatches = row![].spacing(SM).align_y(Alignment::Center);
    for choice in color_choices() {
        let chosen = choice == current;
        swatches = swatches.push(match ServerColor::parse(&choice.value) {
            Some(color) => swatch(choice, color, chosen, palette),
            None => {
                let look = if chosen { Look::Chosen } else { Look::Normal };
                text_button(&choice.label, Some(Message::LabelsColorChosen(choice.value)), look, palette)
            }
        });
    }
    row![label(tr("Colour"), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), swatches]
        .align_y(Alignment::Center)
        .spacing(SM)
        .into()
}

fn policy_line<'a>(names: &[String], assigned: &str, palette: &Palette) -> Option<Element<'a, Message>> {
    let choices = policy_choices(names, assigned);
    let selected = policy_choice(&choices, assigned);
    if choices.len() < 2 {
        return None;
    }
    let picker = pick_list(choices, Some(selected), |choice: Choice| Message::LabelsPolicyChosen(choice.value))
        .text_size(13.0)
        .padding([TIGHT, SM])
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette))
        .width(Length::Fill);
    let line = row![label(tr("Agent policy"), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), picker]
        .align_y(Alignment::Center)
        .spacing(SM);
    Some(line.into())
}

pub(super) fn labels_body<'a>(app: &'a App, labels: &'a LabelsState) -> (Element<'a, Message>, Element<'a, Message>) {
    let palette = app.palette();
    let line = |name: &str, value: &str, message: fn(String) -> Message, id: &str| -> Element<'a, Message> {
        row![
            wrapped_label(name.to_string(), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)),
            input("", value, palette)
                .id(App::form_input_id(id))
                .on_input(message)
                .on_submit(Message::LabelsSavePressed)
                .width(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .spacing(SM)
        .into()
    };
    let mut body = column![
        label(tr("Labels are kept by Porthmos. Your ~/.ssh/config is not changed."), palette.fg_muted),
        line(&tr("Group"), &labels.group, Message::LabelsGroupTyped, "group"),
        line(&tr("Tags"), &labels.tags, Message::LabelsTagsTyped, "tags"),
        environment_line(&labels.environment, palette),
        checkbox(labels.local_model_only)
            .label(tr("Never send to a cloud model"))
            .text_size(13.0)
            .on_toggle(Message::LabelsLocalModelOnlyToggled)
            .style(crate::view::checkbox::style(palette)),
        color_line(&labels.color, palette),
    ]
    .spacing(SM);
    if let Some(line) = policy_line(&app.policy_names(), &labels.policy, palette) {
        body = body.push(line);
    }
    if labels.saved_password {
        body = body.push(
            checkbox(labels.forget_password)
                .label(tr("Forget the saved password"))
                .text_size(13.0)
                .on_toggle(Message::LabelsForgetToggled)
                .style(crate::view::checkbox::style(palette)),
        );
    }
    if let Some(error) = &labels.error {
        body = body.push(wrapped_label(error.clone(), palette.err));
    }
    let footer = row![
        text_button(&tr("Save"), Some(Message::LabelsSavePressed), Look::Primary, palette),
        text_button(&tr("Cancel"), Some(Message::ScreenCancelled), Look::Normal, palette),
    ]
    .spacing(SM)
    .into();
    (body.into(), footer)
}

fn delete_body<'a>(app: &App, name: &str) -> (Element<'a, Message>, Element<'a, Message>) {
    let palette = app.palette();
    let body = label(i18n::text_with("gui.form.delete_confirm", &[("name", name)]), palette.fg).into();
    let footer = row![
        space().width(Length::Fill),
        text_button(&tr("Delete"), Some(Message::DeleteConfirmed), Look::Normal, palette),
        text_button(&tr("Cancel"), Some(Message::ScreenCancelled), Look::Primary, palette),
    ]
    .spacing(SM)
    .into();
    (body, footer)
}

fn missing_body<'a>(app: &App, name: &str, shadowed: bool) -> (Element<'a, Message>, Element<'a, Message>) {
    let palette = app.palette();
    let candidates = app.manager().unlabelled_hosts();
    let mut body = column![label(missing_title(name, shadowed), palette.fg)].spacing(SM);
    if candidates.is_empty() {
        body = body.push(label(tr("No unlabelled ssh hosts to move the labels to"), palette.fg_dim));
    }
    for candidate in candidates {
        let title = i18n::text_with("gui.form.move_labels_to", &[("name", &candidate)]);
        body = body.push(text_button(
            &title,
            Some(Message::MissingHostChosen(MissingChoice::Move(candidate))),
            Look::Normal,
            palette,
        ));
    }
    body = body.push(text_button(
        &tr("Forget labels"),
        Some(Message::MissingHostChosen(MissingChoice::Forget)),
        Look::Normal,
        palette,
    ));
    let footer = row![
        space().width(Length::Fill),
        text_button(&tr("Cancel"), Some(Message::ScreenCancelled), Look::Normal, palette)
    ]
    .into();
    (body.into(), footer)
}

pub fn password_prompt(app: &App) -> Option<Element<'_, Message>> {
    match app.screen()? {
        Screen::Form(state) => state.prompt.as_ref().map(|prompt| prompt_dialog(app, prompt)),
        _ => None,
    }
}

pub fn dialog(app: &App) -> Option<Element<'_, Message>> {
    let palette = app.palette();
    let (title, (body, footer)) = match app.screen()? {
        Screen::ConfirmDelete { name } => (tr("Delete connection"), delete_body(app, name)),
        Screen::MissingHost { name, shadowed } => (tr("Labelled ssh host"), missing_body(app, name, *shadowed)),
        _ => return None,
    };
    let window = app.window_size();
    let width = SMALL_WIDTH.min((window.width - 2.0 * MARGIN).max(0.0));
    let height = (window.height - DIALOG_CHROME).max(0.0);
    let frame = floating(Level::Modal, radius::FLOATING, palette);
    let scrolled = scrollable(body).style(crate::view::scroll::style(palette)).height(Length::Shrink);
    let content = column![
        bold_label(title, palette.fg_bright),
        crate::view::hairline_across(palette),
        container(scrolled).max_height(height),
        crate::view::hairline_across(palette),
        footer
    ]
    .spacing(MD);
    let boxed = container(content).padding(LG).width(Length::Fixed(width)).style(move |_| frame);
    let blocked = mouse_area(boxed).on_press(Message::ManagerIgnored);
    let backdrop = mouse_area(crate::view::scrim(palette)).on_press(Message::ManagerIgnored);
    let placed = container(blocked)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Center)
        .align_y(alignment::Vertical::Center);
    Some(stack![backdrop, placed].into())
}

#[cfg(test)]
mod tests;
