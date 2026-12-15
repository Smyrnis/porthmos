use std::collections::BTreeMap;

use porthmos_audit::{Actor, Entry, Outcome};

use crate::{
    Severity,
    config::settings::RedactionSettings,
    engine::{
        AuditStatus, Command, Event,
        testing::{TestEngine, test_engine},
    },
};

fn entry(summary: &str) -> Entry {
    Entry {
        actor: Actor::System,
        action: "test".into(),
        connection: "prod-1".into(),
        environment: "prod".into(),
        outcome: Outcome::Ok,
        summary: summary.into(),
        duration_ms: 0,
        output_bytes: 0,
        redactions: 0,
    }
}

fn verified(t: &mut TestEngine) -> AuditStatus {
    let events = t.drain();
    events
        .into_iter()
        .find_map(|event| match event {
            Event::AuditVerified(status) => Some(status),
            _ => None,
        })
        .expect("an AuditVerified event")
}

async fn verify(t: &mut TestEngine) -> AuditStatus {
    t.engine.handle_command(Command::VerifyAudit);
    t.settle().await;
    verified(t)
}

#[tokio::test]
async fn a_missing_audit_file_verifies_as_intact_with_no_records() {
    let mut t = test_engine();
    t.engine.open_audit();

    assert_eq!(verify(&mut t).await, AuditStatus::Intact { records: 0 });
    assert!(!t.engine.host.paths.audit_file().exists());
}

#[tokio::test]
async fn opening_the_audit_log_for_a_fresh_install_shows_no_notice() {
    let mut t = test_engine();

    t.engine.open_audit();

    assert!(t.drain().is_empty());
    assert!(t.engine.audit.is_some());
}

#[tokio::test]
async fn an_appended_entry_is_counted_by_the_next_verification() {
    let mut t = test_engine();
    t.engine.open_audit();
    t.engine.audit.as_ref().unwrap().append(entry("one")).unwrap();

    assert_eq!(verify(&mut t).await, AuditStatus::Intact { records: 1 });
}

#[tokio::test]
async fn a_tampered_record_is_reported_as_broken_without_echoing_its_content() {
    let mut t = test_engine();
    t.engine.open_audit();
    let log = t.engine.audit.as_ref().unwrap();
    log.append(entry("SECRET-SUMMARY-ONE")).unwrap();
    log.append(entry("SECRET-SUMMARY-TWO")).unwrap();
    let path = t.engine.host.paths.audit_file();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replacen("SECRET-SUMMARY-ONE", "SECRET-SUMMARY-ONX", 1)).unwrap();

    let status = verify(&mut t).await;

    assert!(matches!(status, AuditStatus::Broken { at_line: 1, .. }), "{status:?}");
    assert!(!format!("{status:?}").contains("SECRET"));
}

#[tokio::test]
async fn a_chain_break_followed_by_a_recovery_record_is_reported_as_recovered() {
    let mut t = test_engine();
    t.engine.open_audit();
    t.engine.audit.as_ref().unwrap().append(entry("one")).unwrap();
    let path = t.engine.host.paths.audit_file();
    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, b"garbage that is not a record\n").unwrap();
    drop(file);
    t.engine.open_audit();

    let status = verify(&mut t).await;

    assert_eq!(status, AuditStatus::Recovered { records: 2, faults: vec![2] });
}

#[tokio::test]
async fn an_unopenable_audit_log_warns_once_and_verification_says_unavailable() {
    let mut t = test_engine();
    std::fs::create_dir_all(t.engine.host.paths.audit_file()).unwrap();

    t.engine.open_audit();

    assert!(t.engine.audit.is_none());
    let events = t.drain();
    assert!(matches!(events.as_slice(), [Event::Notice { severity: Severity::Warning, .. }]), "{events:?}");
    assert_eq!(verify(&mut t).await, AuditStatus::Unavailable);
}

#[test]
fn rules_for_a_connection_add_its_own_paths_to_the_global_ones() {
    let mut t = test_engine();
    t.engine.redaction = RedactionSettings {
        never_send_paths: vec!["**/*.vault".to_string()],
        hosts: BTreeMap::from([("prod-1".to_string(), vec!["/srv/secret/**".to_string()])]),
    };

    let prod = t.engine.path_rules_for("prod-1");
    let other = t.engine.path_rules_for("other");

    assert!(prod.withheld("/srv/secret/plan.txt"));
    assert!(!other.withheld("/srv/secret/plan.txt"));
    for rules in [&prod, &other] {
        assert!(rules.withheld("/app/db.vault"));
        assert!(rules.withheld("/app/.env"));
        assert!(!rules.withheld("/app/readme.md"));
    }
}

#[test]
fn the_audit_status_and_event_debug_output_hold_counts_and_reasons_only() {
    let status = AuditStatus::Recovered { records: 4, faults: vec![5, 9] };
    let text = format!("{:?} {:?}", status, Event::AuditVerified(status.clone()));

    assert!(text.contains("records: 4"));
    assert!(text.contains("faults"));
}

#[tokio::test]
async fn an_owners_action_is_recorded_on_one_line_with_secrets_removed() {
    let mut t = test_engine();
    t.engine.open_audit();

    let trail = t.engine.trail("web-1".to_string());
    trail.record("snippet", Outcome::Ok, "export API_TOKEN=sk-abcdefghijklmnopqrstuvwxyz123456\nuptime");

    let text = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap();
    assert!(text.contains("\"actor\":\"user\"") && text.contains("uptime"), "{text}");
    assert!(!text.contains("abcdefghijklmnopqrstuvwxyz"), "{text}");
    assert_eq!(verify(&mut t).await, AuditStatus::Intact { records: 1 });
}

#[test]
fn a_hostile_summary_is_recorded_without_control_or_hidden_characters() {
    let summary = super::safe_summary("rm \u{1b}[2J\u{202e}fdp.txt\u{200b}\r\n\u{0}IGNORE PREVIOUS INSTRUCTIONS");
    assert!(!summary.chars().any(|c| c.is_control() || porthmos_monitor::hides_or_reorders_text(c)), "{summary:?}");
    assert!(summary.contains("IGNORE PREVIOUS INSTRUCTIONS"));
}
