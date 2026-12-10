use porthmos_core::{
    AgentEvent, Approval, ApprovalAsk, ApprovalCard, CardAnswer, CardText, FailureKind, FinishReason, ReleasedText,
    ToolOutcome, Usage, i18n,
};

use super::*;

const SECRET: &str = "line-from-the-server-9f3a";

fn text(value: &str) -> AgentEvent {
    AgentEvent::TextDelta(value.to_string())
}

fn started(id: &str) -> AgentEvent {
    AgentEvent::ToolStarted {
        id: id.to_string(),
        name: "read_logs".to_string(),
        arguments: serde_json::json!({"n": 5}),
    }
}

fn released(id: &str, output: &str) -> AgentEvent {
    let outcome = ToolOutcome::Released { text: ReleasedText::new(output), truncated: true };
    AgentEvent::ToolFinished { id: id.to_string(), outcome, status: None, approval: None, reason: None }
}

fn finished(reason: FinishReason) -> AgentEvent {
    AgentEvent::Finished(reason)
}

fn sent(state: &mut Conversations, name: &str) -> u64 {
    state.send(name, 1, "why is it down").expect("an agent id")
}

fn entries<'a>(state: &'a Conversations, name: &str) -> &'a [Entry] {
    &state.get(name).expect("a conversation").entries
}

fn row<'a>(state: &'a Conversations, name: &str) -> &'a ToolRow {
    entries(state, name)
        .iter()
        .find_map(|entry| match entry {
            Entry::Tool(row) => Some(row),
            _ => None,
        })
        .expect("a tool row")
}

fn notices(state: &Conversations, name: &str) -> Vec<String> {
    entries(state, name)
        .iter()
        .filter_map(|entry| match entry {
            Entry::Notice(notice) => Some(notice.text.clone()),
            _ => None,
        })
        .collect()
}

fn dividers(state: &Conversations, name: &str) -> usize {
    entries(state, name).iter().filter(|entry| matches!(entry, Entry::Divider)).count()
}

#[test]
fn deltas_join_into_one_answer_and_a_tool_row_splits_it() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");

    for event in [text("a"), text("b"), started("c1"), text("c")] {
        state.apply(agent, event);
    }

    let shown = entries(&state, "web");
    assert!(matches!(shown, [Entry::User(_), Entry::Answer(first), Entry::Tool(_), Entry::Answer(second)]
        if first == "ab" && second == "c"));
}

#[test]
fn tool_row_goes_running_waiting_done_and_keeps_the_released_text() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");

    state.apply(agent, started("c1"));
    assert_eq!(row(&state, "web").status, ToolStatus::Running);
    assert_eq!(row(&state, "web").name, "read_logs");
    assert_eq!(row(&state, "web").arguments, r#"{"n":5}"#);
    state.apply(agent, AgentEvent::ToolResultHeld { id: "c1".to_string() });
    assert_eq!(row(&state, "web").status, ToolStatus::Waiting);
    state.apply(agent, released("c1", SECRET));

    assert_eq!(row(&state, "web").status, ToolStatus::Done { truncated: true });
    assert_eq!(row(&state, "web").output.as_ref().unwrap().as_str(), SECRET);
}

#[test]
fn withheld_and_failed_rows_keep_no_output() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    for (id, outcome) in [("c1", ToolOutcome::Withheld), ("c2", ToolOutcome::Failed(FailureKind::Declined))] {
        state.apply(agent, started(id));
        state.apply(
            agent,
            AgentEvent::ToolFinished { id: id.to_string(), outcome, status: None, approval: None, reason: None },
        );
    }

    let rows: Vec<(ToolStatus, bool)> = entries(&state, "web")
        .iter()
        .filter_map(|entry| match entry {
            Entry::Tool(row) => Some((row.status, row.output.is_some())),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [(ToolStatus::Withheld, false), (ToolStatus::Failed(FailureKind::Declined), false)]);
}

#[test]
fn every_finish_reason_but_answered_adds_its_notice() {
    let cases = [
        (FinishReason::AnswerCutOff, "agent.finish.answer_cut_off"),
        (FinishReason::Cancelled, "agent.finish.cancelled"),
        (FinishReason::TurnLimit, "agent.finish.turn_limit"),
        (FinishReason::OutputBudget, "agent.finish.output_budget"),
        (FinishReason::ContextFull, "agent.finish.context_full"),
        (FinishReason::TimedOut, "agent.finish.timed_out"),
        (FinishReason::ToolsUnavailable, "agent.finish.tools_unavailable"),
        (FinishReason::RepeatedFailure, "agent.finish.repeated_failure"),
    ];
    for (reason, key) in cases {
        let mut state = Conversations::default();
        let agent = sent(&mut state, "web");
        state.apply(agent, finished(reason));

        let shown = notices(&state, "web");
        assert_eq!(shown, [i18n::text(key)], "{reason:?}");
        assert_ne!(shown[0], key, "{key} is not translated");
        assert!(!state.get("web").unwrap().running);
    }
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, finished(FinishReason::Answered));
    assert!(notices(&state, "web").is_empty());
    assert!(!state.get("web").unwrap().running);
}

#[test]
fn finishing_marks_unfinished_tool_rows_stopped() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, started("c1"));

    state.apply(agent, finished(FinishReason::Cancelled));

    assert_eq!(row(&state, "web").status, ToolStatus::Stopped);
}

#[test]
fn events_after_the_terminal_event_or_for_an_unknown_agent_change_nothing() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, finished(FinishReason::Answered));
    let before = format!("{state:?}");

    state.apply(agent, text("late"));
    state.apply(agent, finished(FinishReason::Cancelled));
    state.failed(agent, "late".to_string());
    state.redacted(agent, 2);
    state.apply(agent + 100, text("nobody"));
    assert!(state.refused(agent + 100, "no".to_string(), false).is_none());

    assert_eq!(format!("{state:?}"), before);
}

#[test]
fn failed_adds_an_error_notice_and_ends_the_run() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, started("c1"));

    state.failed(agent, "the provider said no".to_string());

    assert!(!state.get("web").unwrap().running);
    assert_eq!(row(&state, "web").status, ToolStatus::Stopped);
    assert!(matches!(entries(&state, "web").last(), Some(Entry::Notice(notice))
        if notice.is_error && notice.text == "the provider said no" && !notice.open_settings));
}

#[test]
fn refused_send_removes_the_user_entry_and_returns_the_text() {
    let mut state = Conversations::default();
    let agent = state.send("web", 1, "  keep me  ").unwrap();

    let restored = state.refused(agent, "no key".to_string(), true);

    assert_eq!(restored, Some(("web".to_string(), "keep me".to_string())));
    assert!(matches!(entries(&state, "web"), [Entry::Notice(notice)] if notice.open_settings && notice.is_error));
    assert!(!state.get("web").unwrap().running);
}

#[test]
fn send_while_running_or_blank_is_ignored() {
    let mut state = Conversations::default();
    assert!(state.send("web", 1, "   \n").is_none());
    assert!(state.get("web").is_none());
    sent(&mut state, "web");

    assert!(state.send("web", 1, "again").is_none());

    assert_eq!(entries(&state, "web").len(), 1);
}

#[test]
fn a_new_session_gets_a_new_agent_and_a_divider() {
    let mut state = Conversations::default();
    let first = sent(&mut state, "web");
    state.apply(first, finished(FinishReason::Answered));
    let same = state.send("web", 1, "again").unwrap();
    state.apply(same, finished(FinishReason::Answered));
    assert_eq!(same, first);
    assert_eq!(dividers(&state, "web"), 0);

    let second = state.send("web", 2, "after reconnect").unwrap();

    assert_ne!(second, first);
    assert_eq!(dividers(&state, "web"), 1);
    assert!(matches!(entries(&state, "web"), [.., Entry::Divider, Entry::User(_)]));
}

#[test]
fn provider_change_adds_a_divider_before_the_next_send() {
    let mut state = Conversations::default();
    let first = sent(&mut state, "web");
    state.apply(first, finished(FinishReason::Answered));

    state.provider_changed();
    assert_eq!(dividers(&state, "web"), 0);
    let next = state.send("web", 1, "again").unwrap();
    state.apply(next, finished(FinishReason::Answered));
    state.send("web", 1, "and again").unwrap();

    assert_eq!(next, first);
    assert_eq!(dividers(&state, "web"), 1);
}

#[test]
fn disconnect_stops_the_run_and_keeps_the_transcript() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, started("c1"));

    state.disconnected(1);

    assert!(!state.get("web").unwrap().running);
    assert_eq!(row(&state, "web").status, ToolStatus::Stopped);
    assert_eq!(entries(&state, "web").len(), 2);
}

#[test]
fn background_conversation_receives_its_own_events_only() {
    let mut state = Conversations::default();
    let web = sent(&mut state, "web");
    let db = state.send("db", 2, "check").unwrap();
    assert_ne!(web, db);

    state.apply(db, text("from db"));

    assert_eq!(entries(&state, "web").len(), 1);
    assert!(matches!(entries(&state, "db").last(), Some(Entry::Answer(answer)) if answer == "from db"));
}

#[test]
fn reset_clears_and_is_refused_while_running() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    assert!(state.reset("web").is_none());
    assert_eq!(entries(&state, "web").len(), 1);
    state.apply(agent, finished(FinishReason::Answered));

    assert_eq!(state.reset("web"), Some(agent));

    assert!(state.get("web").is_none());
    assert!(state.reset("web").is_none());
    assert_ne!(sent(&mut state, "web"), agent);
}

#[test]
fn usage_is_kept_for_the_run_and_cleared_by_the_next_send() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    let turn = Usage { input_tokens: 1, output_tokens: 1, cached_input_tokens: 0 };
    state.apply(agent, AgentEvent::Usage { turn, run_input_last: 1200, run_output: 80, limit: 4800 });
    state.apply(agent, finished(FinishReason::Answered));
    assert_eq!(state.get("web").unwrap().usage, Some((1200, 80)));

    state.send("web", 1, "next").unwrap();

    assert_eq!(state.get("web").unwrap().usage, None);
}

#[test]
fn redacted_input_is_noted_with_the_count() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");

    state.redacted(agent, 2);

    assert_eq!(notices(&state, "web"), [i18n::plural("agent.input_redacted", 2)]);
    assert!(notices(&state, "web")[0].contains('2'));
    assert!(state.get("web").unwrap().running);
}

#[test]
fn toggle_row_opens_and_closes_that_row() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, started("c1"));

    state.toggle_row("web", "c1");
    assert!(row(&state, "web").expanded);
    state.toggle_row("web", "c1");
    assert!(!row(&state, "web").expanded);
}

#[test]
fn debug_of_the_state_never_shows_tool_output() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, started("c1"));
    state.apply(agent, released("c1", SECRET));

    assert!(!format!("{state:?}").contains(SECRET));
}

fn command_started(id: &str) -> AgentEvent {
    AgentEvent::ToolStarted {
        id: id.to_string(),
        name: "run_command".to_string(),
        arguments: serde_json::json!({ "command": SECRET }),
    }
}

fn run_card(rememberable: bool) -> ApprovalCard {
    let ask = ApprovalAsk::Run {
        command: CardText::new(SECRET),
        caution: None,
        rememberable,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };
    ApprovalCard {
        id: 4,
        connection: "web".to_string(),
        tool: "run_command".to_string(),
        production: false,
        ask,
        queued: Vec::new(),
    }
}

#[test]
fn a_command_row_keeps_the_command_exit_status_and_approval() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, command_started("c1"));
    let outcome = ToolOutcome::Released { text: ReleasedText::new("ok"), truncated: false };

    let approval = Some(Approval::AllowMode);
    state.apply(
        agent,
        AgentEvent::ToolFinished { id: "c1".to_string(), outcome, status: Some(2), approval, reason: None },
    );

    let row = row(&state, "web");
    assert_eq!((row.command.as_deref(), row.exit, row.approval), (Some(SECRET), Some(2), approval));
}

#[test]
fn a_stopped_running_command_reads_outcome_unknown_and_one_still_waiting_reads_stopped() {
    let unknown = ToolStatus::Failed(FailureKind::OutcomeUnknown);
    let cases = [
        (None, unknown),
        (Some(CardAnswer::Allow), unknown),
        (Some(CardAnswer::Remember), unknown),
        (Some(CardAnswer::Decline), ToolStatus::Stopped),
    ];
    for (answer, expected) in cases {
        let mut state = Conversations::default();
        let agent = sent(&mut state, "web");
        state.apply(agent, command_started("c1"));
        if let Some(answer) = answer {
            state.approval(agent, Some(run_card(true)), 1);
            state.card_mut("web").unwrap().shown_at -= ARM_DELAY;
            state.answer("web", answer, std::time::Instant::now()).expect("answered");
        }

        state.apply(agent, finished(FinishReason::Cancelled));

        assert_eq!(row(&state, "web").status, expected, "{answer:?}");
    }
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.approval(agent, Some(run_card(true)), 1);
    state.apply(agent, command_started("c1"));
    state.approval(agent, None, 0);
    state.apply(agent, finished(FinishReason::Cancelled));
    assert_eq!(row(&state, "web").status, ToolStatus::Stopped);
}

#[test]
fn remember_is_refused_on_a_card_that_does_not_offer_it() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.approval(agent, Some(run_card(false)), 1);
    state.card_mut("web").unwrap().shown_at -= ARM_DELAY;

    assert_eq!(state.answer("web", CardAnswer::Remember, std::time::Instant::now()), None);
    assert!(state.get("web").unwrap().card.is_some());
}

#[test]
fn debug_of_the_state_never_shows_a_command() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, command_started("c1"));
    state.approval(agent, Some(run_card(true)), 1);

    assert!(!format!("{state:?}").contains(SECRET));
}

#[test]
fn a_card_that_arrives_before_the_previous_command_finishes_still_reads_stopped() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, command_started("c1"));
    state.approval(agent, Some(run_card(true)), 1);
    let outcome = ToolOutcome::Released { text: ReleasedText::new("ok"), truncated: false };
    state.apply(
        agent,
        AgentEvent::ToolFinished { id: "c1".to_string(), outcome, status: Some(0), approval: None, reason: None },
    );
    state.apply(agent, command_started("c2"));

    state.apply(agent, finished(FinishReason::Cancelled));

    let last = entries(&state, "web").iter().rev().find_map(|entry| match entry {
        Entry::Tool(row) => Some((row.id.as_str(), row.status)),
        _ => None,
    });
    assert_eq!(last, Some(("c2", ToolStatus::Stopped)));
}

#[test]
fn an_answered_card_sent_again_does_not_make_a_running_command_read_stopped() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, command_started("c1"));
    state.approval(agent, Some(run_card(true)), 1);
    state.card_mut("web").unwrap().shown_at -= ARM_DELAY;
    state.answer("web", CardAnswer::Allow, std::time::Instant::now()).expect("answered");
    state.approval(agent, Some(run_card(true)), 1);

    state.apply(agent, finished(FinishReason::Cancelled));

    assert_eq!(row(&state, "web").status, ToolStatus::Failed(FailureKind::OutcomeUnknown));
}

#[test]
fn changing_the_provider_removes_the_settings_error_it_made_stale() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.refused(agent, "No API key is saved for Claude".to_string(), true);
    let agent = sent(&mut state, "web");
    state.refused(agent, "busy".to_string(), false);

    state.provider_changed();

    assert_eq!(notices(&state, "web"), ["busy"]);
}

fn can_continue(state: &Conversations, name: &str) -> bool {
    entries(state, name).iter().any(|entry| matches!(entry, Entry::Notice(notice) if notice.can_continue))
}

#[test]
fn a_run_cut_short_offers_to_continue_until_the_next_message_and_an_answered_run_does_not() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.apply(agent, finished(FinishReason::AnswerCutOff));
    assert!(can_continue(&state, "web"));

    sent(&mut state, "web");
    assert!(!can_continue(&state, "web"), "a new message takes the offer back");

    state.apply(agent, finished(FinishReason::ContextFull));
    assert!(!can_continue(&state, "web"), "a full context is not cured by carrying on");
    state.apply(agent, finished(FinishReason::Answered));
    assert!(!can_continue(&state, "web"));
}

#[test]
fn a_failed_run_offers_to_continue() {
    let mut state = Conversations::default();
    let agent = sent(&mut state, "web");
    state.failed(agent, "network error".to_string());
    assert!(can_continue(&state, "web"));
}

#[test]
fn a_reopened_chat_keeps_declined_and_denied_steps_as_they_were() {
    let step = |text: &str| SavedStep::Tool {
        id: "1".into(),
        name: "run_command".into(),
        arguments: serde_json::json!({}),
        output: Some(ReleasedText::new(text)),
        failed: true,
    };
    let status = |text: &str| match restored(step(text)) {
        Entry::Tool(row) => row.status,
        _ => panic!("a tool row"),
    };
    assert_eq!(status("error: The owner declined this call."), ToolStatus::Failed(FailureKind::Declined));
    assert_eq!(status("error: The policy denied this call."), ToolStatus::Failed(FailureKind::Denied));
    assert_eq!(status("error: The tool failed: x"), ToolStatus::Failed(FailureKind::Failed));
}

#[test]
fn a_reopened_chat_remembers_the_exit_status_of_a_command() {
    let step = |text: &str| SavedStep::Tool {
        id: "1".into(),
        name: "run_command".into(),
        arguments: serde_json::json!({}),
        output: Some(ReleasedText::new(text)),
        failed: false,
    };
    let exit = |text: &str| match restored(step(text)) {
        Entry::Tool(row) => row.exit,
        _ => panic!("a tool row"),
    };
    assert_eq!(exit("exit status: 2\nerror output:\nls: no such file\n"), Some(2));
    assert_eq!(exit("exit status: 0\nfine"), Some(0));
    assert_eq!(exit("exit status: unknown\n"), None);
    assert_eq!(exit("plain output"), None);
}
