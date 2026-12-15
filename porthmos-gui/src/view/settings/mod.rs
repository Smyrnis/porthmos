use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, space, text_input, tooltip};
use iced::{Alignment, Element, Length};
use porthmos_core::RefreshTab;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::theme::{ACCENT_CHOICES, Rgb};
use porthmos_ui::SANS;
use porthmos_ui::card::{card, heading};
use porthmos_ui::form_row::form_row;

use super::button::{Look, hinted, nav_item, text_button};
use super::spacing::{LG, MD, SM, XS};
use super::{hairline_across, label, page_title};
use crate::app::{App, Message};
use crate::refresh;
use crate::settings_view::{
    AgentPage, DateFormat, FontRole, LogsField, RowDensity, SettingsCategory, SettingsMessage, SettingsSection,
    SettingsState, StartFolder, logs_bounds, setting_matches,
};
use crate::shortcuts::{Action, Platform, Shortcuts};
use crate::theme::Palette;
use crate::theme::color_of;

mod agent;
pub use agent::warned_model_label;

#[cfg(test)]
pub use agent::copilot_state_text;
pub use agent::{ChatGptState, CopilotState, KeyState};

const TEXT_FIELD_WIDTH: f32 = 280.0;
const SWATCH: f32 = 22.0;
const SHORTCUT_ROW_MIN_WIDTH: f32 = 560.0;
const UNBOUND: &str = "\u{2014}";
fn capture_hint() -> String {
    tr("Press the new shortcut, Esc to cancel")
}
fn editor_placeholder() -> String {
    tr("Editor command, for example: code --wait")
}
fn terminal_placeholder() -> String {
    tr("Terminal command, for example: kitty")
}
fn terminal_help() -> String {
    tr(
        "Used by Open terminal here. Leave empty to use $TERMINAL or a terminal found on this system. Put {command} where the command to run belongs if the program needs it elsewhere.",
    )
}
fn theme_help() -> String {
    tr("Colours you set in theme.toml are kept and applied on top of the theme you pick.")
}
const COMPARE_LIMIT_PLACEHOLDER: &str = "1";
fn compare_limit_label() -> String {
    tr("Largest file to compare, in MiB (1 to 64)")
}
fn compare_limit_help() -> String {
    tr("When an edited file changed on the server, Show differences compares files up to this size.")
}
const REFRESH_PLACEHOLDER: &str = "10";
pub fn refresh_unit_label() -> String {
    tr("seconds")
}
fn refresh_help() -> String {
    tr("Seconds between refreshes (2 to 300).")
}
const COMPARE_LIMIT_FIELD_WIDTH: f32 = 80.0;
const LOGS_FIELD_WIDTH: f32 = 96.0;
const LOGS_MAX_PLACEHOLDER: &str = "20000";
const LOGS_INITIAL_PLACEHOLDER: &str = "500";
const SEARCH_DEPTH_PLACEHOLDER: &str = "16";
const SEARCH_RESULTS_PLACEHOLDER: &str = "1000";
fn search_depth_label() -> String {
    tr("Deepest folder level to search (1 to 64)")
}
fn search_results_label() -> String {
    tr("Most results to show (10 to 10000)")
}
fn search_limits_help() -> String {
    tr(
        "A search stops at these limits and says the results were cut short. Folders such as .git and node_modules are searched too.",
    )
}
fn editor_help() -> String {
    tr("Leave empty to use $VISUAL, $EDITOR or the system default.")
}

pub fn reset_enabled(shortcuts: &Shortcuts, action: Action) -> bool {
    shortcuts.is_modified(action)
}

pub fn stacks_shortcut_buttons(workspace_width: f32) -> bool {
    workspace_width < SHORTCUT_ROW_MIN_WIDTH
}

pub fn shortcut_text(shortcuts: &Shortcuts, action: Action, platform: Platform) -> String {
    let labels: Vec<String> = shortcuts.chords_for(action).iter().map(|chord| chord.label_on(platform)).collect();
    if labels.is_empty() { UNBOUND.to_string() } else { labels.join(", ") }
}

struct Item<'a> {
    label: String,
    help: Option<String>,
    control: Element<'a, Message>,
}

struct Group<'a> {
    title: String,
    items: Vec<Item<'a>>,
    note: Option<String>,
}

fn item<'a>(label: String, help: Option<String>, control: impl Into<Element<'a, Message>>) -> Item<'a> {
    Item { label, help, control: control.into() }
}

fn group<'a>(title: String, items: Vec<Item<'a>>) -> Group<'a> {
    Group { title, items, note: None }
}

fn restart_note() -> Option<String> {
    Some(tr("Takes effect the next time Porthmos starts."))
}

// Two options sit side by side as buttons; more than that go into a drop down.
const MAX_BUTTON_CHOICES: usize = 2;
const TEXT_SIZE_FIELD_WIDTH: f32 = 72.0;
const DROPDOWN_WIDTH: f32 = 200.0;

#[derive(Clone)]
struct Pick<T> {
    value: T,
    title: String,
}

impl<T> PartialEq for Pick<T> {
    fn eq(&self, other: &Self) -> bool {
        self.title == other.title
    }
}

impl<T> std::fmt::Display for Pick<T> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.title)
    }
}

fn choices<'a, T: PartialEq + Clone + 'a>(
    options: impl IntoIterator<Item = (T, String)>, current: &T, chosen: fn(T) -> Message, palette: &Palette,
) -> Element<'a, Message> {
    let options: Vec<(T, String)> = options.into_iter().collect();
    if options.len() > MAX_BUTTON_CHOICES {
        let picks: Vec<Pick<T>> = options.into_iter().map(|(value, title)| Pick { value, title }).collect();
        let selected = picks.iter().find(|pick| pick.value == *current).cloned();
        return pick_list(picks, selected, move |pick: Pick<T>| chosen(pick.value))
            .text_size(porthmos_ui::text::BODY)
            .font(SANS)
            .padding([XS, SM])
            .style(crate::view::dropdown::style(palette))
            .menu_style(crate::view::dropdown::menu_style(palette))
            .width(Length::Fixed(DROPDOWN_WIDTH))
            .into();
    }
    let mut line = row![].spacing(XS);
    for (value, title) in options {
        let look = if value == *current { Look::Chosen } else { Look::Normal };
        line = line.push(text_button(&title, Some(chosen(value)), look, palette));
    }
    line.into()
}

fn toggle<'a>(on: bool, chosen: impl Fn(bool) -> Message + 'a, palette: &Palette) -> Element<'a, Message> {
    checkbox(on).on_toggle(chosen).style(crate::view::checkbox::style(palette)).into()
}

fn field<'a>(
    placeholder: &str, value: &str, width: f32, typed: impl Fn(String) -> Message + 'a, applied: Message,
    palette: &Palette,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .style(crate::view::input::style(palette))
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fixed(width))
        .on_input(typed)
        .on_submit(applied)
}

fn language_group<'a>(app: &'a App) -> Group<'a> {
    let control =
        choices(App::language_choices(), &app.gui_settings().language, Message::SettingsLanguageChosen, app.palette());
    let help = tr("Applies at once. Automatic follows the language of the system.");
    group(tr("Language"), vec![item(tr("Language of the interface"), Some(help), control)])
}

fn startup_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let control =
        choices(App::reopen_choices(), &app.gui_settings().reopen, Message::SettingsReopenChosen, app.palette());
    let help = tr("Only saved connections are remembered, and only while this is on.");
    let palette = app.palette();
    let start = choices(
        [(StartFolder::Last, tr("Last folder")), (StartFolder::Home, tr("Home folder"))],
        &app.gui_settings().start_folder,
        Message::SettingsStartChosen,
        palette,
    );
    let fixed = field(
        &tr("A folder to start in"),
        &state.start_folder_text,
        TEXT_FIELD_WIDTH,
        Message::SettingsStartTyped,
        Message::SettingsStartApplied,
        palette,
    );
    group(
        tr("Startup"),
        vec![
            item(tr("Reopen connections open when you last quit"), Some(help), control),
            item(tr("Start in"), Some(tr("The local folder shown when Porthmos starts.")), start),
            item(tr("Fixed start folder"), Some(tr("Overrides the choice above. Leave empty to use it.")), fixed),
        ],
    )
}

fn updates_group<'a>(app: &'a App) -> Group<'a> {
    let palette = app.palette();
    let control = choices(
        App::update_mode_choices(),
        &app.gui_settings().update_mode,
        Message::SettingsUpdateModeChosen,
        palette,
    );
    let check = Message::ActionRequested(Action::CheckForUpdates);
    let now = text_button(&tr("Check now"), Some(check), Look::Normal, palette);
    let mut shown = group(
        tr("Updates"),
        vec![
            item(tr("Check for new versions"), None, control),
            item(tr("Current version"), Some(env!("CARGO_PKG_VERSION").to_string()), now),
        ],
    );
    shown.note = restart_note();
    shown
}

fn refresh_label(tab: RefreshTab) -> String {
    match tab {
        RefreshTab::Health => tr("Refresh Health automatically"),
        RefreshTab::Services => tr("Refresh Services automatically"),
        RefreshTab::Ports => tr("Refresh Ports automatically"),
    }
}

pub fn refresh_field_enabled(app: &App, tab: RefreshTab) -> bool {
    refresh::setting(&app.gui_settings().refresh, tab).auto
}

fn refresh_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let palette = app.palette();
    let items = refresh::ALL.into_iter().map(|tab| {
        let enabled = refresh_field_enabled(app, tab);
        let mut seconds = text_input(REFRESH_PLACEHOLDER, &state.refresh_text[refresh::index(tab)])
            .style(crate::view::input::style(palette))
            .size(porthmos_ui::text::BODY)
            .width(Length::Fixed(COMPARE_LIMIT_FIELD_WIDTH))
            .font(SANS);
        if enabled {
            seconds = seconds
                .on_input(move |text| Message::SettingsRefreshTyped(tab, text))
                .on_submit(Message::SettingsRefreshApplied(tab));
        }
        let control = row![
            toggle(enabled, move |on| Message::SettingsRefreshToggled(tab, on), palette),
            seconds,
            label(refresh_unit_label(), palette.fg_dim),
        ]
        .spacing(SM)
        .align_y(Alignment::Center);
        item(refresh_label(tab), None, control)
    });
    let mut shown = group(tr("Automatic refresh"), items.collect());
    shown.note = Some(refresh_help());
    shown
}

pub fn logs_field_label(field: LogsField) -> String {
    let (min, max) = logs_bounds(field);
    let key = match field {
        LogsField::MaxLines => "gui.settings.logs_max_label",
        LogsField::InitialLines => "gui.settings.logs_initial_label",
    };
    i18n::text_with(key, &[("min", &min.to_string()), ("max", &max.to_string())])
}

fn logs_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let palette = app.palette();
    let items = [
        (LogsField::MaxLines, &state.logs_max_text, LOGS_MAX_PLACEHOLDER),
        (LogsField::InitialLines, &state.logs_initial_text, LOGS_INITIAL_PLACEHOLDER),
    ]
    .map(|(which, shown, placeholder)| {
        let control = field(
            placeholder,
            shown,
            LOGS_FIELD_WIDTH,
            move |text| Message::SettingsLogsTyped(which, text),
            Message::SettingsLogsApplied(which),
            palette,
        );
        item(logs_field_label(which), None, control)
    });
    group(tr("Logs"), items.into())
}

fn accent_names() -> [String; 6] {
    [tr("Blue"), tr("Teal"), tr("Green"), tr("Orange"), tr("Red"), tr("Grey")]
}

fn swatch<'a>(color: Rgb, name: String, chosen: bool, palette: &Palette) -> Element<'a, Message> {
    let edge = if chosen { palette.fg_bright } else { palette.line_strong };
    let fill = color_of(color);
    let face = button(space().width(SWATCH).height(SWATCH))
        .padding(0)
        .on_press(Message::SettingsAccentChosen(Some(color)))
        .style(move |_, _| iced::widget::button::Style {
            background: Some(fill.into()),
            border: iced::Border { color: edge, width: if chosen { 2.0 } else { 1.0 }, radius: 0.0.into() },
            ..Default::default()
        });
    hinted(face.into(), name, tooltip::Position::Top, palette)
}

fn accent_choice<'a>(app: &'a App) -> Element<'a, Message> {
    let palette = app.palette();
    let current = app.gui_settings().accent;
    let look = if current.is_none() { Look::Chosen } else { Look::Normal };
    let own = text_button(&tr("Theme default"), Some(Message::SettingsAccentChosen(None)), look, palette);
    let mut line = row![own].spacing(SM).align_y(Alignment::Center);
    for (color, name) in ACCENT_CHOICES.into_iter().zip(accent_names()) {
        line = line.push(swatch(color, name, current == Some(color), palette));
    }
    line.into()
}

fn appearance_groups<'a>(app: &'a App) -> Vec<Group<'a>> {
    let palette = app.palette();
    let theme = choices(App::theme_choices(), &app.gui_settings().theme_base, Message::SettingsThemeChosen, palette);
    let accent_help = tr("Used for focus, selection and the main button. A colour set in theme.toml wins.");
    let sizes = field(
        "13",
        app.settings_state().map_or("", |state| &state.text_size_text),
        TEXT_SIZE_FIELD_WIDTH,
        Message::SettingsTextSizeTyped,
        Message::SettingsTextSizeApplied,
        palette,
    );
    let density = choices(
        RowDensity::ALL.map(|density| (density, density.title())),
        &app.gui_settings().row_density,
        Message::SettingsRowDensityChosen,
        palette,
    );
    let dates = choices(
        DateFormat::ALL.map(|format| (format, format.title())),
        &app.gui_settings().date_format,
        Message::SettingsDateFormatChosen,
        palette,
    );
    let state = app.settings_state();
    let terminal_font = field(
        "IBM Plex Mono",
        state.map_or("", |state| &state.terminal_font_text),
        TEXT_FIELD_WIDTH,
        |text| Message::SettingsFontTyped(FontRole::Terminal, text),
        Message::SettingsFontApplied(FontRole::Terminal),
        palette,
    );
    let code_font = field(
        "IBM Plex Mono",
        state.map_or("", |state| &state.code_font_text),
        TEXT_FIELD_WIDTH,
        |text| Message::SettingsFontTyped(FontRole::Code, text),
        Message::SettingsFontApplied(FontRole::Code),
        palette,
    );
    let font_help =
        tr("An installed monospaced font. Leave empty for the bundled one. Takes effect when Porthmos starts.");
    vec![
        group(
            tr("Theme"),
            vec![
                item(tr("Colour theme"), Some(theme_help()), theme),
                item(tr("Accent colour"), Some(accent_help), accent_choice(app)),
            ],
        ),
        group(
            tr("Text and density"),
            vec![
                item(tr("Interface text size"), Some(tr("Scales the whole window.")), sizes),
                item(tr("Row density"), Some(tr("Height of the rows in the file list.")), density),
                item(tr("Date format"), Some(tr("How modified times are shown in lists.")), dates),
            ],
        ),
        group(
            tr("Fonts"),
            vec![
                item(tr("Terminal font"), Some(font_help.clone()), terminal_font),
                item(tr("Code font"), Some(font_help), code_font),
            ],
        ),
    ]
}

fn lock_group<'a>(app: &'a App) -> Group<'a> {
    let palette = app.palette();
    let lock = app.gui_settings().lock;
    let control: Element<'a, Message> = if lock.enabled {
        text_button(&tr("Turn off"), Some(Message::LockTurnOffPressed), Look::Normal, palette)
    } else {
        let secret = field(
            &tr("New PIN or password"),
            &app.lock_state().new_secret,
            TEXT_FIELD_WIDTH,
            Message::LockNewTyped,
            Message::LockTurnOnPressed,
            palette,
        )
        .secure(true)
        .id(App::lock_new_secret_id());
        row![secret, text_button(&tr("Turn on"), Some(Message::LockTurnOnPressed), Look::Normal, palette)]
            .spacing(SM)
            .into()
    };
    let minutes = [30, 60, 180, 0].map(|minutes| (minutes, minutes_text(minutes)));
    let after = choices(minutes, &lock.idle_minutes, Message::LockMinutesChosen, palette);
    let help = tr(
        "Asks for a PIN or password when Porthmos starts and after the idle time. Connections and transfers keep running. It needs the system keyring.",
    );
    group(
        tr("App lock"),
        vec![
            item(tr("Lock with a PIN or password"), Some(help), control),
            item(
                tr("Lock after"),
                Some(tr(
                    "Time without keyboard or mouse input. The whole session never locks when idle, only at start.",
                )),
                after,
            ),
        ],
    )
}

fn minutes_text(minutes: u64) -> String {
    match minutes {
        30 => tr("30 minutes"),
        60 => tr("60 minutes"),
        180 => tr("3 hours"),
        _ => tr("The whole session"),
    }
}

fn connections_group<'a>(app: &'a App) -> Group<'a> {
    let palette = app.palette();
    let reconnect = toggle(app.gui_settings().reconnect, Message::SettingsReconnectToggled, palette);
    let help = tr("Tries up to five times, then asks you to connect by hand. Stops at once if a password is refused.");
    let import = text_button(&tr("Import\u{2026}"), Some(Message::SettingsImportPressed), Look::Normal, palette);
    let import_help = tr("Hosts in ~/.ssh/config are already listed. Import brings in other formats.");
    group(
        tr("Connections"),
        vec![
            item(tr("Reconnect automatically when a connection drops"), Some(help), reconnect),
            item(tr("Import connections"), Some(import_help), import),
        ],
    )
}

fn editing_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let palette = app.palette();
    let editor = field(
        &editor_placeholder(),
        &state.editor_text,
        TEXT_FIELD_WIDTH,
        Message::SettingsEditorTyped,
        Message::SettingsEditorApplied,
        palette,
    )
    .id(App::settings_editor_id());
    let upload = toggle(app.gui_settings().auto_upload, Message::SettingsAutoUploadToggled, palette);
    let limit = field(
        COMPARE_LIMIT_PLACEHOLDER,
        &state.compare_limit_text,
        COMPARE_LIMIT_FIELD_WIDTH,
        Message::SettingsCompareLimitTyped,
        Message::SettingsCompareLimitApplied,
        palette,
    );
    let mut shown = group(
        tr("Editing"),
        vec![
            item(tr("Editor"), Some(editor_help()), editor),
            item(tr("Upload edited files without asking"), None, upload),
            item(compare_limit_label(), Some(compare_limit_help()), limit),
        ],
    );
    shown.note = restart_note();
    shown
}

fn search_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let palette = app.palette();
    let preview = toggle(app.gui_settings().search_preview, Message::SettingsSearchPreviewToggled, palette);
    let depth = field(
        SEARCH_DEPTH_PLACEHOLDER,
        &state.search_depth_text,
        COMPARE_LIMIT_FIELD_WIDTH,
        Message::SettingsSearchDepthTyped,
        Message::SettingsSearchDepthApplied,
        palette,
    );
    let results = field(
        SEARCH_RESULTS_PLACEHOLDER,
        &state.search_results_text,
        COMPARE_LIMIT_FIELD_WIDTH,
        Message::SettingsSearchResultsTyped,
        Message::SettingsSearchResultsApplied,
        palette,
    );
    let mut shown = group(
        tr("Search"),
        vec![
            item(tr("Show a preview of the file under the cursor"), None, preview),
            item(search_depth_label(), None, depth),
            item(search_results_label(), Some(search_limits_help()), results),
        ],
    );
    shown.note = restart_note();
    shown
}

fn terminal_group<'a>(app: &'a App, state: &'a SettingsState) -> Group<'a> {
    let palette = app.palette();
    let embedded = toggle(app.gui_settings().embedded_terminal, Message::SettingsEmbeddedTerminalToggled, palette);
    let command = field(
        &terminal_placeholder(),
        &state.terminal_text,
        TEXT_FIELD_WIDTH,
        Message::SettingsTerminalTyped,
        Message::SettingsTerminalApplied,
        palette,
    )
    .id(App::settings_terminal_id());
    group(
        tr("Terminal"),
        vec![
            item(tr("Open terminals inside the window"), None, embedded),
            item(tr("External terminal"), Some(terminal_help()), command),
        ],
    )
}

fn shortcut_item<'a>(app: &App, state: &SettingsState, action: Action) -> Item<'a> {
    let palette = app.palette();
    let capturing = state.capturing == Some(action);
    let current = if capturing {
        label(capture_hint(), palette.accent)
    } else {
        label(shortcut_text(app.shortcuts(), action, state.keys_for), palette.fg_muted)
    };
    let change_look = if capturing { Look::Primary } else { Look::Normal };
    let reset = reset_enabled(app.shortcuts(), action).then_some(Message::SettingsResetPressed(action));
    let control = row![
        current,
        text_button(&tr("Change"), Some(Message::SettingsChangePressed(action)), change_look, palette),
        text_button(&tr("Reset"), reset, Look::Normal, palette),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    let changed = reset_enabled(app.shortcuts(), action).then(|| tr("Changed from the default"));
    item(action.title().to_string(), changed, control)
}

pub fn shortcut_group_of(action: Action) -> usize {
    if action.name().starts_with("terminal") {
        2
    } else if action.needs_files() {
        0
    } else {
        1
    }
}

fn shortcut_groups<'a>(app: &'a App, state: &'a SettingsState) -> Vec<Group<'a>> {
    let palette = app.palette();
    let platform = choices(
        Platform::ALL.map(|platform| (platform, platform.name().to_string())),
        &state.keys_for,
        Message::SettingsKeysForChosen,
        palette,
    );
    let modified = Action::all().any(|action| reset_enabled(app.shortcuts(), action));
    let reset = modified.then_some(Message::SettingsResetAllPressed);
    let mut shown = vec![group(
        tr("Keyboard shortcuts"),
        vec![
            item(tr("Show keys for"), None, platform),
            item(tr("Reset every shortcut"), None, text_button(&tr("Reset all"), reset, Look::Normal, palette)),
        ],
    )];
    for (index, title) in [tr("Files"), tr("General"), tr("Terminal")].into_iter().enumerate() {
        let items = Action::all()
            .filter(|action| shortcut_group_of(*action) == index)
            .map(|action| shortcut_item(app, state, action));
        shown.push(group(title, items.collect()));
    }
    shown
}

fn groups<'a>(app: &'a App, state: &'a SettingsState, which: SettingsSection) -> Vec<Group<'a>> {
    match which {
        SettingsSection::Language => vec![language_group(app)],
        SettingsSection::Startup => vec![startup_group(app, state), lock_group(app)],
        SettingsSection::Updates => vec![updates_group(app)],
        SettingsSection::Refresh => vec![refresh_group(app, state)],
        SettingsSection::Logs => vec![logs_group(app, state)],
        SettingsSection::Appearance => appearance_groups(app),
        SettingsSection::Editing => vec![editing_group(app, state)],
        SettingsSection::Search => vec![search_group(app, state)],
        SettingsSection::Terminal => vec![terminal_group(app, state)],
        SettingsSection::Connections => vec![connections_group(app)],
        SettingsSection::Shortcuts => shortcut_groups(app, state),
        SettingsSection::Agent => {
            let open = Message::SettingsCategoryChosen(SettingsCategory::Agent);
            let button = text_button(&tr("Open"), Some(open), Look::Normal, app.palette());
            let help = AgentPage::ALL.map(AgentPage::title).join(", ");
            vec![group(tr("Agent"), vec![item(tr("Agent"), Some(help), button)])]
        }
    }
}

fn group_card<'a>(shown: Group<'a>, stacked: bool, palette: &Palette) -> Element<'a, Message> {
    let mut rows = column![].spacing(MD);
    for item in shown.items {
        rows = rows.push(form_row(item.label, item.help, item.control, stacked, palette));
    }
    if let Some(note) = shown.note {
        rows = rows.push(super::wrapped_label(note, palette.fg_dim));
    }
    card(heading(shown.title, palette), Some(rows.into()), palette)
}

fn matching<'a>(mut shown: Group<'a>, query: &str) -> Option<Group<'a>> {
    if !setting_matches(query, &[&shown.title]) {
        shown.items.retain(|item| setting_matches(query, &[&item.label, item.help.as_deref().unwrap_or_default()]));
    }
    (!shown.items.is_empty()).then_some(shown)
}

#[cfg(test)]
pub fn shown_titles(app: &App, state: &SettingsState) -> Vec<String> {
    shown_groups(app, state).into_iter().map(|group| group.title).collect()
}

fn shown_groups<'a>(app: &'a App, state: &'a SettingsState) -> Vec<Group<'a>> {
    if state.search.trim().is_empty() {
        return state.category.sections().iter().flat_map(|section| groups(app, state, *section)).collect();
    }
    SettingsCategory::ALL
        .into_iter()
        .flat_map(SettingsCategory::sections)
        .flat_map(|section| groups(app, state, *section))
        .filter_map(|group| matching(group, &state.search))
        .collect()
}

fn agent_page<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let pages = choices(
        AgentPage::ALL.map(|page| (page, page.title())),
        &state.agent_page,
        Message::SettingsAgentPageChosen,
        app.palette(),
    );
    column![pages, agent::section_view(app, state)].spacing(MD).into()
}

fn message_line<'a>(state: &SettingsState, palette: &Palette) -> Element<'a, Message> {
    let line = match &state.message {
        Some(SettingsMessage::Error(text)) => label(text.clone(), palette.err),
        Some(SettingsMessage::Note(text)) => label(text.clone(), palette.fg_dim),
        None => label(tr("Settings are saved as you change them"), palette.fg_dim),
    };
    container(line).width(Length::Fill).clip(true).into()
}

pub fn side(app: &App) -> Option<Element<'_, Message>> {
    let state = app.settings_state()?;
    let palette = app.palette();
    let search = text_input(&tr("Search settings"), &state.search)
        .style(crate::view::input::style(palette))
        .on_input(Message::SettingsSearchTyped)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let mut entries = column![search].spacing(XS);
    for category in SettingsCategory::ALL {
        let selected = state.search.is_empty() && category == state.category;
        let press = Message::SettingsCategoryChosen(category);
        entries = entries.push(nav_item(&category.title(), selected, press, palette));
    }
    Some(scrollable(container(entries).padding(SM)).style(crate::view::scroll::style(palette)).into())
}

pub fn page(app: &App) -> Option<Element<'_, Message>> {
    let state = app.settings_state()?;
    let palette = app.palette();
    let searching = !state.search.trim().is_empty();
    let stacked = stacks_shortcut_buttons(app.frame().workspace.width);
    let content: Element<Message> = if !searching && state.category == SettingsCategory::Agent {
        agent_page(app, state)
    } else {
        let shown = shown_groups(app, state);
        if shown.is_empty() {
            label(tr("No matches."), palette.fg_dim).into()
        } else {
            column(shown.into_iter().map(|group| group_card(group, stacked, palette))).spacing(MD).into()
        }
    };
    let title = if searching { tr("Settings") } else { state.category.title() };
    let room = iced::Padding { right: LG, ..iced::Padding::ZERO };
    let list = scrollable(container(content).width(Length::Fill).padding(room))
        .style(crate::view::scroll::style(palette))
        .id(App::settings_list_id())
        .width(Length::Fill)
        .height(Length::Fill);
    let page =
        column![page_title(title, palette), hairline_across(palette), list, message_line(state, palette)].spacing(MD);
    Some(container(page).padding(LG).width(Length::Fill).height(Length::Fill).into())
}

#[cfg(test)]
mod tests;
