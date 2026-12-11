use porthmos_core::{AuditActor, AuditOutcome, AuditRecord, AuditStatus, Command, Event};

use super::super::Message;
use crate::shortcuts::Action;
use crate::testing::Harness;
use crate::workspace::Workspace;

pub(crate) fn record(seq: u64, connection: &str) -> AuditRecord {
    AuditRecord {
        v: 1,
        seq,
        time: Default::default(),
        actor: AuditActor::Agent("assistant".into()),
        action: "run_command".into(),
        connection: connection.into(),
        environment: String::new(),
        outcome: AuditOutcome::Ok,
        summary: "uptime".into(),
        duration_ms: 1,
        output_bytes: 2,
        redactions: 0,
        prev: String::new(),
        hash: String::new(),
    }
}

#[test]
fn the_page_reads_the_log_and_filters_by_connection() {
    let mut harness = Harness::new();
    harness.sent();

    harness.press(Message::ActionRequested(Action::ShowAudit));

    assert_eq!(harness.app.workspace(), Workspace::Audit);
    assert!(matches!(harness.sent().as_slice(), [Command::ReadAudit]));
    harness.feed(Event::AuditRead {
        records: vec![record(1, "web"), record(0, "db")],
        status: AuditStatus::Intact { records: 2 },
    });
    assert_eq!(harness.app.audit().connections(), ["db", "web"]);

    harness.press(Message::AuditConnectionChosen(Some("db".into())));
    assert_eq!(harness.app.audit().shown().map(|record| record.seq).collect::<Vec<_>>(), [0]);
    harness.press(Message::AuditConnectionChosen(None));
    assert_eq!(harness.app.audit().shown().count(), 2);
}

#[test]
fn the_page_filters_by_result_and_copies_what_is_shown() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::ShowAudit));
    let failed = AuditRecord { outcome: AuditOutcome::Failed, summary: "boom".into(), ..record(2, "web") };
    harness
        .feed(Event::AuditRead { records: vec![record(1, "web"), failed], status: AuditStatus::Intact { records: 2 } });

    harness.press(Message::AuditOutcomeChosen(Some(AuditOutcome::Failed)));

    assert_eq!(harness.app.audit().shown().count(), 1);
    let text = harness.app.audit().shown_text();
    assert_eq!(text.lines().count(), 1);
    assert!(text.contains("boom") && text.contains("run_command"), "{text}");
}

#[test]
fn a_calls_asked_and_approved_rows_fold_into_the_row_that_ends_it() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::ShowAudit));
    let step = |seq, outcome| AuditRecord { outcome, ..record(seq, "web") };
    let other = AuditRecord { action: "read_file".into(), ..record(5, "web") };
    harness.feed(Event::AuditRead {
        records: vec![
            step(1, AuditOutcome::Requested),
            step(2, AuditOutcome::Approved),
            step(3, AuditOutcome::Ok),
            step(4, AuditOutcome::Requested),
            other,
        ],
        status: AuditStatus::Intact { records: 5 },
    });

    let seqs = |harness: &Harness| harness.app.audit().shown().map(|record| record.seq).collect::<Vec<_>>();
    assert_eq!(seqs(&harness), [3, 4, 5], "a request still waiting on its answer stays");

    harness.press(Message::AuditFoldToggled);
    assert_eq!(seqs(&harness), [1, 2, 3, 4, 5]);
}
