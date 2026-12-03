use porthmos_agent::AgentConfig;

use super::*;

fn limits(window: u64) -> Option<(u32, u64, usize)> {
    fit_to_context(AgentConfig::default(), window)
        .map(|config| (config.max_output_tokens, config.context_limit, config.tool_result_bytes))
}

#[test]
fn the_limits_are_derived_from_the_context() {
    assert_eq!(limits(8191), None);
    assert_eq!(limits(8192), Some((2048, 6144, 4096)));
    assert_eq!(limits(16_384), Some((4096, 12_288, 8192)));
    assert_eq!(limits(1_000_000), Some((8192, 150_000, 49_152)));
}

#[test]
fn smaller_settings_stay() {
    let config =
        AgentConfig { context_limit: 5000, tool_result_bytes: 100, max_output_tokens: 10, ..AgentConfig::default() };

    let fitted = fit_to_context(config, 16_384).unwrap();

    assert_eq!((fitted.max_output_tokens, fitted.context_limit, fitted.tool_result_bytes), (10, 5000, 100));
}

#[test]
fn the_real_servers_are_built_with_their_endpoint() {
    let endpoint = |runs_here| {
        let address = porthmos_provider::Address::parse("http://localhost:1").unwrap();
        Some(Endpoint { address, runs_here, context_window: 16_384 })
    };
    for kind in [ProviderKind::Ollama, ProviderKind::LmStudio, ProviderKind::LlamaCpp, ProviderKind::Compatible] {
        let local = real_provider(kind, endpoint(true), Secret::new(String::new()), None).unwrap();
        assert_eq!((local.kind(), local.locality()), (kind, Locality::Local));
        let remote = real_provider(kind, endpoint(false), Secret::new(String::new()), None).unwrap();
        assert_eq!(remote.locality(), Locality::Cloud);
        assert!(real_provider(kind, None, Secret::new(String::new()), None).is_err());
    }
}
