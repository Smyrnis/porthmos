use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::testing::capture_logs;

enum Event {
    Notice { severity: Severity, message: Message },
}

impl Notice for Event {
    fn notice(severity: Severity, message: Message) -> Self {
        Event::Notice { severity, message }
    }
}

fn reporter() -> (Reporter<Event>, UnboundedReceiver<Event>) {
    let (events, received) = unbounded_channel();
    (Reporter::new(events), received)
}

fn notices(mut received: UnboundedReceiver<Event>) -> Vec<(Severity, String)> {
    std::iter::from_fn(|| received.try_recv().ok())
        .map(|Event::Notice { severity, message }| (severity, message.to_string()))
        .collect()
}

#[test]
fn an_error_is_logged_at_error_level_and_shown_once() {
    let (reporter, received) = reporter();

    let logs = capture_logs(|| reporter.report(Severity::Error, "it broke"));

    assert!(logs.contains("ERROR") && logs.contains("it broke"), "{logs}");
    assert_eq!(notices(received), vec![(Severity::Error, "it broke".to_string())]);
}

#[test]
fn a_warning_is_logged_at_warn_level_and_shown_once() {
    let (reporter, received) = reporter();

    let logs = capture_logs(|| reporter.report(Severity::Warning, "careful"));

    assert!(logs.contains("WARN") && logs.contains("careful"), "{logs}");
    assert_eq!(notices(received), vec![(Severity::Warning, "careful".to_string())]);
}

#[test]
fn an_info_report_is_logged_at_info_level() {
    let (reporter, received) = reporter();

    let logs = capture_logs(|| reporter.report(Severity::Info, "fyi"));

    assert!(logs.contains("INFO") && logs.contains("fyi"), "{logs}");
    assert_eq!(notices(received).len(), 1);
}

#[test]
fn a_cause_is_logged_in_full_but_the_notice_carries_only_the_message() {
    let (reporter, received) = reporter();
    let cause = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "secret detail");

    let logs = capture_logs(|| reporter.report_cause(Severity::Error, "Unable to delete", &cause));

    assert!(logs.contains("Unable to delete"), "{logs}");
    assert!(logs.contains("secret detail"), "{logs}");
    assert_eq!(notices(received), vec![(Severity::Error, "Unable to delete".to_string())]);
}

#[test]
fn logging_only_writes_the_log_and_shows_nothing() {
    let (reporter, received) = reporter();

    let logs = capture_logs(|| reporter.log(Severity::Error, "already shown elsewhere"));

    assert!(logs.contains("ERROR") && logs.contains("already shown elsewhere"), "{logs}");
    assert!(notices(received).is_empty());
}

#[tokio::test]
async fn a_clone_reports_from_another_task() {
    let (reporter, mut received) = reporter();
    let clone = reporter.clone();

    tokio::spawn(async move { clone.report(Severity::Error, "from a task") }).await.unwrap();

    let Some(Event::Notice { message, .. }) = received.recv().await else { panic!("no notice arrived") };
    assert_eq!(message, "from a task");
}

#[test]
fn reporting_after_the_ui_is_gone_does_not_panic() {
    let (reporter, received) = reporter();
    drop(received);

    reporter.report(Severity::Error, "nobody is listening");
}

#[test]
fn showing_a_notice_writes_no_log() {
    let (reporter, received) = reporter();

    let logs = capture_logs(|| reporter.show(Severity::Error, "logged elsewhere"));

    assert!(logs.is_empty(), "{logs}");
    assert_eq!(notices(received), vec![(Severity::Error, "logged elsewhere".to_string())]);
}

#[test]
fn a_log_line_names_the_code_that_reported_it() {
    let (reporter, _received) = reporter();

    let logs = capture_logs(|| reporter.report(Severity::Error, "from a test"));

    assert!(logs.contains("report/tests.rs"), "{logs}");
}
