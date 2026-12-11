use iced::Task;
use iced::widget::{Id, operation};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_core::{Command, Severity};

use super::super::{App, Message};
use crate::connections::form::FormState;
use crate::connections::{LabelsState, MissingChoice, Screen, announcement};

fn no_protocols() -> String {
    tr("No protocols are available in this build")
}
fn ssh_config_delete() -> String {
    tr("This connection is defined in ~/.ssh/config and can't be deleted here")
}

impl App {
    pub fn screen(&self) -> Option<&Screen> {
        self.connections_screen.as_ref()
    }

    pub fn form_input_id(key: &str) -> Id {
        Id::from(format!("form-{key}"))
    }

    pub(in crate::app) fn profiles_arrived(&mut self, entries: Vec<ConnectionEntry>) {
        if let Some(text) = announcement(&entries, &mut self.announced_orphans) {
            self.push_notice(Severity::Warning, format!("{text} {}", i18n::text("missing.marked")));
        }
        self.manager.replace(entries);
        if let Some(name) = self.reveal.take() {
            self.manager.reveal(&name);
            self.remember_open_groups();
        }
        self.palette_profiles_changed();
    }

    pub(in crate::app) fn profile_saved(&mut self) {
        if matches!(self.connections_screen, Some(Screen::Form(_) | Screen::Labels(_))) {
            self.set_screen(Some(Screen::List));
        }
    }

    pub(in crate::app) fn profile_rejected(&mut self, message: String) {
        self.reveal = None;
        match self.connections_screen.as_mut() {
            Some(Screen::Form(state)) => state.error = Some(message),
            Some(Screen::Labels(labels)) => labels.error = Some(message),
            _ => {}
        }
    }

    pub(in crate::app::connections) fn confirm_delete(&mut self) {
        if let Some(Screen::ConfirmDelete { name }) = self.connections_screen.take() {
            self.core.send(Command::DeleteProfile { name });
        }
        self.set_screen(Some(Screen::List));
    }

    fn open_add_form(&mut self) -> Task<Message> {
        if self.keeps_unfinished_page() {
            return Task::none();
        }
        let policies = self.policy_names();
        match FormState::new(self.core.protocols(), None).map(|state| state.with_policies(policies)) {
            Some(state) => {
                self.show_page(Screen::Form(Box::new(state)));
                operation::focus(App::form_input_id("name"))
            }
            None => {
                self.push_notice(Severity::Warning, no_protocols());
                Task::none()
            }
        }
    }

    fn open_edit(&mut self) -> Task<Message> {
        let Some(entry) = self.manager.selected_entry().cloned() else {
            return Task::none();
        };
        match entry.source {
            ConnectionSource::Profile => match FormState::new(self.core.protocols(), Some(&entry))
                .map(|state| state.with_policies(self.policy_names()))
            {
                Some(state) => {
                    self.show_page(Screen::Form(Box::new(state)));
                    return operation::focus(App::form_input_id("name"));
                }
                None => self.push_notice(Severity::Warning, no_protocols()),
            },
            ConnectionSource::SshConfig => {
                self.show_page(Screen::Labels(LabelsState::for_entry(&entry)));
                return operation::focus(App::form_input_id("group"));
            }
            ConnectionSource::MissingSshHost | ConnectionSource::ShadowedSshHost => {
                let shadowed = entry.source == ConnectionSource::ShadowedSshHost;
                self.set_screen(Some(Screen::MissingHost { name: entry.name, shadowed }));
            }
        }
        Task::none()
    }

    fn ask_delete(&mut self) {
        let Some(entry) = self.manager.selected_entry() else {
            return;
        };
        match entry.source {
            ConnectionSource::Profile => {
                let name = entry.name.clone();
                self.set_screen(Some(Screen::ConfirmDelete { name }));
            }
            ConnectionSource::SshConfig => self.push_notice(Severity::Info, ssh_config_delete()),
            ConnectionSource::MissingSshHost | ConnectionSource::ShadowedSshHost => {}
        }
    }

    pub(in crate::app) fn remember_open_groups(&self) {
        self.core.send(Command::RememberOpenGroups { groups: self.manager.open_groups() });
    }

    fn save_form(&mut self) {
        let Some(Screen::Form(state)) = self.connections_screen.as_mut() else {
            return;
        };
        if let Err(message) = state.check() {
            state.error = Some(message);
            state.advanced = true;
            return;
        }
        state.test = None;
        state.prompt = None;
        let original = state.original_name().map(str::to_string);
        let draft = state.draft();
        self.cancel_running_test();
        self.reveal = Some(draft.name.trim().to_string());
        self.core.send(Command::SaveProfile { original, draft: Box::new(draft) });
    }

    fn save_labels(&mut self) {
        let Some(Screen::Labels(labels)) = self.connections_screen.as_ref() else {
            return;
        };
        let local_model_only = labels.local_model_only;
        let color = labels.color.clone();
        let policy = labels.policy.clone();
        let (name, group, tags, environment, forget) = (
            labels.name.clone(),
            labels.group.clone(),
            labels.tags.clone(),
            labels.environment.clone(),
            labels.forget_password,
        );
        self.reveal = Some(name.clone());
        self.core.send(Command::SaveSshLabels {
            name: name.clone(),
            group,
            tags,
            environment,
            local_model_only,
            color,
            policy,
        });
        if forget {
            self.core.send(Command::ForgetSshPassword { alias: name });
        }
    }

    fn choose_missing(&mut self, choice: MissingChoice) {
        let Some(Screen::MissingHost { name, .. }) = self.connections_screen.take() else {
            return;
        };
        match choice {
            MissingChoice::Move(to) => self.core.send(Command::MoveSshLabels { from: name, to }),
            MissingChoice::Forget => self.core.send(Command::ForgetSshLabels { name }),
        }
        self.set_screen(Some(Screen::List));
    }

    pub(in crate::app::connections) fn form_mut(&mut self) -> Option<&mut FormState> {
        match self.connections_screen.as_mut() {
            Some(Screen::Form(state)) => {
                state.discard_armed = false;
                Some(state)
            }
            _ => None,
        }
    }

    fn labels_mut(&mut self) -> Option<&mut LabelsState> {
        match self.connections_screen.as_mut() {
            Some(Screen::Labels(labels)) => {
                labels.error = None;
                Some(labels)
            }
            _ => None,
        }
    }

    pub(in crate::app) fn editing_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ManagerAddPressed => return self.open_add_form(),
            Message::ManagerEditPressed => return self.open_edit(),
            Message::ManagerDeletePressed => self.ask_delete(),
            Message::DeleteConfirmed => self.confirm_delete(),
            Message::ScreenCancelled => self.set_screen(Some(Screen::List)),
            Message::FormTextTyped(key, value) => {
                if let Some(state) = self.form_mut() {
                    state.set_text(&key, value);
                }
            }
            Message::FormChoiceChanged(key, value) => {
                if let Some(state) = self.form_mut() {
                    state.set_choice(&key, &value);
                }
            }
            Message::FormToggled(key, on) => {
                if let Some(state) = self.form_mut() {
                    state.set_toggle(&key, on);
                }
            }
            Message::FormSecretTyped(key, value) => {
                if let Some(state) = self.form_mut() {
                    state.set_secret(&key, value.into_string());
                }
            }
            Message::FormSecretForgotten(key) => {
                if let Some(state) = self.form_mut() {
                    state.forget_secret(&key);
                }
            }
            Message::FormSecretRestored(key) => {
                if let Some(state) = self.form_mut() {
                    state.undo_forget_secret(&key);
                }
            }
            Message::FormSavePressed => self.save_form(),
            Message::FormAdvancedToggled => {
                if let Some(Screen::Form(state)) = self.connections_screen.as_mut() {
                    state.advanced = !state.advanced;
                }
            }
            Message::LabelsGroupTyped(group) => {
                if let Some(labels) = self.labels_mut() {
                    labels.group = group;
                }
            }
            Message::LabelsTagsTyped(tags) => {
                if let Some(labels) = self.labels_mut() {
                    labels.tags = tags;
                }
            }
            Message::LabelsEnvironmentChosen(environment) => {
                if let Some(labels) = self.labels_mut() {
                    labels.environment = environment;
                }
            }
            Message::LabelsPolicyChosen(policy) => {
                if let Some(Screen::Labels(labels)) = self.connections_screen.as_mut() {
                    labels.policy = policy;
                }
            }
            Message::LabelsColorChosen(color) => {
                if let Some(labels) = self.labels_mut() {
                    labels.color = color;
                }
            }
            Message::LabelsLocalModelOnlyToggled(on) => {
                if let Some(labels) = self.labels_mut() {
                    labels.local_model_only = on;
                }
            }
            Message::LabelsForgetToggled(forget) => {
                if let Some(labels) = self.labels_mut() {
                    labels.forget_password = forget;
                }
            }
            Message::LabelsSavePressed => self.save_labels(),
            Message::MissingHostChosen(choice) => self.choose_missing(choice),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
