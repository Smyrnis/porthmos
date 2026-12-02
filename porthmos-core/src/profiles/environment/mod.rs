use std::fmt;

use serde::{Deserialize, Deserializer, de::IgnoredAny};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnvironmentTier {
    Dev,
    Staging,
    Prod,
}

impl EnvironmentTier {
    pub fn parse(text: &str) -> Option<EnvironmentTier> {
        match text.trim().to_lowercase().as_str() {
            "dev" | "development" => Some(EnvironmentTier::Dev),
            "staging" | "stage" => Some(EnvironmentTier::Staging),
            "prod" | "production" => Some(EnvironmentTier::Prod),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            EnvironmentTier::Dev => "dev",
            EnvironmentTier::Staging => "staging",
            EnvironmentTier::Prod => "prod",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            EnvironmentTier::Dev => "DEV",
            EnvironmentTier::Staging => "STAGING",
            EnvironmentTier::Prod => "PROD",
        }
    }
}

impl fmt::Display for EnvironmentTier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Text(String),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenFlag {
    Flag(bool),
    Other(IgnoredAny),
}

pub(super) fn lenient_flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(match Option::<WrittenFlag>::deserialize(deserializer)? {
        Some(WrittenFlag::Flag(flag)) => flag,
        Some(WrittenFlag::Other(_)) => true,
        None => false,
    })
}

pub(super) fn is_false(flag: &bool) -> bool {
    !flag
}

pub(super) fn lenient_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(match Option::<Written>::deserialize(deserializer)? {
        Some(Written::Text(text)) => Some(text),
        Some(Written::Other(_)) | None => None,
    })
}

#[cfg(test)]
mod tests;
