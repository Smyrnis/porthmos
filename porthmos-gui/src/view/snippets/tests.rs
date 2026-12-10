use std::time::Duration;

use porthmos_core::SnippetResult;
use porthmos_core::theme::ColorScheme;

use super::{elapsed_text, first_line, phase_color, phase_glyph, summary_text};
use crate::snippets_view::{RunPhase, RunSummary};
use crate::theme::palette_for;

fn result(status: Option<u32>) -> SnippetResult {
    SnippetResult {
        status,
        stdout: String::new(),
        stderr: String::new(),
        stdout_hidden: 0,
        stderr_hidden: 0,
        elapsed: Duration::from_millis(1500),
    }
}

#[test]
fn a_multi_line_command_shows_its_first_line_and_a_mark() {
    assert_eq!(first_line("df -h"), "df -h");
    assert_eq!(first_line("echo a\necho b"), "echo a\u{2026}");
    assert_eq!(first_line(""), "");
}

#[test]
fn every_phase_has_a_glyph_so_colour_never_carries_the_meaning_alone() {
    assert_eq!(phase_glyph(&RunPhase::Done(result(Some(0)))), "\u{25cf}");
    assert_eq!(phase_glyph(&RunPhase::Done(result(Some(2)))), "!");
    assert_eq!(phase_glyph(&RunPhase::Done(result(None))), "!");
    assert_eq!(phase_glyph(&RunPhase::TimedOut), "!");
    assert_eq!(phase_glyph(&RunPhase::Waiting), "\u{25cc}");
    assert_eq!(phase_glyph(&RunPhase::Running), phase_glyph(&RunPhase::Connecting));
}

#[test]
fn failures_use_the_error_role_and_success_the_ok_role_in_every_scheme() {
    for scheme in [ColorScheme::dark(), ColorScheme::light(), ColorScheme::high_contrast()] {
        let palette = palette_for(&crate::theme::ThemeSettings::default().with_scheme(scheme));
        assert_eq!(phase_color(&RunPhase::Done(result(Some(0))), &palette), palette.ok);
        assert_eq!(phase_color(&RunPhase::Done(result(Some(1))), &palette), palette.err);
        assert_eq!(phase_color(&RunPhase::TimedOut, &palette), palette.err);
        assert_eq!(phase_color(&RunPhase::Cancelled, &palette), palette.fg_dim);
    }
}

#[test]
fn the_summary_names_only_the_counts_that_are_not_zero() {
    let summary = RunSummary { ok: 3, failed: 0, skipped: 1, running: 0 };

    assert_eq!(summary_text(&summary), "3 ok, 1 skipped");
    assert_eq!(summary_text(&RunSummary { ok: 0, failed: 0, skipped: 0, running: 0 }), "");
}

#[test]
fn elapsed_time_has_one_decimal() {
    assert_eq!(elapsed_text(&result(Some(0))), "1.5 s");
}
