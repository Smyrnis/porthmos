mod keyring;

use crate::i18n;
use keyring::SecretChanges;
pub(crate) use keyring::{KeyringDone, KeyringState, SecretOwner, profile_account, ssh_account};
use porthmos_vfs::{ConnectionForm, OptionKind};

use super::super::{Engine, Event};
use crate::{
    Severity,
    profiles::{
        self, ConnectionEntry, ConnectionSource, Labels, PASSWORD_MARKER, ProfileDraft,
        draft::{color_word, environment_word},
        labels, store,
    },
    secrets::SecretKey,
};

impl Engine {
    pub(crate) fn all_profiles(&self) -> anyhow::Result<Vec<ConnectionEntry>> {
        profiles::list_all(&self.host.paths, &self.host.protocols, &self.host.env)
    }

    pub(crate) fn names_a_live_connection(&self, name: &str) -> bool {
        self.all_profiles()
            .is_ok_and(|entries| entries.iter().any(|entry| entry.name == name && !entry.source.is_orphan_labels()))
    }

    pub(crate) fn list_profiles(&mut self) {
        match self.all_profiles() {
            Ok(entries) => self.emit(Event::Profiles(entries)),
            Err(err) => self.report(Severity::Error, format!("{err:#}")),
        }
    }

    pub(crate) fn save_profile(&mut self, original: Option<String>, draft: ProfileDraft) {
        let preserve_from =
            original.as_ref().and_then(|name| self.all_profiles().ok()?.into_iter().find(|entry| &entry.name == name));
        let registered = self.host.protocols.iter().find(|protocol| protocol.id() == draft.protocol);
        let unavailable = preserve_from.as_ref().filter(|entry| entry.protocol == draft.protocol);
        let form = match (registered, unavailable) {
            (Some(protocol), _) => protocol.connection_form(),
            (None, Some(entry)) => ConnectionForm::standard(entry.port),
            (None, None) => {
                self.profile_rejected(
                    Some("protocol"),
                    i18n::text_with("profiles.no_protocol", &[("protocol", &draft.protocol)]),
                );
                return;
            }
        };
        let profile = match draft.validate(&form, preserve_from.as_ref()) {
            Ok(profile) => profile,
            Err(problem) => {
                self.profile_rejected(Some(problem.field), problem.message);
                return;
            }
        };

        match store::load(&self.host.paths) {
            Ok(existing)
                if existing
                    .iter()
                    .any(|saved| saved.name == profile.name && Some(&saved.name) != original.as_ref()) =>
            {
                self.profile_rejected(Some("name"), i18n::text_with("profiles.name_taken", &[("name", &profile.name)]));
                return;
            }
            Ok(_) => {}
            Err(err) => {
                self.report(Severity::Error, format!("{err:#}"));
                return;
            }
        }

        if let Some(original) = &original
            && profile.name != *original
            && let Err(err) = store::delete(&self.host.paths, original)
        {
            self.report(Severity::Error, format!("{err:#}"));
            return;
        }

        match store::save(&self.host.paths, &profile) {
            Ok(()) => {
                if let Some(original) = &original {
                    self.carry_last_used(original, &profile.name);
                    self.book.resume_folders.remove(original);
                }
                self.book.resume_folders.remove(&profile.name);
                self.emit(Event::ProfileSaved);
                self.list_profiles();
            }
            Err(err) => return self.report(Severity::Error, format!("{err:#}")),
        }

        let renamed_from = original.filter(|old| *old != profile.name);
        if let Some(old) = &renamed_from {
            self.tunnels_connection_renamed(old, &profile.name);
            self.connection_renamed(old, &profile.name);
            self.conversations_renamed(old, &profile.name);
            self.redaction_renamed(old, &profile.name);
        }
        let saved_before = preserve_from.map(|entry| entry.in_keyring).unwrap_or_default();
        let secret_keys: Vec<&str> =
            form.options.iter().filter(|field| field.kind == OptionKind::Secret).map(|field| field.key).collect();
        let edits = std::iter::once((PASSWORD_MARKER.to_string(), draft.password))
            .chain(draft.secret_options.into_iter().filter(|(key, _)| secret_keys.contains(&key.as_str())));
        let changes =
            SecretChanges::from_edits(profile.name.clone(), renamed_from, saved_before, profile.in_keyring, edits);
        self.apply_secret_changes(changes);
    }

    fn is_ssh_host(&self, name: &str) -> anyhow::Result<bool> {
        Ok(self.all_profiles()?.iter().any(|entry| entry.name == name && entry.source == ConnectionSource::SshConfig))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_ssh_labels(
        &mut self, name: &str, group: &str, tags: &str, environment: &str, local_model_only: bool, color: &str,
        policy: &str,
    ) {
        match self.is_ssh_host(name) {
            Ok(true) => {}
            Ok(false) => {
                self.profile_rejected(None, i18n::text_with("profiles.not_in_ssh_config", &[("name", name)]));
                return;
            }
            Err(err) => return self.report(Severity::Error, format!("{err:#}")),
        }
        let saved_labels = store::load_ssh_labels(&self.host.paths).ok().and_then(|mut all| all.remove(name));
        let saved = saved_labels.and_then(|saved| saved.environment);
        let environment = match environment_word(environment) {
            Ok(environment) => environment,
            Err(_) if saved.as_deref() == Some(environment) => saved,
            Err(problem) => return self.profile_rejected(Some(problem.field), problem.message),
        };
        let labels = Labels {
            environment,
            local_model_only,
            color: color_word(color),
            policy: crate::policy_name(policy),
            group: labels::normalize_group(group),
            tags: labels::parse_tags(tags),
            in_keyring: Vec::new(),
        };
        match store::save_ssh_labels(&self.host.paths, name, &labels) {
            Ok(()) => {
                self.emit(Event::ProfileSaved);
                self.list_profiles();
            }
            Err(err) => self.report(Severity::Error, format!("{err:#}")),
        }
    }

    pub(crate) fn move_ssh_labels(&mut self, from: &str, to: &str) {
        match self.is_ssh_host(to) {
            Ok(true) => {
                let saved = self.ssh_markers(from);
                match store::move_ssh_labels(&self.host.paths, from, to) {
                    Ok(()) => {
                        if !self.names_a_live_connection(from) {
                            self.merge_last_used(from, to);
                            self.conversations_renamed(from, to);
                        }
                        if !saved.is_empty() {
                            self.move_ssh_password(from, to, saved);
                        }
                    }
                    Err(err) => self.report(Severity::Error, format!("{err:#}")),
                }
            }
            Ok(false) => self.report(Severity::Error, i18n::text_with("profiles.not_in_ssh_config", &[("name", to)])),
            Err(err) => self.report(Severity::Error, format!("{err:#}")),
        }
        self.list_profiles();
    }

    pub(crate) fn forget_ssh_labels(&mut self, name: &str) {
        let saved = self.ssh_markers(name);
        if let Err(err) = store::forget_ssh_labels(&self.host.paths, name) {
            self.report(Severity::Error, format!("{err:#}"));
            return self.list_profiles();
        }
        if !self.names_a_live_connection(name) {
            self.forget_last_used(name);
            self.conversations_forgotten(name);
        }
        self.list_profiles();
        self.drop_ssh_password(name, saved, false);
    }

    pub(crate) fn forget_ssh_password(&mut self, alias: &str) {
        let saved = self.ssh_markers(alias);
        if saved.is_empty() {
            self.secrets.uncache(&SecretKey::SshHost { alias: alias.to_string() }.account());
            return self.list_profiles();
        }
        self.drop_ssh_password(alias, saved, true);
    }

    pub(crate) fn delete_profile(&mut self, name: &str) {
        let saved = store::load(&self.host.paths)
            .ok()
            .and_then(|profiles| profiles.into_iter().find(|profile| profile.name == name))
            .map(|profile| profile.in_keyring)
            .unwrap_or_default();
        if let Err(err) = store::delete(&self.host.paths, name) {
            self.report(Severity::Error, format!("{err:#}"));
            return self.list_profiles();
        }
        self.forget_last_used(name);
        self.tunnels_connection_deleted(name);
        self.connection_deleted(name);
        self.conversations_forgotten(name);
        self.book.resume_folders.remove(name);
        self.list_profiles();
        self.forget_profile_secrets(name.to_string(), saved);
    }
}

#[cfg(test)]
mod tests;
