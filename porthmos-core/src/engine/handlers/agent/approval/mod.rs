use std::{collections::VecDeque, future::pending, time::Duration};

use porthmos_broker::{Caution, Consent, ConsentAnswer, ConsentRequest};
use porthmos_provider::ProviderId;
use porthmos_vfs::async_trait;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::engine::{AgentId, ApprovalAsk, ApprovalCard, CardAnswer, CardId, CardText, Internal, RunsAs};

/// What a chat remembers when its owner allows read-only calls for the rest of the chat.
pub(crate) const READS_KEY: &str = "\u{0}reads";

pub(crate) const CARD_EXPIRY: Duration = Duration::from_secs(20 * 60);

pub(crate) enum Body {
    Run {
        command: CardText,
        caution: Option<Caution>,
        rememberable: bool,
        privilege: RunsAs,
        verify: Option<CardText>,
        undo: Option<CardText>,
    },
    Send {
        text: CardText,
        truncated: bool,
    },
}

pub(crate) struct Question {
    pub(crate) connection: String,
    pub(crate) tool: String,
    pub(crate) production: bool,
    pub(crate) body: Body,
}

#[derive(Clone)]
pub(crate) struct Approver {
    internal: UnboundedSender<Internal>,
    agent: AgentId,
    generation: u64,
    connection: String,
    production: bool,
    user: String,
}

fn runs_as(user: &str, elevated: bool, caution: Option<Caution>) -> RunsAs {
    match user {
        _ if elevated => RunsAs::Elevated,
        "root" => RunsAs::Root,
        "" => RunsAs::Unknown,
        _ if caution == Some(Caution::Unreadable) => RunsAs::Unknown,
        user => RunsAs::User(user.to_string()),
    }
}

impl Approver {
    pub(crate) fn new(
        internal: UnboundedSender<Internal>, agent: AgentId, generation: u64, connection: String, production: bool,
        user: String,
    ) -> Self {
        Self { internal, agent, generation, connection, production, user }
    }

    pub(crate) async fn ask(&self, tool: &str, body: Body) -> ConsentAnswer {
        let (reply, answer) = oneshot::channel();
        let (connection, tool) = (self.connection.clone(), tool.to_string());
        let question = Question { connection, tool, production: self.production, body };
        let asked = Internal::AgentAsked { agent: self.agent, generation: self.generation, question, reply };
        let _ = self.internal.send(asked);
        match answer.await {
            Ok(answer) => answer,
            Err(_) => pending().await,
        }
    }
}

#[async_trait]
impl Consent for Approver {
    async fn ask(&self, request: &ConsentRequest) -> ConsentAnswer {
        let command = CardText::new(&request.command);
        let body = Body::Run {
            command,
            caution: request.caution,
            rememberable: request.rememberable,
            privilege: runs_as(&self.user, request.elevated, request.caution),
            verify: request.follow_up.verify.as_deref().map(CardText::new),
            undo: request.follow_up.undo.as_deref().map(CardText::new),
        };
        Approver::ask(self, &request.tool, body).await
    }
}

pub(crate) fn reads(tool: &str) -> bool {
    !porthmos_broker::changes_server(tool)
}

struct Waiting {
    id: CardId,
    question: Question,
    reply: oneshot::Sender<ConsentAnswer>,
}

#[derive(Default)]
pub(crate) struct Cards {
    waiting: VecDeque<Waiting>,
    closed: bool,
    timer: Option<oneshot::Sender<()>>,
}

impl Cards {
    pub(crate) fn push(&mut self, id: CardId, question: Question, reply: oneshot::Sender<ConsentAnswer>) -> bool {
        if !self.closed {
            self.waiting.push_back(Waiting { id, question, reply });
        }
        !self.closed
    }

    pub(crate) fn time_front(&mut self) -> oneshot::Receiver<()> {
        let (timer, dropped) = oneshot::channel();
        self.timer = Some(timer);
        dropped
    }

    pub(crate) fn len(&self) -> usize {
        self.waiting.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub(crate) fn answer(&mut self, id: CardId, answer: CardAnswer) -> Option<Option<CardText>> {
        let head = self.waiting.front().filter(|head| head.id == id)?;
        let remember = match (answer, &head.question.body) {
            (CardAnswer::Remember, Body::Run { rememberable: true, .. }) if reads(&head.question.tool) => {
                Some(CardText::new(READS_KEY))
            }
            (CardAnswer::Remember, Body::Run { command, rememberable: true, .. }) => Some(command.clone()),
            (CardAnswer::Remember, _) => return None,
            _ => None,
        };
        let said = match answer {
            CardAnswer::Decline => ConsentAnswer::Declined,
            CardAnswer::Allow | CardAnswer::Remember => ConsentAnswer::Approved,
        };
        self.timer = None;
        if let Some(head) = self.waiting.pop_front() {
            let _ = head.reply.send(said);
        }
        Some(remember)
    }

    pub(crate) fn answer_remembered(&mut self, remembered: &std::collections::HashSet<String>) {
        let waiting = std::mem::take(&mut self.waiting);
        for card in waiting {
            let key = match &card.question.body {
                Body::Run { rememberable: true, .. } if reads(&card.question.tool) => Some(READS_KEY),
                Body::Run { command, rememberable: true, .. } => Some(command.as_str()),
                _ => None,
            };
            if key.is_some_and(|key| remembered.contains(key)) {
                let _ = card.reply.send(ConsentAnswer::Remembered);
            } else {
                self.waiting.push_back(card);
            }
        }
    }

    pub(crate) fn discard(&mut self) {
        self.closed = true;
        self.timer = None;
        self.waiting.clear();
    }

    pub(crate) fn head(&self, provider: ProviderId) -> Option<ApprovalCard> {
        let head = self.waiting.front()?;
        let ask = match &head.question.body {
            Body::Run { command, caution, rememberable, privilege, verify, undo } => ApprovalAsk::Run {
                command: command.clone(),
                caution: *caution,
                rememberable: *rememberable,
                privilege: privilege.clone(),
                verify: verify.clone(),
                undo: undo.clone(),
            },
            Body::Send { text, truncated } => ApprovalAsk::Send { text: text.clone(), truncated: *truncated, provider },
        };
        let (connection, tool) = (head.question.connection.clone(), head.question.tool.clone());
        let production = head.question.production;
        let queued = self
            .waiting
            .iter()
            .skip(1)
            .filter_map(|card| match &card.question.body {
                Body::Run { command, .. } => Some((card.question.tool.clone(), command.as_str().to_string())),
                Body::Send { .. } => None,
            })
            .collect();
        Some(ApprovalCard { id: head.id, connection, tool, production, ask, queued })
    }
}

#[cfg(test)]
mod tests;
