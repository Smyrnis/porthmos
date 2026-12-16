use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use iced::Subscription;
use iced::futures::StreamExt;
use iced::futures::stream::unfold;
use porthmos_core::{Core, CoreHandle, Environment, Event, Paths, UpdateMode, VfsPath, config, from_os_path};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::settings_view::{GuiSettings, StartFolder, interface_from_frontend};
use crate::shortcuts::Shortcuts;
use crate::theme::ThemeSettings;

pub const SHUTDOWN_BOUND: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct EventSource {
    receiver: Arc<Mutex<Option<UnboundedReceiver<Event>>>>,
}

impl EventSource {
    pub fn new(receiver: UnboundedReceiver<Event>) -> Self {
        EventSource { receiver: Arc::new(Mutex::new(Some(receiver))) }
    }

    pub fn take(&self) -> Option<UnboundedReceiver<Event>> {
        self.receiver.lock().unwrap().take()
    }
}

impl Hash for EventSource {
    fn hash<H: Hasher>(&self, state: &mut H) {
        "porthmos-core-events".hash(state);
    }
}

pub struct Started {
    pub core: CoreHandle,
    pub events: EventSource,
    pub warnings: Vec<String>,
    pub theme: ThemeSettings,
    pub config_accent: Option<porthmos_core::theme::Rgb>,
    pub shortcuts: Shortcuts,
    pub settings: GuiSettings,
    pub config_file: PathBuf,
}

pub fn update_mode_on_exit(paths: &Paths, started_with: UpdateMode) -> UpdateMode {
    match config::load(paths) {
        Ok((settings, warnings)) if warnings.is_empty() => settings.update.mode,
        _ => started_with,
    }
}

pub fn local_start(
    start: &StartFolder, remembered: Option<VfsPath>, home: Option<PathBuf>, current: Option<PathBuf>,
) -> VfsPath {
    match start {
        StartFolder::Fixed(path) if std::path::Path::new(path).is_dir() => {
            return from_os_path(std::path::Path::new(path));
        }
        StartFolder::Home if home.is_some() => return from_os_path(&home.unwrap_or_default()),
        _ => {}
    }
    remembered.or_else(|| home.or(current).map(|folder| from_os_path(&folder))).unwrap_or_else(VfsPath::root)
}

pub fn start(env: Environment, paths: Paths) -> Result<Started> {
    paths.migrate_legacy_config();
    let (settings, config_warnings) = config::load(&paths)?;
    porthmos_core::i18n::use_language(settings.language.as_deref());
    let (theme, mut theme_warnings) = ThemeSettings::from_frontend(&settings.frontend);
    let (scheme, scheme_warnings) = porthmos_core::theme::file::load(&paths, theme.accent);
    theme_warnings.extend(scheme_warnings);
    let config_accent = theme.accent;
    let theme = theme.with_scheme(scheme);
    let (shortcuts, key_warnings) = Shortcuts::from_frontend(&settings.frontend);
    let (text_size, row_density, mut interface_warnings) = interface_from_frontend(&settings.frontend);
    let (date_format, date_warning) = crate::settings_view::date_format_from_frontend(&settings.frontend);
    let (start_folder, start_warning) = crate::settings_view::start_folder_from_frontend(&settings.frontend);
    let (terminal_font, code_font, font_warnings) = crate::settings_view::fonts_from_frontend(&settings.frontend);
    porthmos_ui::set_mono_fonts(terminal_font.as_deref(), code_font.as_deref());
    interface_warnings.extend(font_warnings);
    interface_warnings.extend(date_warning);
    interface_warnings.extend(start_warning);
    let gui_settings = GuiSettings {
        accent: config_accent,
        date_format,
        start_folder,
        terminal_font,
        code_font,
        text_size,
        row_density,
        editor: settings.edit.editor.clone(),
        terminal: settings.terminal.command.clone(),
        embedded_terminal: settings.terminal.embedded,
        auto_upload: settings.edit.auto_upload,
        compare_limit_mib: settings.edit.compare_limit_mib,
        update_mode: settings.update.mode,
        search_preview: settings.search.preview,
        search_max_depth: settings.search.max_depth,
        search_max_results: settings.search.max_results,
        reopen: settings.startup.reopen,
        reconnect: settings.connection.reconnect,
        lock: settings.lock,
        refresh: settings.refresh,
        logs: settings.logs,
        theme_base: porthmos_core::theme::file::read_base(&paths.theme_file()),
        language: settings.language.clone(),
        agent_provider: settings.agent.provider.clone(),
        agent_model: settings.agent.model.clone(),
        command_rules: settings.agent.commands.clone(),
        redaction: settings.redaction.clone(),
        policies: settings.agent.policies.clone(),
        providers: settings.providers.clone(),
    };
    let config_file = paths.config_file();
    let mut warnings: Vec<String> = config_warnings.into_iter().map(|warning| warning.0).collect();
    warnings.extend(theme_warnings);
    warnings.extend(key_warnings);
    warnings.extend(interface_warnings);
    let (tunnels, tunnel_warnings) = porthmos_feature_tunnels::TunnelsFeature::load(&paths)?;
    warnings.extend(tunnel_warnings.into_iter().map(|warning| warning.0));
    let (core, receiver) = Core::builder()
        .feature(Box::new(tunnels))
        .paths(paths)
        .environment(env)
        .settings(settings)
        .release_updates(crate::cli::app_identity())
        .start()?;
    Ok(Started {
        core,
        events: EventSource::new(receiver),
        warnings,
        theme,
        config_accent,
        shortcuts,
        settings: gui_settings,
        config_file,
    })
}

pub fn subscription(source: &EventSource) -> Subscription<Event> {
    Subscription::run_with(source.clone(), |source| match source.take() {
        Some(receiver) => {
            unfold(receiver, |mut receiver| async move { receiver.recv().await.map(|event| (event, receiver)) }).boxed()
        }
        None => iced::futures::stream::empty().boxed(),
    })
}

pub async fn bounded<F: Future>(future: F, limit: Duration) -> bool {
    tokio::time::timeout(limit, future).await.is_ok()
}

pub async fn shut_down(core: CoreHandle, limit: Duration) {
    let _ = bounded(async move { core.shutdown().await }, limit).await;
}

#[cfg(test)]
mod tests;
