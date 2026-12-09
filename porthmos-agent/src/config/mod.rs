use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentConfig {
    pub model: String,
    /// Facts about this chat (which server, today's date), added to the system prompt.
    pub context: String,
    pub max_turns: u32,
    pub context_limit: u64,
    pub output_budget: u64,
    pub run_timeout: Duration,
    pub tool_result_bytes: usize,
    pub max_output_tokens: u32,
    pub parallel_tools: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            model: String::new(),
            context: String::new(),
            max_turns: 20,
            context_limit: 150_000,
            output_budget: 50_000,
            run_timeout: Duration::from_secs(10 * 60),
            tool_result_bytes: 48 * 1024,
            max_output_tokens: 8192,
            parallel_tools: 4,
        }
    }
}

#[cfg(test)]
mod tests;
