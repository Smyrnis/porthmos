use porthmos_core::{AuditOutcome, AuditStatus};

use super::*;
use crate::app::audit_record;

#[test]
fn a_damaged_log_is_said_in_the_error_colour() {
    let palette = Palette::new(&crate::theme::ThemeSettings::default());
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
    let palette = Palette::new(&crate::theme::ThemeSettings::default());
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
    assert!(head_text(&audit_record(1, "web")).ends_with("web \u{b7} run_command"));
}
