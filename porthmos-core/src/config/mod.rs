pub mod bookmarks;
pub mod file_edit;
mod providers;
pub mod settings;
pub mod snippets;
pub mod tunnels;

use std::{fs, path::Path};

use anyhow::Result;
pub(crate) use providers::providers_from_file;
pub use providers::{
    DEFAULT_CONTEXT_WINDOW, EndpointSettings, MAX_CONTEXT_WINDOW, MIN_CONTEXT_WINDOW, ProviderSettings,
    address_problem, default_address, is_this_computer,
};
pub use settings::{
    AgentSettings, ConnectionSettings, LogsSettings, RedactionSettings, RefreshSetting, RefreshSettings, RefreshTab,
    ReopenMode, SearchSettings, Settings, StartupSettings, UpdateMode, UpdateSettings, default_agent_model,
};

use crate::Paths;

pub struct StartupWarning(pub String);

pub fn load(paths: &Paths) -> Result<(Settings, Vec<StartupWarning>)> {
    load_from(&paths.config_file())
}

fn load_from(path: &Path) -> Result<(Settings, Vec<StartupWarning>)> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Settings::default(), Vec::new()));
        }
        Err(err) => return Err(err.into()),
    };

    let file: settings::SettingsFile = match toml::from_str(&contents) {
        Ok(file) => file,
        Err(err) => {
            return Ok((
                Settings::default(),
                vec![StartupWarning(format!(
                    "failed to parse config.toml: {}",
                    crate::persist::toml_problem(&contents, &err)
                ))],
            ));
        }
    };

    let (settings, warnings) = settings::settings_from_file(file);
    Ok((settings, warnings.into_iter().map(StartupWarning).collect()))
}

#[cfg(test)]
mod tests;
