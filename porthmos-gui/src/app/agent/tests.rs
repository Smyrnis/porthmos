use std::collections::BTreeMap;
use std::sync::Arc;

use iced::keyboard::{Key, Modifiers};
use iced::widget::text_editor::{Action as Edit, Edit as Change};
use iced::{Point, Size};
use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_core::{
    AgentEvent, AgentId, AgentMode, ApprovalAsk, ApprovalCard, CardAnswer, CardId, CardText, Command, Event,
    FinishReason, Location, ProviderKind, ReleasedText, ToolOutcome, VfsPath,
};

use crate::agent::{ARM_DELAY, Entry};
use crate::app::{Message, PanelSide};
use crate::geometry::LIST_TOP_INNER;
use crate::shortcuts::{Action, KeyPress};
use crate::testing::Harness;
use crate::tools::Tool;
use crate::view::agent::Readiness;

const WIDE: Size = Size::new(1100.0, 700.0);
const NARROW: Size = Size::new(700.0, 700.0);
const PANEL: f32 = 372.0;
const CLOSED_WORKSPACE: f32 = 1042.0;
const NARROWED_WORKSPACE: f32 = 662.0;

fn widths(harness: &Harness) -> (f32, f32) {
    let frame = harness.app.frame();
    (frame.agent, frame.workspace.width)
}

fn sized(size: Size) -> Harness {
    let mut harness = Harness::new();
    harness.resize(size);
    harness
}

#[test]
fn the_panel_starts_closed_and_takes_no_room() {
    let harness = sized(WIDE);

    assert!(!harness.app.agent_open());
    assert_eq!(widths(&harness), (0.0, CLOSED_WORKSPACE));
}

#[test]
fn the_status_button_and_the_action_toggle_the_panel() {
    let mut harness = sized(WIDE);

    harness.press(Message::AgentToggled);
    assert!(harness.app.agent_open());
    assert_eq!(widths(&harness), (PANEL, NARROWED_WORKSPACE));

    harness.press(Message::ActionRequested(Action::ToggleAgent));
    assert!(!harness.app.agent_open());
    assert_eq!(widths(&harness), (0.0, CLOSED_WORKSPACE));
}

#[test]
fn toggling_in_a_narrow_window_says_why_in_the_status_bar() {
    let mut harness = sized(NARROW);

    harness.press(Message::AgentToggled);

    assert!(!harness.app.agent_open());
    let notice = harness.app.notices().last().expect("a notice").message.to_string();
    assert!(notice.contains("804"), "{notice}");
}

#[test]
fn an_open_panel_is_not_drawn_while_the_window_is_too_narrow() {
    let mut harness = sized(WIDE);
    harness.press(Message::AgentToggled);

    harness.resize(NARROW);
    assert!(harness.app.agent_open());
    assert_eq!(widths(&harness).0, 0.0);

    harness.resize(WIDE);
    assert_eq!(widths(&harness), (PANEL, NARROWED_WORKSPACE));
}

#[test]
fn drop_hit_test_uses_the_narrowed_width_when_the_panel_is_open() {
    let mut harness = sized(WIDE);
    let between = Point::new(500.0, 9.0 + LIST_TOP_INNER + 5.0);
    let far_right = Point::new(1000.0, 9.0 + LIST_TOP_INNER + 5.0);
    let side = |harness: &Harness, point| harness.app.hit_at(point).map(|hit| hit.side);
    assert_eq!(side(&harness, between), Some(PanelSide::Local));
    assert_eq!(side(&harness, far_right), Some(PanelSide::Remote));

    harness.press(Message::AgentToggled);

    assert_eq!(side(&harness, between), Some(PanelSide::Remote));
    assert_eq!(side(&harness, far_right), None);
}

fn profile(name: &str, environment: Option<&str>, local_model_only: bool) -> ConnectionEntry {
    ConnectionEntry {
        name: name.to_string(),
        protocol: "sftp".to_string(),
        host: format!("{name}.example.com"),
        port: 22,
        username: "me".to_string(),
        password: None,
        options: BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        environment: environment.map(str::to_string),
        local_model_only,
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

fn connect(harness: &mut Harness, session: u64, name: &str, can_exec: bool) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: false });
    harness.feed(Event::SessionCapabilities { session, preserves_times: true, embedded_shell: false, can_exec });
}

fn ready(names: &[&str]) -> Harness {
    let mut harness = sized(WIDE);
    harness.feed(Event::Profiles(names.iter().map(|name| profile(name, None, false)).collect()));
    for (index, name) in names.iter().enumerate() {
        connect(&mut harness, index as u64 + 1, name, true);
    }
    harness.press(Message::AgentToggled);
    harness.sent();
    harness
}

fn typed(harness: &mut Harness, text: &str) {
    harness.press(Message::AgentComposer(Edit::Edit(Change::Paste(Arc::new(text.to_string())))));
}

fn draft(harness: &Harness) -> String {
    harness.app.agent_draft().text().trim_end().to_string()
}

fn send(harness: &mut Harness, text: &str) -> (AgentId, u64, String) {
    typed(harness, text);
    harness.press(Message::AgentSendPressed);
    match harness.sent().as_slice() {
        [Command::AgentSend { agent, session, text, .. }] => (*agent, *session, text.clone()),
        other => panic!("{other:?}"),
    }
}

fn entries<'a>(harness: &'a Harness, name: &str) -> &'a [Entry] {
    &harness.app.agent_conversations().get(name).expect("a conversation").entries
}

fn running(harness: &Harness, name: &str) -> bool {
    harness.app.agent_conversations().get(name).is_some_and(|conversation| conversation.running)
}

fn event(harness: &mut Harness, agent: AgentId, event: AgentEvent) {
    harness.feed(Event::Agent { agent, event });
}

#[test]
fn sending_issues_agent_send_for_the_active_tabs_session() {
    let mut harness = ready(&["web"]);

    let (_, session, text) = send(&mut harness, "  why is it down \n");

    assert_eq!((session, text.as_str()), (1, "why is it down"));
    assert_eq!(draft(&harness), "");
    assert!(running(&harness, "web"));
}

#[test]
fn a_blank_draft_or_a_running_conversation_sends_nothing_now() {
    let mut harness = ready(&["web"]);
    typed(&mut harness, "   ");
    harness.press(Message::AgentSendPressed);
    assert!(harness.sent().is_empty());
    send(&mut harness, "one");

    typed(&mut harness, "two");
    harness.press(Message::AgentSendPressed);

    assert!(harness.sent().is_empty());
    assert_eq!(harness.app.agent_queued(), Some("two"));
}

#[test]
fn a_draft_stays_with_its_connection_across_a_tab_switch() {
    let mut harness = ready(&["web", "db"]);
    typed(&mut harness, "for db");

    harness.press(Message::TabClicked(0));
    harness.sent();
    assert_eq!(draft(&harness), "");
    let (_, session, text) = send(&mut harness, "for web");
    assert_eq!((session, text.as_str()), (1, "for web"));

    harness.press(Message::TabClicked(1));
    harness.sent();
    assert_eq!(draft(&harness), "for db");
}

#[test]
fn stop_issues_agent_cancel_and_new_chat_issues_agent_reset() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");

    harness.press(Message::AgentNewChatPressed);
    assert!(harness.sent().is_empty());
    harness.press(Message::AgentStopPressed);
    assert!(matches!(harness.sent().as_slice(), [Command::AgentCancel { agent: stopped }] if *stopped == agent));
    event(&mut harness, agent, AgentEvent::Finished(porthmos_core::FinishReason::Cancelled));
    harness.press(Message::AgentStopPressed);
    assert!(harness.sent().is_empty());

    harness.press(Message::AgentNewChatPressed);

    assert!(matches!(harness.sent().as_slice(), [Command::AgentReset { agent: cleared }] if *cleared == agent));
    assert!(harness.app.agent_conversations().get("web").is_none());
}

#[test]
fn core_agent_events_reach_the_transcript_while_the_panel_is_closed() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");
    harness.press(Message::AgentToggled);

    harness.feed(Event::AgentInputRedacted { agent, count: 1 });
    event(&mut harness, agent, AgentEvent::TextDelta("looking".to_string()));
    harness.feed(Event::AgentFailed { agent, message: "provider broke".to_string().into() });

    assert!(!running(&harness, "web"));
    assert!(matches!(entries(&harness, "web"),
        [Entry::User(_), Entry::Notice(redacted), Entry::Answer(answer), Entry::Notice(failed)]
        if !redacted.is_error && answer == "looking" && failed.is_error && failed.text == "provider broke"));
}

#[test]
fn a_refused_send_restores_the_draft_and_offers_settings_when_asked() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "keep me");

    harness.feed(Event::AgentRefused { agent, message: "no key".to_string().into(), needs_settings: true });

    assert_eq!(draft(&harness), "keep me");
    assert!(matches!(entries(&harness, "web"), [Entry::Notice(notice)] if notice.open_settings));
}

#[test]
fn a_refused_send_keeps_what_was_typed_since() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "first");
    typed(&mut harness, "second");

    harness.feed(Event::AgentRefused { agent, message: "no".to_string().into(), needs_settings: false });

    assert_eq!(draft(&harness), "first\nsecond");
}

#[test]
fn open_settings_shows_the_settings() {
    let mut harness = ready(&["web"]);

    harness.press(Message::AgentOpenSettings);

    assert_eq!(harness.app.workspace(), crate::workspace::Workspace::Settings);
}

#[test]
fn disconnect_ends_the_run_and_keeps_the_transcript() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");

    harness.feed(Event::Disconnected { session: 1, name: "web".to_string() });
    assert!(!running(&harness, "web"));
    assert_eq!(entries(&harness, "web").len(), 1);

    connect(&mut harness, 5, "web", true);
    harness.sent();
    let (next, session, _) = send(&mut harness, "again");

    assert_eq!(session, 5);
    assert_ne!(next, agent);
    assert!(matches!(entries(&harness, "web"), [Entry::User(_), Entry::Divider, Entry::User(_)]));
}

fn chord(text: &str, modifiers: Modifiers) -> KeyPress {
    let key = Key::Character(text.into());
    KeyPress { key: key.clone(), modified_key: key, modifiers, text: None }
}

#[test]
fn composer_keys_never_reach_file_shortcuts() {
    use iced::keyboard::key::Named;
    let mut harness = ready(&["web"]);
    let folder = VfsPath::new("/data");
    let entries = vec![porthmos_core::Entry { name: "a".to_string(), path: folder.join("a"), ..Default::default() }];
    harness.feed(Event::Listed { location: Location::Local, path: harness.start_folder(), entries });
    harness.sent();
    let named = [Named::F2, Named::F5, Named::F6, Named::F7, Named::F8, Named::Tab].map(|key| KeyPress {
        key: Key::Named(key),
        modified_key: Key::Named(key),
        modifiers: Modifiers::empty(),
        text: None,
    });
    let side = harness.app.active_side();

    for press in named.into_iter().chain([chord("r", Modifiers::CTRL), chord("u", Modifiers::CTRL)]) {
        harness.press(Message::AgentComposerKey(press.clone()));

        assert!(harness.sent().is_empty(), "{press:?}");
        assert!(harness.app.modal().is_none(), "{press:?}");
        assert!(harness.app.tool().is_none(), "{press:?}");
        assert_eq!(harness.app.active_side(), side, "{press:?}");
    }
}

#[test]
fn toggle_agent_and_palette_still_work_from_the_composer() {
    let mut harness = ready(&["web"]);

    harness.press(Message::AgentComposerKey(chord("p", Modifiers::CTRL)));
    assert!(matches!(harness.app.tool(), Some(Tool::Palette(_))));
    harness.press(Message::AgentComposerKey(chord("p", Modifiers::CTRL)));
    assert!(harness.app.tool().is_none());

    harness.press(Message::AgentComposerKey(chord("a", Modifiers::CTRL | Modifiers::SHIFT)));
    assert!(!harness.app.agent_open());
}

#[test]
fn clicking_the_composer_ends_filter_typing() {
    let mut harness = ready(&["web"]);
    harness.press(Message::ActionRequested(Action::StartFilter));
    assert!(harness.app.filter_editing_side().is_some());

    harness.press(Message::AgentComposer(Edit::Click(Point::new(1.0, 1.0))));

    assert!(harness.app.filter_editing_side().is_none());
}

#[test]
fn empty_state_names_the_reason() {
    let mut harness = sized(WIDE);
    assert_eq!(harness.app.agent_readiness(), Readiness::NoConnection);

    connect(&mut harness, 1, "web", false);
    assert_eq!(harness.app.agent_readiness(), Readiness::NoTools);
    connect(&mut harness, 2, "db", true);
    assert_eq!(harness.app.agent_readiness(), Readiness::UnknownConnection);

    let cases = [
        (None, false, Readiness::Ready),
        (Some("dev"), false, Readiness::Ready),
        (Some("  "), false, Readiness::Ready),
        (Some("staging"), false, Readiness::Ready),
        (Some("prod"), false, Readiness::Production),
        (Some("mystery"), false, Readiness::Production),
        (None, true, Readiness::CloudBlocked),
    ];
    for (environment, local_only, expected) in cases {
        harness.feed(Event::Profiles(vec![profile("db", environment, local_only)]));
        assert_eq!(harness.app.agent_readiness(), expected, "{environment:?} {local_only}");
    }
}

#[test]
fn every_blocking_reason_has_a_translated_line_and_only_two_states_can_send() {
    let blocked = [Readiness::NoConnection, Readiness::NoTools, Readiness::CloudBlocked, Readiness::UnknownConnection];
    for state in blocked {
        assert!(!state.can_send(), "{state:?}");
    }
    assert!(Readiness::Ready.can_send() && Readiness::Production.can_send());
    assert_eq!(Readiness::Ready.reason(), None);
    for state in blocked.into_iter().chain([Readiness::Production]) {
        let reason = state.reason().expect("a reason");
        assert!(!reason.starts_with("gui."), "{reason}");
    }
}

#[test]
fn a_blocked_connection_sends_nothing() {
    let mut harness = ready(&["web"]);
    typed(&mut harness, "hello");
    harness.feed(Event::Profiles(vec![profile("web", None, true)]));

    harness.press(Message::AgentSendPressed);

    assert!(harness.sent().is_empty());
    assert_eq!(draft(&harness), "hello");
}

#[test]
fn copy_takes_the_answer_or_the_tool_output() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");
    event(&mut harness, agent, AgentEvent::TextDelta("the answer".to_string()));
    let id = "c1".to_string();
    event(
        &mut harness,
        agent,
        AgentEvent::ToolStarted { id: id.clone(), name: "n".to_string(), arguments: serde_json::json!({}) },
    );
    assert_eq!(harness.app.agent_copy_text(2), None);
    let outcome = ToolOutcome::Released { text: ReleasedText::new("raw\u{1b}[0m output"), truncated: false };
    event(&mut harness, agent, AgentEvent::ToolFinished { id, outcome, status: None, approval: None, reason: None });

    assert_eq!(harness.app.agent_copy_text(1).as_deref(), Some("the answer"));
    assert_eq!(harness.app.agent_copy_text(2).as_deref(), Some("raw\u{1b}[0m output"));
    assert_eq!(harness.app.agent_copy_text(0), None);
    assert_eq!(harness.app.agent_copy_text(9), None);
}

#[test]
fn changing_the_provider_starts_a_new_conversation_on_the_next_send() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "one");
    harness.press(Message::AgentOpenSettings);
    harness.press(Message::SettingsAgentProviderChosen(porthmos_core::ProviderKind::OpenAi.into()));
    harness.press(Message::SettingsAgentModelChosen("gpt-a".to_string()));
    harness.sent();
    assert!(running(&harness, "web"));
    event(&mut harness, agent, AgentEvent::Finished(porthmos_core::FinishReason::Answered));

    send(&mut harness, "two");

    assert!(matches!(entries(&harness, "web"), [Entry::User(_), Entry::Divider, Entry::User(_)]));
}

#[test]
fn toggling_a_hidden_panel_in_a_narrow_window_closes_it() {
    let mut harness = sized(WIDE);
    harness.press(Message::AgentToggled);
    harness.resize(NARROW);

    harness.press(Message::AgentToggled);
    harness.resize(WIDE);

    assert!(!harness.app.agent_open());
}

fn stream_snaps(harness: &mut Harness, message: Message) -> usize {
    harness.app.update(message).units()
}

#[test]
fn the_stream_goes_back_to_following_only_when_scrolled_to_its_end() {
    let mut harness = ready(&["web"]);

    assert_eq!(stream_snaps(&mut harness, Message::AgentScrolled { at_end: false }), 0);
    assert_eq!(stream_snaps(&mut harness, Message::AgentScrolled { at_end: true }), 1);
}

#[test]
fn opening_switching_and_sending_move_the_stream_to_its_end_but_new_text_does_not() {
    let mut harness = ready(&["web", "db"]);
    harness.press(Message::AgentToggled);
    let closed = stream_snaps(&mut harness, Message::TabClicked(0));
    harness.press(Message::TabClicked(1));
    assert_eq!(stream_snaps(&mut harness, Message::AgentToggled), 1);
    assert_eq!(stream_snaps(&mut harness, Message::TabClicked(0)), closed + 1);
    typed(&mut harness, "go");
    assert_eq!(stream_snaps(&mut harness, Message::AgentSendPressed), 1);
    let agent = match harness.sent().last() {
        Some(Command::AgentSend { agent, .. }) => *agent,
        other => panic!("{other:?}"),
    };

    let delta = Event::Agent { agent, event: AgentEvent::TextDelta("more".to_string()) };

    assert_eq!(stream_snaps(&mut harness, Message::Core(delta)), 0);
}

#[test]
fn escape_that_leaves_the_composer_keeps_the_file_filter() {
    use iced::keyboard::key::Named;
    let mut harness = ready(&["web"]);
    let main = harness.main_id();
    let key = |key: Key, text: Option<&str>| {
        let press =
            KeyPress { key: key.clone(), modified_key: key, modifiers: Modifiers::empty(), text: text.map(Into::into) };
        Message::WindowKey(main, press)
    };
    let filter = |harness: &Harness| harness.app.right_panel().and_then(|panel| panel.filter().map(str::to_string));
    harness.press(Message::ActionRequested(Action::StartFilter));
    harness.press(key(Key::Character("w".into()), Some("w")));
    harness.press(key(Key::Named(Named::Enter), None));
    harness.press(Message::AgentComposer(Edit::Click(Point::new(1.0, 1.0))));
    assert_eq!(filter(&harness).as_deref(), Some("w"));

    harness.press(Message::AgentComposerEscaped);
    harness.press(key(Key::Named(Named::Escape), None));
    assert_eq!(filter(&harness).as_deref(), Some("w"));

    harness.press(key(Key::Named(Named::Escape), None));
    assert_eq!(filter(&harness), None);
}

#[test]
fn a_connection_without_a_saved_entry_says_so_and_sends_nothing() {
    let mut harness = sized(WIDE);
    connect(&mut harness, 1, "web", true);
    harness.sent();
    assert_eq!(harness.app.agent_readiness(), Readiness::UnknownConnection);
    typed(&mut harness, "hello");

    harness.press(Message::AgentSendPressed);

    assert!(harness.sent().is_empty());
}

fn run_ask() -> ApprovalAsk {
    ApprovalAsk::Run {
        command: CardText::new("cat -- /etc/hostname"),
        caution: None,
        rememberable: false,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    }
}

fn send_ask(text: &str) -> ApprovalAsk {
    ApprovalAsk::Send {
        text: CardText::new(text),
        truncated: false,
        provider: porthmos_core::ProviderKind::Anthropic.into(),
    }
}

fn asks(harness: &mut Harness, agent: AgentId, id: CardId, ask: ApprovalAsk, waiting: usize) {
    let card = ApprovalCard {
        id,
        connection: "web".to_string(),
        tool: "read_file".to_string(),
        production: false,
        ask,
        queued: Vec::new(),
    };
    harness.feed(Event::AgentApproval { agent, card: Some(card), waiting });
}

fn arm(harness: &mut Harness, name: &str) {
    harness.app.agent.conversations.card_mut(name).expect("a card").shown_at -= ARM_DELAY;
}

fn card_id(harness: &Harness, name: &str) -> Option<CardId> {
    harness.app.agent_conversations().get(name)?.card.as_ref().map(|card| card.approval.id)
}

fn asked(ask: ApprovalAsk) -> (Harness, AgentId) {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");
    asks(&mut harness, agent, 7, ask, 1);
    harness.sent();
    (harness, agent)
}

fn said(allow: bool) -> CardAnswer {
    if allow { CardAnswer::Allow } else { CardAnswer::Decline }
}

fn answer(harness: &mut Harness, allow: bool) -> Vec<Command> {
    harness.press(Message::AgentCardAnswered(said(allow)));
    harness.sent()
}

fn decided(sent: &[Command]) -> Option<(AgentId, CardId, bool)> {
    match sent {
        [] => None,
        [Command::AgentDecide { agent, card, answer, .. }] => Some((*agent, *card, *answer == CardAnswer::Allow)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn answering_sends_the_card_id_once_and_removes_the_card() {
    for allow in [true, false] {
        let (mut harness, agent) = asked(run_ask());
        arm(&mut harness, "web");

        assert_eq!(decided(&answer(&mut harness, allow)), Some((agent, 7, allow)));

        assert_eq!(card_id(&harness, "web"), None);
        assert!(answer(&mut harness, true).is_empty());
    }
}

#[test]
fn a_card_ignores_answers_for_its_first_half_second() {
    let (mut harness, agent) = asked(run_ask());
    assert_eq!(ARM_DELAY, std::time::Duration::from_millis(500));

    assert!(answer(&mut harness, true).is_empty());
    assert!(answer(&mut harness, false).is_empty());
    assert_eq!(card_id(&harness, "web"), Some(7));

    arm(&mut harness, "web");
    assert_eq!(decided(&answer(&mut harness, true)), Some((agent, 7, true)));
}

#[test]
fn send_is_refused_until_a_cut_preview_was_opened() {
    let long = "line\n".repeat(20);
    let (mut harness, agent) = asked(send_ask(&long));
    arm(&mut harness, "web");

    assert!(answer(&mut harness, true).is_empty());
    assert_eq!(card_id(&harness, "web"), Some(7));
    harness.press(Message::AgentCardOpened);
    assert_eq!(decided(&answer(&mut harness, true)), Some((agent, 7, true)));

    let (mut harness, agent) = asked(send_ask(&long));
    arm(&mut harness, "web");
    assert_eq!(decided(&answer(&mut harness, false)), Some((agent, 7, false)));

    let (mut harness, agent) = asked(send_ask("short"));
    arm(&mut harness, "web");
    assert_eq!(decided(&answer(&mut harness, true)), Some((agent, 7, true)));
}

#[test]
fn a_new_card_starts_closed_and_unarmed() {
    let long = "line\n".repeat(20);
    let (mut harness, agent) = asked(send_ask(&long));
    arm(&mut harness, "web");
    harness.press(Message::AgentCardOpened);

    asks(&mut harness, agent, 7, send_ask(&long), 3);
    let kept = harness.app.agent.conversations.card_mut("web").expect("a card");
    assert!(kept.opened && kept.shown_at.elapsed() >= ARM_DELAY);
    assert_eq!(kept.waiting, 3);

    asks(&mut harness, agent, 8, send_ask(&long), 2);

    assert!(!harness.app.agent.conversations.card_mut("web").expect("a card").opened);
    assert!(answer(&mut harness, false).is_empty());
    arm(&mut harness, "web");
    assert!(answer(&mut harness, true).is_empty());
}

#[test]
fn a_new_card_is_shown_from_its_first_line() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");
    let card = |id, waiting| {
        let card = ApprovalCard {
            id,
            connection: "web".to_string(),
            tool: "read_file".to_string(),
            production: false,
            ask: run_ask(),
            queued: Vec::new(),
        };
        Message::Core(Event::AgentApproval { agent, card: Some(card), waiting })
    };

    assert_eq!(stream_snaps(&mut harness, card(1, 1)), 1);
    assert_eq!(stream_snaps(&mut harness, card(1, 2)), 0);
    assert_eq!(stream_snaps(&mut harness, card(2, 1)), 1);
}

#[test]
fn enter_and_escape_answer_nothing() {
    use iced::keyboard::key::Named;
    let (mut harness, _) = asked(run_ask());
    arm(&mut harness, "web");
    let main = harness.main_id();

    for named in [Named::Enter, Named::Escape, Named::Space] {
        let key = Key::Named(named);
        let press = KeyPress { key: key.clone(), modified_key: key, modifiers: Modifiers::empty(), text: None };
        harness.press(Message::WindowKey(main, press));
    }
    harness.press(Message::AgentSendPressed);
    harness.press(Message::AgentComposerEscaped);
    harness.press(Message::ModalAccepted);
    harness.press(Message::ModalDeclined);

    assert!(!harness.sent().iter().any(|command| matches!(command, Command::AgentDecide { .. })));
    assert_eq!(card_id(&harness, "web"), Some(7));
}

#[test]
fn the_waiting_count_covers_every_connection() {
    let mut harness = ready(&["web", "db"]);
    assert_eq!(harness.app.agent_conversations().waiting(), (0, Vec::new()));
    let (db, ..) = send(&mut harness, "go");
    harness.press(Message::TabClicked(0));
    harness.sent();
    let (web, ..) = send(&mut harness, "go");
    asks(&mut harness, web, 1, run_ask(), 2);
    asks(&mut harness, db, 3, run_ask(), 1);

    assert_eq!(harness.app.agent_conversations().waiting(), (3, vec!["db".to_string(), "web".to_string()]));

    harness.feed(Event::AgentApproval { agent: db, card: None, waiting: 0 });
    assert_eq!(harness.app.agent_conversations().waiting(), (2, vec!["web".to_string()]));
}

#[test]
fn disconnect_and_stop_remove_the_card() {
    let (mut harness, _) = asked(run_ask());
    harness.feed(Event::Disconnected { session: 1, name: "web".to_string() });
    assert_eq!(card_id(&harness, "web"), None);

    let (mut harness, agent) = asked(run_ask());
    event(&mut harness, agent, AgentEvent::Finished(porthmos_core::FinishReason::Cancelled));
    assert_eq!(card_id(&harness, "web"), None);

    let (mut harness, agent) = asked(run_ask());
    harness.feed(Event::AgentApproval { agent, card: None, waiting: 0 });
    assert_eq!(card_id(&harness, "web"), None);

    asks(&mut harness, agent + 1, 9, run_ask(), 1);
    assert_eq!(card_id(&harness, "web"), None);
}

#[test]
fn an_expired_card_leaves_a_notice() {
    let (mut harness, agent) = asked(run_ask());

    harness.feed(Event::AgentApprovalExpired { agent });

    let Some(Entry::Notice(notice)) = entries(&harness, "web").last() else {
        panic!("{:?}", entries(&harness, "web"));
    };
    assert_eq!(notice.text, "No answer in 20 minutes, so it was refused");
    assert!(!notice.is_error);
}

#[test]
fn an_answered_card_never_comes_back() {
    let (mut harness, agent) = asked(run_ask());
    arm(&mut harness, "web");
    answer(&mut harness, true);

    asks(&mut harness, agent, 7, run_ask(), 2);
    assert_eq!(card_id(&harness, "web"), None);

    asks(&mut harness, agent, 8, run_ask(), 1);
    assert_eq!(card_id(&harness, "web"), Some(8));
}

#[test]
fn show_all_is_ignored_for_the_first_half_second_too() {
    let (mut harness, _) = asked(send_ask(&"line\n".repeat(20)));
    let opened = |harness: &mut Harness| harness.app.agent.conversations.card_mut("web").expect("a card").opened;

    harness.press(Message::AgentCardOpened);
    assert!(!opened(&mut harness));

    arm(&mut harness, "web");
    harness.press(Message::AgentCardOpened);
    assert!(opened(&mut harness));
}

#[test]
fn each_card_that_replaces_another_flips_its_widget_slot() {
    let (mut harness, agent) = asked(run_ask());
    let slot = |harness: &mut Harness| harness.app.agent.conversations.card_mut("web").expect("a card").alternate;
    let first = slot(&mut harness);

    asks(&mut harness, agent, 7, run_ask(), 2);
    assert_eq!(slot(&mut harness), first);
    asks(&mut harness, agent, 8, run_ask(), 1);
    assert_eq!(slot(&mut harness), !first);
    asks(&mut harness, agent, 11, run_ask(), 1);
    assert_eq!(slot(&mut harness), first);
}

fn listed_models(harness: &mut Harness, provider: porthmos_core::ProviderKind, ids: &[&str]) {
    let models = ids
        .iter()
        .map(|id| porthmos_core::ModelInfo { id: (*id).to_string(), ..porthmos_core::ModelInfo::default() })
        .collect();
    models_event(harness, provider, Ok(models), false);
}

fn models_event(
    harness: &mut Harness, provider: porthmos_core::ProviderKind,
    outcome: Result<Vec<porthmos_core::ModelInfo>, porthmos_core::Message>, needs_key: bool,
) {
    let request = harness.app.agent_models_request(&provider.into());
    harness.feed(Event::Models { provider: provider.into(), request, outcome, needs_key });
}

fn asked_lists(harness: &mut Harness) -> Vec<String> {
    harness
        .sent()
        .iter()
        .filter_map(|command| match command {
            Command::ListModels { provider, .. } => Some(provider.to_string()),
            _ => None,
        })
        .collect()
}

fn pick(harness: &mut Harness, provider: porthmos_core::ProviderKind, model: &str) {
    harness.press(Message::AgentModelPicked(provider.into(), model.to_string()));
}

#[test]
fn the_selector_lists_only_providers_that_returned_models() {
    use porthmos_core::ProviderKind::{Anthropic, ChatGpt, OpenAi};
    let mut harness = ready(&["web"]);
    listed_models(&mut harness, OpenAi, &["gpt-a", "gpt-b"]);
    models_event(&mut harness, ChatGpt, Err("signed out".to_string().into()), true);

    let labels: Vec<String> = harness.app.agent_choices().iter().map(ToString::to_string).collect();

    assert_eq!(labels, ["OpenAI \u{b7} gpt-a", "OpenAI \u{b7} gpt-b"]);
    let chosen = harness.app.agent_chosen();
    assert_eq!(chosen.provider, Anthropic.into());
    assert_eq!(chosen.model, porthmos_core::default_agent_model(Anthropic));
}

#[test]
fn opening_the_selector_asks_only_for_lists_it_does_not_have() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web"]);
    harness.press(Message::AgentSelectorOpened);
    assert_eq!(
        asked_lists(&mut harness),
        ["anthropic", "openai", "chatgpt", "copilot", "ollama", "lmstudio", "llamacpp"]
    );

    harness.press(Message::AgentSelectorOpened);
    assert!(asked_lists(&mut harness).is_empty());

    listed_models(&mut harness, OpenAi, &["gpt-a"]);
    models_event(&mut harness, porthmos_core::ProviderKind::Anthropic, Err("no key".to_string().into()), true);
    models_event(&mut harness, porthmos_core::ProviderKind::ChatGpt, Err("offline".to_string().into()), false);
    harness.press(Message::AgentSelectorOpened);
    assert_eq!(asked_lists(&mut harness), ["chatgpt"]);

    harness
        .feed(Event::ProviderKeySaved { provider: porthmos_core::ProviderKind::Anthropic.into(), session_only: false });
    harness.press(Message::AgentSelectorOpened);
    assert_eq!(asked_lists(&mut harness), ["anthropic"]);
}

#[test]
fn a_changed_key_forgets_that_providers_list() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web"]);
    listed_models(&mut harness, OpenAi, &["gpt-a"]);

    harness.feed(Event::ProviderKeySaved { provider: OpenAi.into(), session_only: false });

    assert!(harness.app.agent_choices().is_empty());
}

#[test]
fn picking_a_model_in_the_panel_sets_provider_and_model() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web"]);

    pick(&mut harness, OpenAi, "gpt-a");

    assert!(harness.sent().is_empty(), "the default in Settings is not changed by a pick in one chat");
    assert_eq!(harness.app.agent_chosen().to_string(), "OpenAI \u{b7} gpt-a");
    assert_eq!(harness.app.agent_default_choice().provider, porthmos_core::ProviderKind::Anthropic.into());
}

#[test]
fn a_pick_is_ignored_while_a_run_is_going() {
    let mut harness = ready(&["web"]);
    send(&mut harness, "one");
    assert!(!harness.app.agent_selector_enabled());

    pick(&mut harness, porthmos_core::ProviderKind::OpenAi, "gpt-a");

    assert!(harness.sent().is_empty());
    assert_eq!(harness.app.agent_provider(), porthmos_core::ProviderKind::Anthropic);
}

#[test]
fn the_selector_always_offers_the_model_in_use() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web"]);
    assert_eq!(harness.app.agent_selector_options(), [harness.app.agent_chosen()]);

    listed_models(&mut harness, OpenAi, &["gpt-a"]);
    let options: Vec<String> = harness.app.agent_selector_options().iter().map(ToString::to_string).collect();
    assert_eq!(options, ["Claude \u{b7} claude-sonnet-5-5", "OpenAI \u{b7} gpt-a"]);

    pick(&mut harness, OpenAi, "gpt-a");
    assert_eq!(harness.app.agent_selector_options(), harness.app.agent_choices());
}

#[test]
fn picking_the_model_already_in_use_changes_nothing() {
    let mut harness = ready(&["web"]);
    let chosen = harness.app.agent_chosen();

    harness.press(Message::AgentModelPicked(chosen.provider, chosen.model));

    assert!(harness.sent().is_empty());
    assert_eq!(harness.app.gui_settings().agent_model, "");
}

#[test]
fn a_reply_to_an_older_request_is_dropped() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web"]);
    harness.press(Message::AgentSelectorOpened);
    let old = harness.app.agent_models_request(&OpenAi.into());

    harness.feed(Event::ProviderKeySaved { provider: OpenAi.into(), session_only: false });
    let stale = Ok(vec![porthmos_core::ModelInfo { id: "stale".to_string(), ..porthmos_core::ModelInfo::default() }]);
    harness.feed(Event::Models { provider: OpenAi.into(), request: old, outcome: stale.clone(), needs_key: false });
    assert!(harness.app.agent_choices().is_empty());

    harness.press(Message::AgentSelectorOpened);
    listed_models(&mut harness, OpenAi, &["fresh"]);
    harness.feed(Event::Models { provider: OpenAi.into(), request: old, outcome: stale, needs_key: false });

    let labels: Vec<String> = harness.app.agent_choices().iter().map(ToString::to_string).collect();
    assert_eq!(labels, ["OpenAI \u{b7} fresh"]);
}

#[test]
fn a_pick_is_ignored_while_a_card_is_waiting() {
    let (mut harness, _) = asked(send_ask("short"));
    harness.sent();
    assert!(!harness.app.agent_selector_enabled());

    pick(&mut harness, porthmos_core::ProviderKind::OpenAi, "gpt-a");

    assert!(harness.sent().is_empty());
}

#[test]
fn the_panel_says_when_a_local_model_is_needed() {
    let mut harness = ready(&["db"]);
    harness.feed(Event::Profiles(vec![profile("db", None, true)]));
    assert_eq!(harness.app.agent_readiness(), Readiness::CloudBlocked);
    let reason = harness.app.agent_readiness().reason().unwrap();
    assert!(reason.contains("local model") && reason.contains("Settings"), "{reason}");

    harness.press(Message::AgentModelPicked(porthmos_core::ProviderKind::Ollama.into(), "qwen".to_string()));
    assert_eq!(harness.app.agent_readiness(), Readiness::CloudBlocked);

    harness.press(Message::AgentOpenSettings);
    harness.press(Message::SettingsAgentProviderChosen(porthmos_core::ProviderKind::Ollama.into()));
    harness.press(Message::SettingsEndpointRunsHere(true));
    harness.press(Message::RailChosen(crate::view::rail::Rail::Files));

    assert_eq!(harness.app.agent_readiness(), Readiness::Ready);
}

#[test]
fn the_selector_asks_every_server_and_lists_its_models() {
    let mut harness = ready(&["web"]);

    harness.press(Message::AgentSelectorOpened);
    assert_eq!(
        asked_lists(&mut harness),
        ["anthropic", "openai", "chatgpt", "copilot", "ollama", "lmstudio", "llamacpp"]
    );
    listed_models(&mut harness, porthmos_core::ProviderKind::Ollama, &["qwen"]);

    let labels: Vec<String> = harness.app.agent_choices().iter().map(ToString::to_string).collect();
    assert_eq!(labels, ["Ollama \u{b7} qwen"]);
}

#[test]
fn the_selector_puts_warnings_before_the_name_so_they_are_not_cut_off() {
    let mut harness = ready(&["web"]);
    harness.press(Message::AgentSelectorOpened);
    let provider = porthmos_core::ProviderId::from(porthmos_core::ProviderKind::Ollama);
    let request = harness.app.agent_models_request(&provider);
    let far = porthmos_core::ModelInfo {
        id: "far".to_string(),
        context: Some(32_768),
        tools: Some(false),
        remote: true,
        ..porthmos_core::ModelInfo::default()
    };
    let near = porthmos_core::ModelInfo { id: "near".to_string(), remote: true, ..porthmos_core::ModelInfo::default() };

    harness.feed(Event::Models { provider, request, outcome: Ok(vec![far, near]), needs_key: false });

    let labels: Vec<String> = harness.app.agent_choices().iter().map(ToString::to_string).collect();
    assert_eq!(labels, ["Ollama \u{b7} runs elsewhere \u{b7} near"], "a model without tools is not offered");
}

fn sent_mode(harness: &mut Harness, text: &str) -> (AgentId, AgentMode) {
    typed(harness, text);
    harness.press(Message::AgentSendPressed);
    let sent = harness.sent();
    let found = sent.iter().find_map(|command| match command {
        Command::AgentSend { agent, mode, .. } => Some((*agent, *mode)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("{sent:?}"))
}

fn done(harness: &mut Harness, agent: AgentId) {
    event(harness, agent, AgentEvent::Finished(FinishReason::Answered));
}

fn pick_mode(harness: &mut Harness, mode: AgentMode) {
    harness.press(Message::AgentModePicked(mode));
}

#[test]
fn a_new_conversation_is_in_auto_and_sends_its_mode() {
    let mut harness = ready(&["web"]);
    assert_eq!(harness.app.agent_mode(), AgentMode::Auto);
    let (agent, mode) = sent_mode(&mut harness, "go");
    assert_eq!(mode, AgentMode::Auto);
    done(&mut harness, agent);

    pick_mode(&mut harness, AgentMode::Allow);
    let (_, mode) = sent_mode(&mut harness, "again");

    assert_eq!(mode, AgentMode::Allow);
}

#[test]
fn the_mode_returns_to_auto_after_new_chat_disconnect_and_provider_change() {
    for ending in ["new chat", "disconnect", "provider"] {
        let mut harness = ready(&["web"]);
        pick_mode(&mut harness, AgentMode::Allow);
        let (agent, _) = sent_mode(&mut harness, "go");
        done(&mut harness, agent);
        assert_eq!(harness.app.agent_mode(), AgentMode::Allow);

        match ending {
            "new chat" => harness.press(Message::AgentNewChatPressed),
            "disconnect" => harness.app.agent.conversations.disconnected(1),
            _ => harness.press(Message::AgentModelPicked(ProviderKind::OpenAi.into(), "gpt-5".to_string())),
        }

        assert_eq!(harness.app.agent_mode(), AgentMode::Auto, "{ending}");
    }
}

#[test]
fn the_mode_does_not_carry_to_another_connection_or_session() {
    let mut conversations = crate::agent::Conversations::default();
    conversations.set_mode("web", 1, AgentMode::Allow);

    assert_eq!(conversations.mode("web", 1), AgentMode::Allow);
    assert_eq!(conversations.mode("db", 1), AgentMode::Auto);
    assert_eq!(conversations.mode("web", 2), AgentMode::Auto);
}

#[test]
fn production_shows_always_ask_and_cannot_change_it() {
    let mut harness = ready(&["web"]);
    harness.feed(Event::Profiles(vec![profile("web", Some("production"), false)]));
    harness.sent();
    assert_eq!(harness.app.agent_readiness(), Readiness::Production);

    pick_mode(&mut harness, AgentMode::Allow);

    assert_eq!(harness.app.agent_mode(), AgentMode::Ask);
    assert!(!harness.app.agent_mode_selectable());
    assert_eq!(sent_mode(&mut harness, "go").1, AgentMode::Ask);
}

#[test]
fn the_mode_cannot_change_while_a_run_is_going() {
    let mut harness = ready(&["web"]);
    assert!(harness.app.agent_mode_selectable());
    sent_mode(&mut harness, "go");

    pick_mode(&mut harness, AgentMode::Allow);

    assert!(!harness.app.agent_mode_selectable());
    assert_eq!(harness.app.agent_mode(), AgentMode::Auto);
}

#[test]
fn only_allow_shows_the_warning_line() {
    let mut harness = ready(&["web"]);
    assert_eq!(harness.app.agent_mode_warning(), None);

    pick_mode(&mut harness, AgentMode::Allow);

    assert_eq!(
        harness.app.agent_mode_warning().as_deref(),
        Some("Commands run without asking, except destructive ones and those run with sudo. There is no undo.")
    );
}

#[test]
fn the_new_card_button_obeys_the_arm_delay_and_no_key_presses_it() {
    let ask = ApprovalAsk::Run {
        command: CardText::new("systemctl restart x"),
        caution: None,
        rememberable: true,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };
    let (mut harness, agent) = asked(ask);

    harness.press(Message::AgentCardAnswered(CardAnswer::Remember));
    assert!(harness.sent().is_empty());
    arm(&mut harness, "web");
    for named in [iced::keyboard::key::Named::Enter, iced::keyboard::key::Named::Space] {
        let main = harness.main_id();
        let press = KeyPress {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            modifiers: Modifiers::empty(),
            text: None,
        };
        harness.press(Message::WindowKey(main, press));
    }
    assert!(!harness.sent().iter().any(|command| matches!(command, Command::AgentDecide { .. })));
    harness.press(Message::AgentCardAnswered(CardAnswer::Remember));

    let sent = harness.sent();
    assert!(
        matches!(sent.as_slice(), [Command::AgentDecide { agent: to, card: 7, answer: CardAnswer::Remember, .. }] if *to == agent),
        "{sent:?}"
    );
}

#[test]
fn a_suggestion_fills_the_composer_without_sending() {
    let mut harness = ready(&["web"]);

    harness.press(Message::AgentSuggestionChosen("What is using the disk?".to_string()));

    assert_eq!(draft(&harness), "What is using the disk?");
    assert!(harness.sent().is_empty());
}

#[test]
fn a_steps_box_opens_and_closes_by_its_first_row() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "go");
    let started = |id: &str| AgentEvent::ToolStarted {
        id: id.to_string(),
        name: "read_logs".to_string(),
        arguments: serde_json::json!({}),
    };
    for id in ["a", "b"] {
        harness.feed(Event::Agent { agent, event: started(id) });
    }
    let open = |harness: &Harness| harness.app.agent_conversations().get("web").unwrap().steps_toggled("a");

    harness.press(Message::AgentStepsToggled(1));
    assert!(open(&harness));
    harness.press(Message::AgentStepsToggled(1));
    assert!(!open(&harness));
}

#[test]
fn a_suggestion_keeps_what_was_typed_and_moves_the_keys_to_the_composer() {
    let mut harness = ready(&["web"]);

    let units = harness.app.update(Message::AgentSuggestionChosen("What is using the disk?".to_string())).units();
    assert_eq!(units, 1);

    harness.press(Message::AgentSuggestionChosen("Which services have failed?".to_string()));
    assert_eq!(draft(&harness), "What is using the disk?\nWhich services have failed?");
}

fn saved_info(id: &str) -> porthmos_core::conversations::ConversationInfo {
    porthmos_core::conversations::ConversationInfo {
        id: id.to_string(),
        title: "why is it slow".to_string(),
        updated: Default::default(),
    }
}

#[test]
fn a_saved_conversation_is_listed_opened_and_carried_on() {
    use porthmos_core::conversations::SavedStep;

    let mut harness = ready(&["web"]);
    let (old, ..) = send(&mut harness, "go");
    event(&mut harness, old, AgentEvent::Finished(porthmos_core::FinishReason::Answered));

    harness.press(Message::AgentSavedPressed);
    assert!(matches!(harness.sent().as_slice(), [Command::ListConversations { connection }] if connection == "web"));
    harness.feed(porthmos_core::Event::Conversations { connection: "web".into(), list: vec![saved_info("1-1")] });
    assert_eq!(harness.app.agent_saved().and_then(|saved| saved.list.as_ref()).map(Vec::len), Some(1));

    harness.press(Message::AgentSavedChosen("1-1".into()));
    let sent = harness.sent();
    let [Command::OpenConversation { agent, session: 1, id }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    let (agent, id) = (*agent, id.clone());
    assert_eq!(id, "1-1");
    assert_ne!(agent, old);
    harness.feed(porthmos_core::Event::ConversationOpened {
        agent,
        connection: "web".into(),
        steps: vec![SavedStep::User("why".into()), SavedStep::Answer("because".into())],
    });

    assert!(matches!(harness.sent().as_slice(), [Command::AgentReset { agent: replaced }] if *replaced == old));
    assert!(harness.app.agent_saved().is_none());
    assert_eq!(harness.app.agent_copy_text(1).as_deref(), Some("because"));
    let (carried, ..) = send(&mut harness, "and now?");
    assert_eq!(carried, agent);
    assert_eq!(harness.app.agent_conversations().get("web").unwrap().entries.len(), 3);
}

#[test]
fn deleting_a_saved_conversation_asks_first() {
    let mut harness = ready(&["web"]);
    harness.press(Message::AgentSavedPressed);
    harness.sent();
    harness.feed(porthmos_core::Event::Conversations { connection: "web".into(), list: vec![saved_info("1-1")] });

    harness.press(Message::AgentSavedDeletePressed("1-1".into()));
    assert!(harness.sent().is_empty());
    harness.press(Message::ModalAccepted);

    assert!(matches!(harness.sent().as_slice(), [Command::DeleteConversation { id, .. }] if id == "1-1"));
}

#[test]
fn the_saved_list_is_narrowed_by_title_ignoring_case() {
    let info = |title: &str| porthmos_core::conversations::ConversationInfo {
        id: title.to_string(),
        title: title.to_string(),
        updated: chrono::DateTime::UNIX_EPOCH,
    };
    let saved = crate::app::SavedList {
        connection: "web".into(),
        list: Some(vec![info("Disk is full"), info("nginx down")]),
        filter: " DISK ".into(),
        renaming: None,
    };
    let titles: Vec<&str> = saved.shown().map(|info| info.title.as_str()).collect();
    assert_eq!(titles, ["Disk is full"]);
}

#[test]
fn a_message_typed_during_a_run_waits_and_is_sent_when_the_run_ends() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "first");

    typed(&mut harness, "second");
    harness.press(Message::AgentSendPressed);

    assert_eq!(harness.app.agent_queued(), Some("second"));
    assert_eq!(draft(&harness), "");
    assert!(harness.sent().is_empty(), "nothing is sent while the run goes on");

    event(&mut harness, agent, AgentEvent::Finished(FinishReason::Answered));

    assert!(matches!(harness.sent().as_slice(), [Command::AgentSend { text, .. }] if text == "second"));
    assert_eq!(harness.app.agent_queued(), None);
}

#[test]
fn stopping_a_run_drops_the_message_waiting_behind_it() {
    let mut harness = ready(&["web"]);
    let (agent, ..) = send(&mut harness, "first");
    typed(&mut harness, "second");
    harness.press(Message::AgentSendPressed);

    harness.press(Message::AgentStopPressed);
    event(&mut harness, agent, AgentEvent::Finished(FinishReason::Cancelled));

    assert_eq!(harness.app.agent_queued(), None);
    assert!(!harness.sent().iter().any(|command| matches!(command, Command::AgentSend { .. })));
}

#[test]
fn the_whole_chat_can_be_copied_as_plain_text() {
    let mut harness = ready(&["web"]);
    assert_eq!(harness.app.agent_conversation_text(), None);
    let (agent, ..) = send(&mut harness, "why is it down");
    event(&mut harness, agent, AgentEvent::TextDelta("Checking.".into()));

    let text = harness.app.agent_conversation_text().unwrap();

    assert_eq!(text, "You: why is it down\n\nAgent: Checking.");
}

#[test]
fn nothing_is_offered_to_the_agent_from_an_empty_log_or_without_a_selected_service() {
    let harness = ready(&["web"]);
    assert_eq!(harness.app.agent_log_question(), None);
    assert_eq!(harness.app.agent_service_question(), None);
}

#[test]
fn a_pick_in_one_chat_is_sent_with_that_chats_messages_only() {
    use porthmos_core::ProviderKind::OpenAi;
    let mut harness = ready(&["web", "db"]);
    pick(&mut harness, OpenAi, "gpt-a");

    typed(&mut harness, "hello");
    harness.press(Message::AgentSendPressed);

    assert!(matches!(harness.sent().as_slice(),
        [Command::AgentSend { model: Some((provider, model)), .. }] if *provider == OpenAi.into() && model == "gpt-a"));
}

#[test]
fn nothing_is_offered_about_a_process_or_a_file_when_none_is_selected() {
    let harness = ready(&["web"]);
    assert_eq!(harness.app.agent_process_question(), None);
}

#[test]
fn the_mode_menu_remembers_whether_it_is_open() {
    let mut harness = ready(&["web"]);
    assert!(!harness.app.agent_mode_menu_open());

    harness.press(Message::AgentModeMenu(true));
    assert!(harness.app.agent_mode_menu_open());

    harness.press(Message::AgentModeMenu(false));
    assert!(!harness.app.agent_mode_menu_open());
}
