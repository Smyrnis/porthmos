use std::sync::Mutex;

use porthmos_vfs::async_trait;
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelWay {
    Local,
    Socks,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelRequest {
    pub name: String,
    pub way: TunnelWay,
    pub listen_port: u16,
    pub target: Option<(String, u16)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeskRequest {
    Upload { file: String, folder: String },
    Download { file: String },
    Tunnels,
    OpenTunnel(TunnelRequest),
}

#[async_trait]
pub trait Desk: Send + Sync {
    async fn perform(&self, request: DeskRequest) -> Result<String, String>;
}

/// What the agent's desk asks of the tunnels feature, with the way to answer. The feature is addressed by id, so
/// the engine and the feature share this type without either naming the other.
#[derive(Debug)]
pub struct TunnelDesk {
    pub connection: String,
    pub action: TunnelDeskAction,
    reply: Mutex<Option<oneshot::Sender<Result<String, String>>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelDeskAction {
    List,
    Open(TunnelRequest),
}

impl TunnelDesk {
    pub fn new(connection: String, action: TunnelDeskAction, reply: oneshot::Sender<Result<String, String>>) -> Self {
        Self { connection, action, reply: Mutex::new(Some(reply)) }
    }

    /// Answers the agent. A second answer is ignored.
    pub fn answer(&self, result: Result<String, String>) {
        let reply = self.reply.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(reply) = reply {
            let _ = reply.send(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_desk_answers_once() {
        let (reply, answer) = oneshot::channel();
        let ask = TunnelDesk::new("web".to_string(), TunnelDeskAction::List, reply);
        ask.answer(Ok("first".to_string()));
        ask.answer(Ok("second".to_string()));
        assert_eq!(answer.await.unwrap(), Ok("first".to_string()));
    }
}
