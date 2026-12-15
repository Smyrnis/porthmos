use iced::keyboard::key::{Named, NativeCode, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::text_editor::{Binding, KeyPress, Status};
use porthmos_core::{ApprovalAsk, ApprovalCard, CardText, FailureKind, ProviderKind};

use super::{
    Block, command_detail, command_text, composer_binding, grouped, provider_label, shown_status, status_text,
    steps_open, steps_title, suggestions,
};
use crate::agent::ToolStatus;
use crate::agent::{Card, Entry, ToolRow};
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
    assert_ne!(
        status_text(ToolStatus::Failed(FailureKind::Denied)),
        status_text(ToolStatus::Failed(FailureKind::Declined)),
        "a policy refusal must not read as the owner saying no"
    );
}

#[test]
fn a_command_that_exited_with_an_error_is_not_shown_as_done() {
    let done = ToolStatus::Done { truncated: false };
    assert_eq!(shown_status(&command_row(done, Some(1), None, "make"), None), ToolStatus::Failed(FailureKind::Failed));
    assert_eq!(shown_status(&command_row(done, Some(0), None, "make"), None), done);
    assert_eq!(shown_status(&command_row(done, None, None, "make"), None), done);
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
        reason: None,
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

fn tool_entry(id: &str, command: Option<&str>, status: ToolStatus) -> Entry {
    Entry::Tool(ToolRow {
        id: id.to_string(),
        name: if command.is_some() { "run_command" } else { "read_logs" }.to_string(),
        arguments: "{}".to_string(),
        command: command.map(str::to_string),
        status,
        exit: None,
        approval: None,
        output: None,
        reason: None,
        expanded: false,
    })
}

fn rows(entries: &[Entry]) -> Vec<&ToolRow> {
    entries.iter().filter_map(|entry| if let Entry::Tool(row) = entry { Some(row) } else { None }).collect()
}

fn asking_to_run(command: &str) -> Card {
    let ask = ApprovalAsk::Run {
        command: CardText::new(command),
        caution: None,
        rememberable: false,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };
    let approval = ApprovalCard {
        id: 1,
        connection: "web".into(),
        tool: "run_command".into(),
        production: false,
        ask,
        queued: Vec::new(),
    };
    Card { approval, waiting: 1, opened: false, shown_at: std::time::Instant::now(), alternate: false }
}

const DONE: ToolStatus = ToolStatus::Done { truncated: false };

#[test]
fn consecutive_tool_entries_make_one_steps_box() {
    let entries = [
        Entry::User("why".into()),
        tool_entry("a", None, DONE),
        tool_entry("b", None, DONE),
        Entry::Answer("because".into()),
    ];

    assert_eq!(grouped(&entries), [Block::Message(0), Block::Steps(1..3), Block::Message(3)]);
}

#[test]
fn a_message_between_tools_splits_the_boxes() {
    let entries = [tool_entry("a", None, DONE), Entry::Answer("so".into()), tool_entry("b", None, DONE)];

    assert_eq!(grouped(&entries), [Block::Steps(0..1), Block::Message(1), Block::Steps(2..3)]);
}

#[test]
fn a_box_with_a_waiting_approval_is_never_collapsed() {
    let held = [tool_entry("a", None, DONE), tool_entry("b", None, ToolStatus::Waiting)];
    assert!(steps_open(&rows(&held), None, false));

    let running = [tool_entry("a", Some("rm x"), ToolStatus::Running)];
    let card = asking_to_run("rm x");
    assert_eq!(shown_status(rows(&running)[0], Some(&card)), ToolStatus::Waiting);
    assert!(steps_open(&rows(&running), Some(&card), false));
    assert_eq!(shown_status(rows(&running)[0], None), ToolStatus::Running);
    assert!(!steps_open(&rows(&running), None, false));
    assert_eq!(shown_status(rows(&running)[0], Some(&asking_to_run("ls"))), ToolStatus::Running);
}

#[test]
fn a_closed_box_says_what_it_holds_and_how_it_ended() {
    let entries = [
        tool_entry("a", None, DONE),
        tool_entry("b", Some("df"), ToolStatus::Failed(FailureKind::TimedOut)),
        tool_entry("c", Some("ls"), DONE),
    ];

    let title = steps_title(&rows(&entries), None);

    assert!(title.contains("3 steps"), "{title}");
    assert!(title.contains("2 commands"), "{title}");
    assert!(title.contains(&status_text(ToolStatus::Failed(FailureKind::TimedOut))), "{title}");
    assert!(steps_title(&rows(&entries[..1]), None).contains(&status_text(DONE)));
}

#[test]
fn the_empty_panel_suggests_three_questions() {
    let suggested = suggestions();

    assert_eq!(suggested.len(), 3);
    assert!(suggested.iter().all(|question| question.ends_with('?')), "{suggested:?}");
}

#[test]
fn a_step_reads_as_a_sentence_not_as_a_tool_name_and_json() {
    use super::step_label;
    assert_eq!(step_label("get_server_info", "{}"), "Get server info");
    assert_eq!(step_label("read_file", r#"{"path":"/etc/hosts"}"#), "Read file /etc/hosts");
    assert_eq!(step_label("read_logs", r#"{"unit":"nginx","lines":50,"x":["a"]}"#), "Read logs 50 nginx");
    assert_eq!(step_label("odd", "not json"), "Odd");
}

#[test]
fn every_mode_has_a_hint_of_its_own() {
    use super::mode_hint;
    let hints: Vec<String> = [AgentMode::Ask, AgentMode::Auto, AgentMode::Allow].into_iter().map(mode_hint).collect();
    assert!(hints.iter().all(|hint| !hint.contains("gui.agent")) && hints[0] != hints[1] && hints[1] != hints[2]);
}

#[test]
fn the_context_meter_is_a_percentage_capped_at_full_and_absent_without_a_limit() {
    use super::context_percent;
    assert_eq!(
        (context_percent(1200, 4800), context_percent(9000, 4800), context_percent(5, 0)),
        (Some(25), Some(100), None)
    );
}

#[test]
fn a_step_queued_behind_the_shown_card_also_says_waiting() {
    let running =
        [tool_entry("a", Some("rm x"), ToolStatus::Running), tool_entry("b", Some("ls"), ToolStatus::Running)];
    let mut card = asking_to_run("rm x");
    card.approval.queued = vec![("run_command".to_string(), "ls".to_string())];

    assert_eq!(shown_status(rows(&running)[0], Some(&card)), ToolStatus::Waiting);
    assert_eq!(shown_status(rows(&running)[1], Some(&card)), ToolStatus::Waiting);
}

/// The panel's tests required by the plan: which model answered, and no other provider borrowing it.
#[test]
fn only_copilot_names_the_model_that_answered() {
    use super::answering;
    use porthmos_core::ProviderKind;
    assert_eq!(answering(&ProviderKind::Copilot.into(), Some("gpt-x")), "GitHub Copilot \u{b7} gpt-x");
    assert_eq!(answering(&ProviderKind::Copilot.into(), None), "GitHub Copilot");
    let claude = ProviderKind::Anthropic.into();
    assert_eq!(answering(&claude, Some("gpt-x")), super::provider_label(&claude));
}
