use std::time::Duration;

use super::*;

#[test]
fn agent_config_defaults_match_the_spec() {
    let config = AgentConfig::default();
    assert_eq!(config.model, "");
    assert_eq!(config.max_turns, 20);
    assert_eq!(config.context_limit, 150_000);
    assert_eq!(config.output_budget, 50_000);
    assert_eq!(config.run_timeout, Duration::from_secs(600));
    assert_eq!(config.tool_result_bytes, 48 * 1024);
    assert_eq!(config.max_output_tokens, 8192);
    assert_eq!(config.parallel_tools, 4);
}
