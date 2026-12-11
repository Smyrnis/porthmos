use chrono::{DateTime, TimeZone, Utc};

use super::*;

fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()
}

fn entry() -> Entry {
    Entry {
        actor: Actor::User,
        action: "list_services".into(),
        connection: "prod-web-1".into(),
        environment: "prod".into(),
        outcome: Outcome::Ok,
        summary: "listed 4 services".into(),
        duration_ms: 120,
        output_bytes: 2048,
        redactions: 1,
    }
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

#[test]
fn a_sealed_record_chains_to_its_predecessor() {
    let first = seal(entry(), 0, at(), GENESIS).unwrap();
    let second = seal(entry(), 1, at(), &first.hash).unwrap();
    assert_eq!(first.prev, GENESIS);
    assert_eq!(second.prev, first.hash);
    assert!(is_hash(&first.hash));
    assert!(is_hash(&second.hash));
    assert_ne!(first.hash, second.hash);
}

#[test]
fn the_genesis_hash_is_sixty_four_zeros() {
    assert_eq!(GENESIS, "0".repeat(64));
}

#[test]
fn the_hash_matches_a_golden_vector() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap();
    let expected = concat!(
        r#"{"v":1,"seq":0,"time":"2026-01-02T03:04:05Z","actor":"user","action":"list_services","#,
        r#""connection":"prod-web-1","environment":"prod","outcome":"ok","summary":"listed 4 services","#,
        r#""duration_ms":120,"output_bytes":2048,"redactions":1,"#,
        r#""prev":"0000000000000000000000000000000000000000000000000000000000000000","#,
        r#""hash":"3dbce522b818af14bfd600ec290f144d05bd1c5836f367b9b48c361f44f29251"}"#,
    );
    assert_eq!(line, expected);
    assert_eq!(record_hash(&record), "3dbce522b818af14bfd600ec290f144d05bd1c5836f367b9b48c361f44f29251");
}

#[test]
fn changing_any_field_changes_the_hash() {
    let base = seal(entry(), 0, at(), GENESIS).unwrap();
    let mut other = base.clone();
    other.summary.push('x');
    assert_ne!(record_hash(&other), base.hash);
    let mut other = base.clone();
    other.seq = 9;
    assert_ne!(record_hash(&other), base.hash);
    let mut other = base.clone();
    other.outcome = Outcome::Denied;
    assert_ne!(record_hash(&other), base.hash);
}

#[test]
fn a_summary_over_the_limit_or_with_a_control_character_is_refused() {
    let with = |summary: &str| seal(Entry { summary: summary.into(), ..entry() }, 0, at(), GENESIS);
    assert_eq!(with(&"a".repeat(501)).unwrap_err(), EntryError::SummaryTooLong);
    assert_eq!(with("a\nb").unwrap_err(), EntryError::SummaryHasControlCharacter);
    assert_eq!(with("a\0b").unwrap_err(), EntryError::SummaryHasControlCharacter);
    assert_eq!(with("a\u{1b}[31m").unwrap_err(), EntryError::SummaryHasControlCharacter);
    assert!(with(&"a".repeat(500)).is_ok());
    assert!(with("σφάλμα").is_ok());
    assert!(with(&"σ".repeat(500)).is_ok());
}

#[test]
fn actors_serialise_as_text_and_read_back() {
    for (actor, text) in
        [(Actor::User, "user"), (Actor::System, "system"), (Actor::Agent("diagnostics".into()), "agent:diagnostics")]
    {
        let record = seal(Entry { actor: actor.clone(), ..entry() }, 0, at(), GENESIS).unwrap();
        let line = serde_json::to_string(&record).unwrap();
        assert!(line.contains(&format!(r#""actor":"{text}""#)));
        let back: Record = serde_json::from_str(&line).unwrap();
        assert_eq!(back.actor, actor);
    }
}

#[test]
fn an_unknown_actor_text_is_refused() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap().replace(r#""actor":"user""#, r#""actor":"robot""#);
    assert!(serde_json::from_str::<Record>(&line).is_err());
}

#[test]
fn outcomes_serialise_in_lower_case() {
    let cases = [
        (Outcome::Ok, "ok"),
        (Outcome::Failed, "failed"),
        (Outcome::Denied, "denied"),
        (Outcome::Cancelled, "cancelled"),
        (Outcome::Approved, "approved"),
        (Outcome::Declined, "declined"),
    ];
    for (outcome, text) in cases {
        assert_eq!(serde_json::to_string(&outcome).unwrap(), format!("\"{text}\""));
    }
}

#[test]
fn a_record_with_an_extra_field_is_refused() {
    let record = seal(entry(), 0, at(), GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap().replacen("{", r#"{"extra":1,"#, 1);
    assert!(serde_json::from_str::<Record>(&line).is_err());
}

#[test]
fn the_time_keeps_whole_seconds_only() {
    let with_nanos = at() + chrono::Duration::nanoseconds(123_456_789);
    let record = seal(entry(), 0, with_nanos, GENESIS).unwrap();
    let line = serde_json::to_string(&record).unwrap();
    assert!(line.contains(r#""time":"2026-01-02T03:04:05Z""#));
}

#[test]
fn requested_outcome_round_trips_as_lowercase_text() {
    let record = seal(Entry { outcome: Outcome::Requested, ..entry() }, 0, at(), GENESIS).unwrap();
    let line = record.to_line();
    assert!(line.contains(r#""outcome":"requested""#));
    assert_eq!(crate::verify::read_record(line.as_bytes()).unwrap(), record);
}

#[test]
fn requested_record_hash_matches_golden_vector() {
    let record = seal(Entry { outcome: Outcome::Requested, ..entry() }, 0, at(), GENESIS).unwrap();
    assert_eq!(record.hash, "f5b9ef433de0e11714dd379a43ea8f1d345d70106d441462e34111d4f8a1b2c7");
}
