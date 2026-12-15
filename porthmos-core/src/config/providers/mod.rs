use std::collections::BTreeMap;

use porthmos_provider::{Address, AddressError, Endpoint, Locality, ProviderId, ProviderKind};

use crate::i18n;

pub const DEFAULT_CONTEXT_WINDOW: u64 = 16_384;
pub const MIN_CONTEXT_WINDOW: u64 = 8192;
pub const MAX_CONTEXT_WINDOW: u64 = 10_000_000;

const LOCAL: [ProviderKind; 3] = [ProviderKind::Ollama, ProviderKind::LmStudio, ProviderKind::LlamaCpp];

pub fn default_address(kind: ProviderKind) -> Option<&'static str> {
    match kind {
        ProviderKind::Ollama => Some("http://localhost:11434"),
        ProviderKind::LmStudio => Some("http://localhost:1234"),
        ProviderKind::LlamaCpp => Some("http://localhost:8080"),
        ProviderKind::Anthropic
        | ProviderKind::OpenAi
        | ProviderKind::ChatGpt
        | ProviderKind::Compatible
        | ProviderKind::Copilot => None,
    }
}

pub fn address_problem(text: &str) -> Option<String> {
    let key = match Address::parse(text).err()? {
        AddressError::Invalid => "config.address_invalid",
        AddressError::Scheme => "config.address_scheme",
        AddressError::PlainHttp => "config.address_plain_http",
        AddressError::Credentials => "config.address_credentials",
        AddressError::QueryOrFragment => "config.address_query",
    };
    Some(i18n::text(key))
}

pub fn is_this_computer(text: &str) -> bool {
    Address::parse(text).is_ok_and(|address| address.is_this_computer())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointSettings {
    pub address: String,
    pub runs_here: bool,
    pub context_window: u64,
}

impl EndpointSettings {
    pub fn endpoint(&self) -> Option<Endpoint> {
        let address = Address::parse(&self.address).ok()?;
        Some(Endpoint { address, runs_here: self.runs_here, context_window: self.context_window })
    }

    fn local_default(kind: ProviderKind) -> Option<Self> {
        let address = default_address(kind)?.to_string();
        Some(Self { address, runs_here: false, context_window: DEFAULT_CONTEXT_WINDOW })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderSettings(BTreeMap<ProviderId, EndpointSettings>);

impl ProviderSettings {
    pub fn get(&self, provider: &ProviderId) -> Option<EndpointSettings> {
        self.0.get(provider).cloned().or_else(|| EndpointSettings::local_default(provider.kind()))
    }

    pub fn endpoint(&self, provider: &ProviderId) -> Option<Endpoint> {
        self.get(provider)?.endpoint()
    }

    pub fn runs_locally(&self, provider: &ProviderId) -> bool {
        self.endpoint(provider).is_some_and(|endpoint| endpoint.locality() == Locality::Local)
    }

    pub fn set(&mut self, provider: ProviderId, settings: EndpointSettings) {
        if provider.kind().is_server() {
            self.0.insert(provider, settings);
        }
    }

    pub fn remove(&mut self, provider: &ProviderId) {
        self.0.remove(provider);
    }

    pub fn ids(&self) -> Vec<ProviderId> {
        let added = self.0.keys().filter(|provider| provider.kind() == ProviderKind::Compatible).cloned();
        LOCAL.into_iter().map(ProviderId::from).chain(added).collect()
    }
}

fn warn(warnings: &mut Vec<String>, key: &str, name: &str) {
    warnings.push(i18n::text_with(key, &[("name", name)]));
}

fn context_window(name: &str, value: Option<&toml::Value>, warnings: &mut Vec<String>) -> u64 {
    match value {
        None => DEFAULT_CONTEXT_WINDOW,
        Some(value) => value
            .as_integer()
            .and_then(|count| u64::try_from(count).ok())
            .filter(|count| (1..=MAX_CONTEXT_WINDOW).contains(count))
            .unwrap_or_else(|| {
                warn(warnings, "config.provider_bad_context", name);
                DEFAULT_CONTEXT_WINDOW
            }),
    }
}

fn runs_here(name: &str, value: Option<&toml::Value>, warnings: &mut Vec<String>) -> bool {
    match value {
        None => false,
        Some(value) => value.as_bool().unwrap_or_else(|| {
            warn(warnings, "config.provider_bad_flag", name);
            false
        }),
    }
}

fn entry(provider: &ProviderId, value: &toml::Value, warnings: &mut Vec<String>) -> Option<EndpointSettings> {
    let name = provider.to_string().replace(':', ".");
    let Some(table) = value.as_table() else {
        warn(warnings, "config.provider_not_a_table", &name);
        return None;
    };
    let context_window = context_window(&name, table.get("context_window"), warnings);
    let runs_here = runs_here(&name, table.get("runs_here"), warnings);
    let default = default_address(provider.kind());
    let written = match table.get("address") {
        None => default.map(str::to_string),
        Some(value) => value.as_str().map(|text| text.trim().to_string()),
    };
    match written.filter(|address| Address::parse(address).is_ok()) {
        Some(address) => Some(EndpointSettings { address, runs_here, context_window }),
        None => match default {
            Some(address) => {
                warn(warnings, "config.provider_bad_address", &name);
                Some(EndpointSettings { address: address.to_string(), runs_here: false, context_window })
            }
            None => {
                warn(warnings, "config.provider_no_address", &name);
                None
            }
        },
    }
}

pub(crate) fn providers_from_file(file: Option<toml::Value>, warnings: &mut Vec<String>) -> ProviderSettings {
    let mut settings = ProviderSettings::default();
    let Some(file) = file else {
        return settings;
    };
    let Some(table) = file.as_table() else {
        warnings.push(i18n::text("config.providers_not_a_table"));
        return settings;
    };
    let mut entries = Vec::new();
    for (name, value) in table {
        match value.as_table() {
            Some(servers) if name == ProviderKind::Compatible.name() => {
                entries.extend(servers.iter().map(|(server, value)| (format!("{name}:{server}"), value)));
            }
            _ => entries.push((name.clone(), value)),
        }
    }
    for (name, value) in entries {
        let Some(provider) = ProviderId::parse(&name).filter(|provider| provider.kind().is_server()) else {
            warn(warnings, "config.provider_unknown", &name.replace(':', "."));
            continue;
        };
        if let Some(endpoint) = entry(&provider, value, warnings) {
            settings.set(provider, endpoint);
        }
    }
    settings
}

#[cfg(test)]
mod tests;
