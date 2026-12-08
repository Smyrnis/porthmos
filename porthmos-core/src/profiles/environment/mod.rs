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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerColor {
    Pink,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ServerColor {
    pub const ALL: [Self; 6] = [Self::Pink, Self::Orange, Self::Yellow, Self::Green, Self::Blue, Self::Purple];

    pub fn parse(text: &str) -> Option<ServerColor> {
        let text = text.trim().to_lowercase();
        if text == "red" {
            return Some(Self::Pink);
        }
        Self::ALL.into_iter().find(|color| color.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ServerColor::Pink => "pink",
            ServerColor::Orange => "orange",
            ServerColor::Yellow => "yellow",
            ServerColor::Green => "green",
            ServerColor::Blue => "blue",
            ServerColor::Purple => "purple",
        }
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
