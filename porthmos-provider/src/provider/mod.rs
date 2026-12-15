use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::Stream;

use crate::{ErrorKind, ProviderError, TurnEvent, TurnRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize, serde::Serialize)]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    ChatGpt,
    Ollama,
    LmStudio,
    LlamaCpp,
    Compatible,
    Copilot,
}

impl ProviderKind {
    pub fn is_server(self) -> bool {
        matches!(self, Self::Ollama | Self::LmStudio | Self::LlamaCpp | Self::Compatible)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::ChatGpt => "chatgpt",
            Self::Ollama => "ollama",
            Self::LmStudio => "lmstudio",
            Self::LlamaCpp => "llamacpp",
            Self::Compatible => "compatible",
            Self::Copilot => "copilot",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let all = [
            Self::Anthropic,
            Self::OpenAi,
            Self::ChatGpt,
            Self::Ollama,
            Self::LmStudio,
            Self::LlamaCpp,
            Self::Compatible,
            Self::Copilot,
        ];
        all.into_iter().find(|kind| kind.name() == text)
    }
}

pub const MAX_SERVER_NAME_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProviderId {
    kind: ProviderKind,
    name: Option<Arc<str>>,
}

fn is_server_name(name: &str) -> bool {
    (1..=MAX_SERVER_NAME_CHARS).contains(&name.len())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

impl ProviderId {
    pub fn parse(text: &str) -> Option<Self> {
        match text.split_once(':') {
            Some((kind, name)) => (kind == ProviderKind::Compatible.name() && is_server_name(name))
                .then(|| Self { kind: ProviderKind::Compatible, name: Some(name.into()) }),
            None => ProviderKind::parse(text).filter(|kind| *kind != ProviderKind::Compatible).map(Self::from),
        }
    }

    pub fn kind(&self) -> ProviderKind {
        self.kind
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

impl From<ProviderKind> for ProviderId {
    fn from(kind: ProviderKind) -> Self {
        Self { kind, name: None }
    }
}

impl fmt::Display for ProviderId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.kind.name())?;
        match &self.name {
            Some(name) => write!(formatter, ":{name}"),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locality {
    Cloud,
    Local,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub context: Option<u64>,
    pub tools: Option<bool>,
    pub remote: bool,
}

pub type TurnStream = Pin<Box<dyn Stream<Item = Result<TurnEvent, ProviderError>> + Send>>;

#[async_trait]
pub trait Provider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn locality(&self) -> Locality;
    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError>;
    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError>;

    async fn model(&self, id: &str) -> Result<ModelInfo, ProviderError> {
        let listed = self.models().await?.into_iter().find(|model| model.id == id);
        listed.ok_or_else(|| {
            let message = format!("the provider does not list the model {id}");
            ProviderError::new(ErrorKind::InvalidRequest, None, message)
        })
    }
}

#[cfg(test)]
mod tests;
