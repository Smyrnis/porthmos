use iced::keyboard::key::{Named, NativeCode, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::text_editor::{Binding, KeyPress, Status};
use porthmos_core::{FailureKind, ProviderKind};

use super::{command_detail, command_text, composer_binding, provider_label, status_text};
use crate::agent::ToolRow;
use crate::agent::ToolStatus;
use crate::app::Message;
use porthmos_core::{AgentMode, Approval};

fn focused(key: Key, modifiers: Modifiers, text: Option<&str>) -> KeyPress {
    KeyPress {
        key: key.clone(),
        modified_key: key,
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        modifiers,
        text: text.map(Into::into),
        status: Status::Focused { is_hovered: false },
    }
}

fn named(key: Named, modifiers: Modifiers) -> Option<Binding<Message>> {
    composer_binding(focused(Key::Named(key), modifiers, None))
}

fn character(text: &str, modifiers: Modifiers) -> Option<Binding<Message>> {
    composer_binding(focused(Key::Character(text.into()), modifiers, Some(text)))
}

#[test]
fn enter_sends_shift_enter_breaks_the_line_and_escape_leaves() {
    assert!(matches!(named(Named::Enter, Modifiers::empty()), Some(Binding::Custom(Message::AgentSendPressed))));
    assert!(matches!(named(Named::Enter, Modifiers::SHIFT), Some(Binding::Enter)));
    let Some(Binding::Sequence(left)) = named(Named::Escape, Modifiers::empty()) else {
        panic!("escape does not leave");
    };
    assert!(matches!(left.as_slice(), [Binding::Custom(Message::AgentComposerEscaped), Binding::Unfocus]));
}

#[test]
fn every_key_the_editor_does_not_use_is_still_captured() {
    for key in [Named::F2, Named::F3, Named::F4, Named::F5, Named::F6, Named::F7, Named::F8, Named::Tab] {
        assert!(
            matches!(named(key, Modifiers::empty()), Some(Binding::Custom(Message::AgentComposerKey(_)))),
            "{key:?}"
        );
    }
    assert!(matches!(named(Named::Tab, Modifiers::CTRL), Some(Binding::Custom(Message::AgentComposerKey(_)))));
}

#[test]
fn control_chords_become_composer_keys_except_clipboard_and_select_all() {
    for text in ["r", "u", "p", "t", "n", "b", "d", "f", ",", "q"] {
        assert!(
            matches!(character(text, Modifiers::COMMAND), Some(Binding::Custom(Message::AgentComposerKey(_)))),
            "{text}"
        );
    }
    assert!(matches!(character("c", Modifiers::COMMAND), Some(Binding::Copy)));
    assert!(matches!(character("x", Modifiers::COMMAND), Some(Binding::Cut)));
    assert!(matches!(character("v", Modifiers::COMMAND), Some(Binding::Paste)));
    assert!(matches!(character("a", Modifiers::COMMAND), Some(Binding::SelectAll)));
    assert!(matches!(
        character("a", Modifiers::COMMAND | Modifiers::SHIFT),
        Some(Binding::Custom(Message::AgentComposerKey(_)))
    ));
}

#[test]
fn typing_motion_and_alt_gr_still_edit_the_text() {
    assert!(matches!(character("d", Modifiers::empty()), Some(Binding::Insert('d'))));
    assert!(matches!(character("@", Modifiers::CTRL | Modifiers::ALT), Some(Binding::Insert('@'))));
    assert!(matches!(named(Named::ArrowLeft, Modifiers::empty()), Some(Binding::Move(_))));
    assert!(matches!(named(Named::ArrowLeft, Modifiers::COMMAND), Some(Binding::Move(_))));
    assert!(matches!(named(Named::Backspace, Modifiers::empty()), Some(Binding::Backspace)));
}

#[test]
fn an_unfocused_editor_claims_no_key() {
    let mut press = focused(Key::Named(Named::F5), Modifiers::empty(), None);
    press.status = Status::Active;

    assert!(composer_binding(press).is_none());
}

#[test]
fn every_tool_status_has_its_own_translated_word() {
    let words = [
        ToolStatus::Running,
        ToolStatus::Waiting,
        ToolStatus::Done { truncated: false },
        ToolStatus::Done { truncated: true },
        ToolStatus::Withheld,
        ToolStatus::Failed(FailureKind::Declined),
        ToolStatus::Failed(FailureKind::Failed),
        ToolStatus::Failed(FailureKind::TimedOut),
        ToolStatus::Failed(FailureKind::OutcomeUnknown),
        ToolStatus::Failed(FailureKind::NotRun),
        ToolStatus::Stopped,
    ]
    .map(status_text);
    let mut unique = words.to_vec();
    unique.sort();
    unique.dedup();

    assert_eq!(unique.len(), words.len(), "{words:?}");
    assert!(words.iter().all(|word| !word.starts_with("gui.")), "{words:?}");
    assert_eq!(
        status_text(ToolStatus::Failed(FailureKind::Denied)),
        status_text(ToolStatus::Failed(FailureKind::Declined))
    );
}

#[test]
fn providers_are_named_as_the_owner_knows_them() {
    assert_eq!(provider_label(&ProviderKind::Anthropic.into()), "Claude");
    assert_eq!(provider_label(&ProviderKind::OpenAi.into()), "OpenAI");
    assert_eq!(provider_label(&ProviderKind::ChatGpt.into()), "ChatGPT");
}

#[test]
fn tab_is_captured_with_the_text_a_real_keyboard_sends() {
    for modifiers in [Modifiers::empty(), Modifiers::SHIFT] {
        let press = focused(Key::Named(Named::Tab), modifiers, Some("\t"));

        assert!(
            matches!(composer_binding(press), Some(Binding::Custom(Message::AgentComposerKey(_)))),
            "{modifiers:?}"
        );
    }
}

#[test]
fn every_mode_has_its_own_name_and_production_says_it_asks() {
    use super::{Readiness, mode_label};

    let names = [AgentMode::Ask, AgentMode::Auto, AgentMode::Allow].map(mode_label);
    assert_eq!(names, ["Always ask", "Auto", "Allow"]);
    assert_eq!(
        Readiness::Production.reason().as_deref(),
        Some("You approve every command and every result on this host")
    );
}

fn command_row(status: ToolStatus, exit: Option<u32>, approval: Option<Approval>, command: &str) -> ToolRow {
    ToolRow {
        id: "c1".to_string(),
        name: "run_command".to_string(),
        arguments: String::new(),
        command: Some(command.to_string()),
        status,
        exit,
        approval,
        output: None,
        expanded: false,
    }
}

#[test]
fn a_command_row_shows_the_whole_command_how_it_was_approved_and_its_status() {
    let long = format!("echo {}\u{202e}end", "a".repeat(500));
    let done = ToolStatus::Done { truncated: false };
    let row = command_row(done, Some(3), Some(Approval::Owner), &long);

    assert_eq!(command_text(&row), Some(long.replace('\u{202e}', "\u{b7}")));
    assert_eq!(command_detail(&row).as_deref(), Some("approved by you · exit status 3"));
    let remembered = command_row(done, Some(0), Some(Approval::Remembered), "ls");
    assert_eq!(command_detail(&remembered).as_deref(), Some("remembered · exit status 0"));
    let unknown = command_row(ToolStatus::Failed(FailureKind::OutcomeUnknown), None, Some(Approval::AllowMode), "ls");
    assert_eq!(command_detail(&unknown).as_deref(), Some("Allow mode"));
    assert_eq!(status_text(unknown.status), "outcome unknown");
    assert_eq!(command_detail(&command_row(ToolStatus::Running, None, None, "ls")), None);
}
