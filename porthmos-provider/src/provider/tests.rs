use super::*;
use crate::{ErrorKind, ScriptedProvider};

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

#[test]
fn ids_round_trip_through_text() {
    for text in ["anthropic", "openai", "chatgpt", "ollama", "lmstudio", "llamacpp", "compatible:gateway"] {
        let id = ProviderId::parse(text).expect(text);
        assert_eq!(id.to_string(), text);
    }
    let gateway = ProviderId::parse("compatible:My_gate-1").expect("a name");
    assert_eq!(gateway.kind(), ProviderKind::Compatible);
    assert_eq!(gateway.name(), Some("My_gate-1"));
    assert_eq!(ProviderId::from(ProviderKind::Ollama).name(), None);
    assert_eq!(ProviderId::from(ProviderKind::Ollama).to_string(), "ollama");
}

#[test]
fn bad_ids_are_refused() {
    let long = format!("compatible:{}", "a".repeat(33));
    let bad = [
        "",
        "Ollama",
        "compatible",
        "compatible:",
        "compatible:a b",
        "compatible:a:b",
        "compatible:a.b",
        "compatible:a@b",
        "ollama:home",
        long.as_str(),
    ];
    for text in bad {
        assert_eq!(ProviderId::parse(text), None, "{text:?}");
    }
    assert!(ProviderId::parse(&format!("compatible:{}", "a".repeat(32))).is_some());
}

#[tokio::test]
async fn model_finds_a_listed_id_and_refuses_an_unlisted_one() {
    let listed = ModelInfo { id: "qwen".to_string(), context: Some(8192), ..ModelInfo::default() };
    let provider = ScriptedProvider::new(ProviderKind::Ollama, Locality::Local, Vec::new())
        .with_models(Ok(vec![ModelInfo { id: "other".to_string(), ..ModelInfo::default() }, listed.clone()]));

    assert_eq!(provider.model("qwen").await, Ok(listed));
    let missing = provider.model("llama").await.expect_err("not listed");
    assert_eq!(missing.kind, ErrorKind::InvalidRequest);
    assert!(missing.message.contains("llama"));
}
