mod agent;
mod cancel;
mod cap;
mod config;
mod event;
mod gate;
mod host;
mod prompt;
mod retry;
#[cfg(any(test, feature = "testing"))]
mod testing;

pub use agent::{Agent, AgentError, RunHandle};
pub use cancel::{CancelHandle, CancelToken};
pub use cap::cap_result;
pub use config::AgentConfig;
pub use event::{AgentEvent, FinishReason, ReleasedText, ToolOutcome};
pub use gate::{AutoRelease, GateDecision, ResultGate, ReviewRequest};
pub use host::{Approval, FailureKind, ToolFailure, ToolHost, ToolText};
pub use prompt::SYSTEM_PROMPT;
#[cfg(any(test, feature = "testing"))]
pub use testing::{FakeToolHost, RecordedCall, RecordedReview, Script, ScriptedGate, ScriptedProvider};
