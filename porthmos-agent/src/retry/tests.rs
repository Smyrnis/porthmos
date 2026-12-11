use std::time::Duration;

use porthmos_provider::{ErrorKind, ProviderError};

use super::*;

fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

#[test]
fn backoff_values() {
    let table = [
        (0, None, seconds(1)),
        (1, None, seconds(2)),
        (2, None, seconds(4)),
        (5, None, seconds(20)),
        (40, None, seconds(20)),
        (u32::MAX, None, seconds(20)),
        (0, Some(seconds(5)), seconds(5)),
        (1, Some(Duration::from_millis(300)), Duration::from_millis(300)),
        (0, Some(seconds(60)), seconds(20)),
        (1, Some(Duration::ZERO), Duration::ZERO),
    ];
    for (attempt, retry_after, expected) in table {
        assert_eq!(backoff(attempt, retry_after), expected, "attempt {attempt}, retry_after {retry_after:?}");
    }
}

#[test]
fn only_rate_limited_and_overloaded_are_retried_and_at_most_twice() {
    let rate_limited = ProviderError::new(ErrorKind::RateLimited { retry_after: Some(seconds(7)) }, Some(429), "");
    let overloaded = ProviderError::new(ErrorKind::Overloaded, Some(529), "");
    assert_eq!(retry_delay(&rate_limited, 0), Some(seconds(7)));
    assert_eq!(retry_delay(&overloaded, 0), Some(seconds(1)));
    assert_eq!(retry_delay(&overloaded, 1), Some(seconds(2)));
    assert_eq!(retry_delay(&overloaded, 2), None);
    assert_eq!(retry_delay(&rate_limited, 2), None);
    for kind in [
        ErrorKind::Auth,
        ErrorKind::InvalidRequest,
        ErrorKind::ContextTooLong,
        ErrorKind::Network,
        ErrorKind::Timeout,
        ErrorKind::Protocol,
        ErrorKind::Cancelled,
        ErrorKind::Blocked,
    ] {
        assert_eq!(retry_delay(&ProviderError::new(kind, None, ""), 0), None, "{kind:?}");
    }
}
