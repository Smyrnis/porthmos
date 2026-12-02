mod anthropic;
mod error;
mod event;
mod http;
mod mapping;
mod message;
mod openai;
mod provider;
mod secret;
mod sse;
#[cfg(any(test, feature = "testing"))]
mod testing;

pub use anthropic::AnthropicProvider;
pub use error::{ErrorKind, ProviderError};
pub use event::{StopReason, TurnEvent, Usage};
pub use http::{Timeouts, classify, client, error_for_response, events, transport_error};
pub use message::{Block, Message, Role, ToolDef, TurnRequest};
pub use openai::OpenAiProvider;
pub use provider::{Locality, ModelInfo, Provider, ProviderKind, TurnStream};
pub use secret::{Secret, StaticKey, TokenSource};
pub use sse::{SseEvent, SseParser};
#[cfg(any(test, feature = "testing"))]
pub use testing::{Script, ScriptedProvider};
