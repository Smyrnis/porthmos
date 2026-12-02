use super::*;

#[test]
fn provider_kind_names_round_trip() {
    for kind in [ProviderKind::Anthropic, ProviderKind::OpenAi] {
        assert_eq!(ProviderKind::parse(kind.name()), Some(kind));
    }
    assert_eq!(ProviderKind::Anthropic.name(), "anthropic");
    assert_eq!(ProviderKind::OpenAi.name(), "openai");
}

#[test]
fn provider_kind_parse_rejects_unknown_and_differently_cased_names() {
    for text in ["", "Anthropic", "OPENAI", "claude", " openai"] {
        assert_eq!(ProviderKind::parse(text), None, "{text:?}");
    }
}
