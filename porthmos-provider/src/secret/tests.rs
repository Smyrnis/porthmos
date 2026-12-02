use super::*;

fn api_key() -> String {
    ["sk-", "aaaa", "bbbb", "cccc"].concat()
}

#[test]
fn secret_debug_never_shows_the_value() {
    let secret = Secret::new(api_key());
    assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
    for rendered in [format!("{secret:?}"), format!("{secret:#?}")] {
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains("aaaa"));
        assert!(!rendered.contains("bbbb"));
    }
}

#[test]
fn secret_exposes_exactly_what_it_was_given() {
    assert_eq!(Secret::new(api_key()).expose(), api_key());
}

#[test]
fn static_key_debug_never_shows_the_value() {
    let rendered = format!("{:?}", StaticKey::new(Secret::new(api_key())));
    assert!(rendered.contains("<redacted>"));
    assert!(!rendered.contains("aaaa"));
}

#[tokio::test]
async fn static_key_returns_the_secret_once_per_call() {
    let source = StaticKey::new(Secret::new(api_key()));
    let first = source.bearer().await.unwrap();
    let second = source.bearer().await.unwrap();
    assert_eq!(first.expose(), api_key());
    assert_eq!(second.expose(), api_key());
}

#[test]
fn scrub_removes_the_secret_its_bearer_form_and_a_trailing_cut_prefix() {
    let secret = Secret::new(api_key());
    let error = ProviderError::new(
        crate::ErrorKind::Auth,
        Some(401),
        format!("bad {} and Bearer {} then cut {}", api_key(), api_key(), &api_key()[..7]),
    );
    let scrubbed = scrub(error, &secret);
    assert_eq!(scrubbed.message, format!("bad {REDACTED} and Bearer {REDACTED} then cut {REDACTED}"));
    assert_eq!((scrubbed.kind, scrubbed.status), (crate::ErrorKind::Auth, Some(401)));
    assert!(!scrubbed.message.contains("bbbb"));
}

#[test]
fn scrub_keeps_a_trailing_match_shorter_than_four_bytes() {
    let error = ProviderError::new(crate::ErrorKind::Auth, None, "ends with sk-");
    assert_eq!(scrub(error, &Secret::new(api_key())).message, "ends with sk-");
}
