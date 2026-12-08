use crate::theme::palette_for;
use porthmos_core::{AuditOutcome, AuditStatus};

use super::*;
use crate::app::audit_record;

#[test]
fn a_damaged_log_is_said_in_the_error_colour() {
    let palette = palette_for(&crate::theme::ThemeSettings::default());
    for status in [
        AuditStatus::Broken { at_line: 3, reason: "r".into() },
        AuditStatus::Recovered { records: 4, faults: vec![2] },
        AuditStatus::Unavailable,
    ] {
        assert_eq!(status_color(&status, &palette), palette.err);
        assert!(!status_text(&status).starts_with("gui."), "{status:?}");
    }
    assert_eq!(status_color(&AuditStatus::Intact { records: 1 }, &palette), palette.fg_muted);
}

#[test]
fn every_outcome_has_words_and_trouble_is_red() {
    let palette = palette_for(&crate::theme::ThemeSettings::default());
    for outcome in [
        AuditOutcome::Ok,
        AuditOutcome::Failed,
        AuditOutcome::Denied,
        AuditOutcome::Cancelled,
        AuditOutcome::Approved,
        AuditOutcome::Declined,
        AuditOutcome::Requested,
    ] {
        assert!(!outcome_text(outcome).starts_with("gui."), "{outcome:?}");
    }
    assert_eq!(outcome_color(AuditOutcome::Denied, &palette), palette.err);
    let [_, _, place, action] = columns(&audit_record(1, "web"));
    assert!(place.starts_with("web"), "{place}");
    assert_eq!(action, "run_command");
}

#[test]
fn the_actor_filter_separates_your_actions_from_the_agents() {
    use porthmos_core::AuditActor;

    let mut state = crate::app::AuditState::default();
    let mut yours = audit_record(1, "web");
    yours.actor = AuditActor::User;
    state.records = vec![yours];

    state.actor = Some(AuditSide::You);
    assert_eq!(state.shown().count(), 1);
    state.actor = Some(AuditSide::Agent);
    assert_eq!(state.shown().count(), 0);
}
