use std::{collections::VecDeque, future::pending, time::Duration};

use porthmos_broker::{Consent, ConsentRequest};
use porthmos_provider::ProviderKind;
use porthmos_vfs::async_trait;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use crate::engine::{AgentId, ApprovalAsk, ApprovalCard, CardId, CardText, Internal};

pub(crate) const CARD_EXPIRY: Duration = Duration::from_secs(20 * 60);

pub(crate) enum Body {
    Run { command: CardText },
    Send { text: CardText, truncated: bool },
}

pub(crate) struct Question {
    pub(crate) connection: String,
    pub(crate) tool: String,
    pub(crate) body: Body,
}

#[derive(Clone)]
pub(crate) struct Approver {
    internal: UnboundedSender<Internal>,
    agent: AgentId,
    generation: u64,
    connection: String,
}

impl Approver {
    pub(crate) fn new(
        internal: UnboundedSender<Internal>, agent: AgentId, generation: u64, connection: String,
    ) -> Self {
        Self { internal, agent, generation, connection }
    }

    pub(crate) async fn ask(&self, tool: &str, body: Body) -> bool {
        let (reply, answer) = oneshot::channel();
        let question = Question { connection: self.connection.clone(), tool: tool.to_string(), body };
        let asked = Internal::AgentAsked { agent: self.agent, generation: self.generation, question, reply };
        let _ = self.internal.send(asked);
        match answer.await {
            Ok(allow) => allow,
            Err(_) => pending().await,
        }
    }
}

#[async_trait]
impl Consent for Approver {
    async fn ask(&self, request: &ConsentRequest) -> bool {
        let body = Body::Run { command: CardText::new(&request.command) };
        Approver::ask(self, &request.tool, body).await
    }
}

struct Waiting {
    id: CardId,
    question: Question,
    reply: oneshot::Sender<bool>,
}

#[derive(Default)]
pub(crate) struct Cards {
    waiting: VecDeque<Waiting>,
    closed: bool,
    timer: Option<oneshot::Sender<()>>,
}

impl Cards {
    pub(crate) fn push(&mut self, id: CardId, question: Question, reply: oneshot::Sender<bool>) -> bool {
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

    pub(crate) fn answer(&mut self, id: CardId, allow: bool) -> bool {
        if self.waiting.front().is_none_or(|head| head.id != id) {
            return false;
        }
        self.timer = None;
        if let Some(head) = self.waiting.pop_front() {
            let _ = head.reply.send(allow);
        }
        true
    }

    pub(crate) fn discard(&mut self) {
        self.closed = true;
        self.timer = None;
        self.waiting.clear();
    }

    pub(crate) fn head(&self, provider: ProviderKind) -> Option<ApprovalCard> {
        let head = self.waiting.front()?;
        let ask = match &head.question.body {
            Body::Run { command } => ApprovalAsk::Run { command: command.clone() },
            Body::Send { text, truncated } => ApprovalAsk::Send { text: text.clone(), truncated: *truncated, provider },
        };
        let (connection, tool) = (head.question.connection.clone(), head.question.tool.clone());
        Some(ApprovalCard { id: head.id, connection, tool, ask })
    }
}

#[cfg(test)]
mod tests;
