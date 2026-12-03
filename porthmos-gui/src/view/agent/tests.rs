use iced::keyboard::key::{Named, NativeCode, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::text_editor::{Binding, KeyPress, Status};
use porthmos_core::{FailureKind, ProviderKind};

use super::{composer_binding, provider_label, status_text};
use crate::agent::ToolStatus;
use crate::app::Message;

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
fn only_a_production_header_says_it_asks_every_time() {
    use super::{Readiness, mode_text};

    assert_eq!(mode_text(Readiness::Production), "Read-only · asks every time");
    assert_eq!(mode_text(Readiness::Ready), "Read-only");
    assert_eq!(
        Readiness::Production.reason().as_deref(),
        Some("You approve every command and every result on this host")
    );
}
