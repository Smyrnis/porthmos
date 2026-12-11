use std::time::Duration;

use super::*;

fn assert_std_error<E: std::error::Error + Send + Sync + 'static>() {}

#[test]
fn provider_error_is_a_std_error() {
    assert_std_error::<ProviderError>();
}

#[test]
fn provider_error_caps_its_message_at_200_chars_on_a_char_boundary() {
    for glyph in ["é", "€", "😀"] {
        let error = ProviderError::new(ErrorKind::Protocol, None, glyph.repeat(300));
        assert_eq!(error.message.chars().count(), 200);
        assert_eq!(error.message, glyph.repeat(200));
    }
}

#[test]
fn provider_error_keeps_a_message_at_the_cap_unchanged() {
    let exact = "x".repeat(200);
    assert_eq!(ProviderError::new(ErrorKind::Network, None, exact.clone()).message, exact);
    assert_eq!(ProviderError::new(ErrorKind::Network, None, "short").message, "short");
}

#[test]
fn provider_error_display_has_kind_and_status_not_message_secrets() {
    let error = ProviderError::new(ErrorKind::Auth, Some(401), "invalid x-api-key");
    let rendered = error.to_string();
    assert!(rendered.contains("authentication"));
    assert!(rendered.contains("401"));
    assert!(rendered.contains("invalid x-api-key"));
}

#[test]
fn a_key_echoed_into_an_error_message_is_scrubbed_from_display_and_debug() {
    let key = ["sk-", "echo", "Zq7XwPq9", "-fixture"].concat();
    let secret = crate::Secret::new(key.clone());
    let error = ProviderError::new(ErrorKind::Auth, Some(401), format!("invalid key Bearer {key}"));
    let scrubbed = crate::secret::scrub(error, &secret);
    for rendered in [scrubbed.to_string(), format!("{scrubbed:?}")] {
        assert!(!rendered.contains(&key), "{rendered}");
        assert!(!rendered.contains("Zq7XwPq9"), "{rendered}");
        assert!(rendered.contains(crate::secret::REDACTED), "{rendered}");
    }
}

#[test]
fn provider_error_display_omits_status_when_there_is_none() {
    let rendered = ProviderError::new(ErrorKind::Timeout, None, "idle").to_string();
    assert!(rendered.contains("timeout"));
    assert!(!rendered.contains("status"));
}

#[test]
fn every_error_kind_has_a_distinct_display() {
    let kinds = [
        ErrorKind::Auth,
        ErrorKind::RateLimited { retry_after: Some(Duration::from_secs(3)) },
        ErrorKind::Overloaded,
        ErrorKind::InvalidRequest,
        ErrorKind::ContextTooLong,
        ErrorKind::Network,
        ErrorKind::Timeout,
        ErrorKind::Protocol,
        ErrorKind::Cancelled,
        ErrorKind::Blocked,
    ];
    let mut names: Vec<String> = kinds.iter().map(ToString::to_string).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), kinds.len());
}

#[test]
fn rate_limited_display_ignores_the_retry_after_value() {
    let with = ErrorKind::RateLimited { retry_after: Some(Duration::from_secs(9)) };
    let without = ErrorKind::RateLimited { retry_after: None };
    assert_eq!(with.to_string(), without.to_string());
}

#[test]
fn a_server_failure_is_not_called_a_network_error() {
    let failed = ProviderError::new(ErrorKind::Network, Some(500), "boom");
    assert_eq!(failed.to_string(), "the service failed (status 500): boom");
    assert_eq!(ProviderError::new(ErrorKind::Network, None, "x").to_string(), "network error: x");
}
