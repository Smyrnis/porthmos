use std::collections::HashSet;

use porthmos_provider::ProviderId;

use super::{Bound, Phase, refusal};
use crate::{
    Severity,
    conversations::{self, Saved},
    engine::{AgentId, Engine, Event, SessionId},
    i18n,
};

impl Engine {
    pub(super) fn keep_conversation(&self, bound: &mut Bound) {
        let Some(destination) = bound.destination.clone() else {
            return;
        };
        if bound.history.is_empty() {
            return;
        }
        let now = self.now();
        let id = bound.saved.get_or_insert_with(|| format!("{}-{}", now.timestamp_millis(), bound.generation));
        let mut saved = Saved::new(&bound.connection, now, destination, bound.history.clone());
        saved.remembered = bound.remembered.iter().cloned().collect();
        saved.remembered.sort();
        if let Err(error) = conversations::save(&self.host.paths.conversations_dir(), id, &saved) {
            let reason = format!("{error:#}");
            self.report(Severity::Warning, i18n::text_with("agent.not_saved", &[("reason", &reason)]));
        }
    }

    pub(crate) fn list_conversations(&self, connection: String) {
        let list = conversations::list(&self.host.paths.conversations_dir(), &connection);
        self.emit(Event::Conversations { connection, list });
    }

    pub(crate) fn open_conversation(&mut self, agent: AgentId, session: SessionId, id: String) {
        let Some(connection) = self.book.sessions.get(&session).map(|live| live.name.clone()) else {
            return self.agent_refused(agent, refusal("agent.not_connected"));
        };
        if self.agent_run.agents.contains_key(&agent) {
            return self.agent_refused(agent, refusal("agent.busy"));
        }
        let found = conversations::load(&self.host.paths.conversations_dir(), &connection, &id);
        let opened = found.and_then(|saved| Some((ProviderId::parse(&saved.destination.provider)?, saved)));
        let Some((provider, saved)) = opened else {
            self.report(Severity::Warning, i18n::text("agent.conversation_gone"));
            return self.list_conversations(connection);
        };
        let steps = conversations::steps(&saved.messages);
        let generation = self.next_agent_generation();
        self.agent_run.agents.insert(
            agent,
            Bound {
                decline_note: Default::default(),
                sudo_password: Default::default(),
                session,
                generation,
                provider_epoch: self.agent_run.provider_epoch,
                provider,
                destination: Some(saved.destination),
                agent: None,
                history: saved.messages,
                phase: Phase::Idle,
                cards: Default::default(),
                remembered: saved.remembered.into_iter().collect(),
                commands: HashSet::new(),
                connection: connection.clone(),
                saved: Some(id),
                restored: true,
            },
        );
        self.emit(Event::ConversationOpened { agent, connection, steps });
    }

    pub(crate) fn delete_conversation(&mut self, connection: String, id: String) {
        let open: Vec<AgentId> = self
            .agent_run
            .agents
            .iter()
            .filter(|(_, bound)| bound.connection == connection && bound.saved.as_ref() == Some(&id))
            .map(|(&agent, _)| agent)
            .collect();
        if open.iter().any(|agent| !matches!(self.agent_run.agents[agent].phase, Phase::Idle)) {
            return self.report(Severity::Warning, i18n::text("agent.busy"));
        }
        if let Err(error) = conversations::delete(&self.host.paths.conversations_dir(), &connection, &id) {
            self.report(Severity::Error, format!("{error:#}"));
        } else {
            for agent in open {
                self.agent_run.agents.remove(&agent);
                self.emit(Event::ConversationDeleted { agent });
            }
        }
        self.list_conversations(connection);
    }

    pub(crate) fn rename_conversation(&mut self, connection: String, id: String, title: String) {
        if let Err(error) = conversations::set_title(&self.host.paths.conversations_dir(), &connection, &id, &title) {
            self.report(Severity::Error, format!("{error:#}"));
        }
        self.list_conversations(connection);
    }

    pub(crate) fn conversations_renamed(&mut self, old: &str, new: &str) {
        if let Err(error) = conversations::rename(&self.host.paths.conversations_dir(), old, new) {
            self.report(Severity::Warning, format!("{error:#}"));
        }
        for bound in self.agent_run.agents.values_mut().filter(|bound| bound.connection == old) {
            bound.connection = new.to_string();
        }
    }

    pub(crate) fn conversations_forgotten(&mut self, connection: &str) {
        if let Err(error) = conversations::forget(&self.host.paths.conversations_dir(), connection) {
            self.report(Severity::Warning, format!("{error:#}"));
        }
        for bound in self.agent_run.agents.values_mut().filter(|bound| bound.connection == connection) {
            bound.saved = None;
        }
    }
}
