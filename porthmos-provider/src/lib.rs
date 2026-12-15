mod anthropic;
mod chat;
mod chatgpt;
mod copilot;
mod endpoint;
mod error;
mod event;
mod http;
mod mapping;
mod message;
mod ollama;
mod openai;
mod provider;
mod secret;
mod server;
mod sse;
#[cfg(any(test, feature = "testing"))]
mod testing;

pub use anthropic::AnthropicProvider;
pub use chat::ChatProvider;
pub use chatgpt::{
    CHATGPT_USAGE_URL, ChatGptAccount, ChatGptEndpoints, PendingSignIn, Registration, RegistrationStore, SignInError,
};
pub use copilot::{
    COPILOT_AUTO_MODEL, CopilotEndpoints, CopilotProvider, CopilotRuntime, CopilotSession, CopilotSessions, DeviceCode,
    SdkRuntime, SdkSettings, SessionSpec, ToolAnswer, begin_device_sign_in, finish_device_sign_in,
};
pub use endpoint::{Address, AddressError, Endpoint, client_for};
pub use error::{ErrorKind, ProviderError};
pub use event::{StopReason, TurnEvent, Usage};
pub use http::{Timeouts, classify, client, error_for_response, events, transport_error};
pub use message::{Block, Message, Role, ToolDef, TurnRequest};
pub use ollama::OllamaProvider;
pub use openai::{CHATGPT_AUTO_MODEL, OpenAiProvider};
pub use provider::{Locality, MAX_SERVER_NAME_CHARS, ModelInfo, Provider, ProviderId, ProviderKind, TurnStream};
pub use secret::{Secret, StaticKey, TokenSource};
pub use sse::{SseEvent, SseParser};
#[cfg(any(test, feature = "testing"))]
pub use testing::{Script, ScriptedProvider};
