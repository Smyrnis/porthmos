use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures_util::{StreamExt, stream};
use serde_json::json;

use super::*;
use crate::{Block, ErrorKind, Message, Role, StopReason};

#[derive(Default)]
struct Log {
    calls: Vec<String>,
    scripts: std::collections::VecDeque<Vec<TurnEvent>>,
    dead: bool,
    opened: usize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Log>>);

impl Fake {
    fn script(&self, events: Vec<TurnEvent>) {
        self.0.lock().unwrap().scripts.push_back(events);
    }
    fn calls(&self) -> Vec<String> {
        self.0.lock().unwrap().calls.clone()
    }
    fn note(&self, call: String) {
        self.0.lock().unwrap().calls.push(call);
    }
    fn next(&self) -> TurnStream {
        let events =
            self.0.lock().unwrap().scripts.pop_front().unwrap_or_else(|| vec![TurnEvent::Done(StopReason::EndTurn)]);
        Box::pin(stream::iter(events.into_iter().map(Ok)))
    }
}

struct FakeSession(Fake, usize);

#[async_trait]
impl CopilotRuntime for Fake {
    async fn open(&self, _: &SessionSpec) -> Result<Box<dyn CopilotSession>, ProviderError> {
        let number = {
            let mut log = self.0.lock().unwrap();
            log.opened += 1;
            log.opened
        };
        self.note(format!("open {number}"));
        Ok(Box::new(FakeSession(self.clone(), number)))
    }
    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl CopilotSession for FakeSession {
    async fn send(&self, text: String) -> Result<TurnStream, ProviderError> {
        if std::mem::take(&mut self.0.0.lock().unwrap().dead) {
            return Err(ProviderError::new(ErrorKind::Network, None, "gone"));
        }
        self.0.note(format!("send {} {text}", self.1));
        Ok(self.0.next())
    }
    async fn answer(&self, answers: Vec<ToolAnswer>) -> Result<TurnStream, ProviderError> {
        if std::mem::take(&mut self.0.0.lock().unwrap().dead) {
            return Err(ProviderError::new(ErrorKind::Network, None, "gone"));
        }
        let listed: Vec<String> = answers.iter().map(|a| format!("{}={}:{}", a.id, a.text, a.is_error)).collect();
        self.0.note(format!("answer {} {}", self.1, listed.join(",")));
        Ok(self.0.next())
    }
    async fn close(&self) {
        self.0.note(format!("close {}", self.1));
    }
}

fn setup() -> (Fake, CopilotProvider) {
    let fake = Fake::default();
    let sessions = Arc::new(CopilotSessions::new(Arc::new(fake.clone())));
    (fake, CopilotProvider::new(sessions))
}

fn request(messages: Vec<Message>) -> TurnRequest {
    TurnRequest { model: "auto".into(), system: "sys".into(), messages, tools: Vec::new(), max_output_tokens: 100 }
}

async fn run(provider: &CopilotProvider, request: TurnRequest) -> Vec<TurnEvent> {
    provider.turn(request).await.unwrap().map(Result::unwrap).collect().await
}

fn call(id: &str) -> TurnEvent {
    TurnEvent::ToolCall { id: id.into(), name: "disk".into(), arguments: json!({}) }
}

fn assistant_calls(ids: &[&str]) -> Message {
    let content = ids.iter().map(|id| Block::ToolUse { id: (*id).into(), name: "disk".into(), arguments: json!({}) });
    Message { role: Role::Assistant, content: content.collect() }
}

fn results(pairs: &[(&str, &str)]) -> Message {
    let content =
        pairs.iter().map(|(id, text)| Block::ToolResult { id: (*id).into(), text: (*text).into(), is_error: false });
    Message { role: Role::User, content: content.collect() }
}

fn said(text: &str) -> Message {
    Message { role: Role::Assistant, content: vec![Block::Text(text.into())] }
}

async fn settle() {
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
}

/// Runs a first turn that leaves `ids` pending, and returns its request messages.
async fn pending(fake: &Fake, provider: &CopilotProvider, ids: &[&str]) -> Vec<Message> {
    let mut events: Vec<TurnEvent> = ids.iter().map(|id| call(id)).collect();
    events.push(TurnEvent::Done(StopReason::ToolUse));
    fake.script(events);
    let messages = vec![Message::user_text("check the disk")];
    run(provider, request(messages.clone())).await;
    messages
}

#[tokio::test]
async fn tool_results_are_answered_on_the_same_session() {
    let (fake, provider) = setup();
    let mut messages = pending(&fake, &provider, &["c1"]).await;
    messages.extend([assistant_calls(&["c1"]), results(&[("c1", "42%")])]);
    run(&provider, request(messages)).await;
    assert_eq!(fake.calls(), ["open 1", "send 1 check the disk", "answer 1 c1=42%:false"]);
}

#[tokio::test]
async fn two_pending_calls_are_answered_together() {
    let (fake, provider) = setup();
    let mut messages = pending(&fake, &provider, &["c1", "c2"]).await;
    messages.extend([assistant_calls(&["c1", "c2"]), results(&[("c2", "b"), ("c1", "a")])]);
    run(&provider, request(messages)).await;
    assert_eq!(fake.calls()[2], "answer 1 c2=b:false,c1=a:false");
}

#[tokio::test]
async fn a_follow_up_message_uses_the_same_session() {
    let (fake, provider) = setup();
    let mut messages = vec![Message::user_text("hi")];
    run(&provider, request(messages.clone())).await;
    messages.extend([said("hello"), Message::user_text("again")]);
    run(&provider, request(messages)).await;
    assert_eq!(fake.calls(), ["open 1", "send 1 hi", "send 1 again"]);
}

#[tokio::test]
async fn changed_history_opens_a_new_session_with_a_transcript() {
    let (fake, provider) = setup();
    pending(&fake, &provider, &["c1"]).await;
    let compacted = vec![Message::user_text("summary of before"), assistant_calls(&["c1"]), results(&[("c1", "42%")])];
    run(&provider, request(compacted)).await;
    let calls = fake.calls();
    assert_eq!(calls[2], "open 2");
    assert!(calls[3].starts_with("send 2 "));
    for part in ["summary of before", "disk", "[tool result]", "42%"] {
        assert!(calls[3].contains(part), "{part} missing in {}", calls[3]);
    }
}

#[tokio::test]
async fn a_changed_model_or_tool_list_opens_a_new_session() {
    let (fake, provider) = setup();
    let mut messages = vec![Message::user_text("hi")];
    run(&provider, request(messages.clone())).await;
    messages.extend([said("hello"), Message::user_text("again")]);
    let mut other = request(messages);
    other.model = "other".into();
    run(&provider, other).await;
    assert_eq!(fake.calls()[2], "open 2");
}

#[tokio::test]
async fn a_stopped_turn_is_not_answered_later() {
    let (fake, provider) = setup();
    fake.script(vec![call("c1"), TurnEvent::Done(StopReason::ToolUse)]);
    let mut messages = vec![Message::user_text("check")];
    let mut stream = provider.turn(request(messages.clone())).await.unwrap();
    stream.next().await;
    drop(stream);
    settle().await;
    messages.extend([assistant_calls(&["c1"]), results(&[("c1", "42%")])]);
    run(&provider, request(messages)).await;
    let calls = fake.calls();
    assert!(calls.contains(&"close 1".to_string()), "{calls:?}");
    assert!(!calls.iter().any(|call| call.starts_with("answer")), "{calls:?}");
}

#[tokio::test]
async fn results_that_miss_a_pending_call_open_a_new_session() {
    let (fake, provider) = setup();
    let mut messages = pending(&fake, &provider, &["c1", "c2"]).await;
    messages.extend([assistant_calls(&["c1", "c2"]), results(&[("c1", "a")])]);
    run(&provider, request(messages)).await;
    let calls = fake.calls();
    assert_eq!(calls[2..4], ["close 1".to_string(), "open 2".to_string()]);
}

#[tokio::test]
async fn a_dead_session_is_replaced() {
    let (fake, provider) = setup();
    let mut messages = vec![Message::user_text("hi")];
    run(&provider, request(messages.clone())).await;
    fake.0.lock().unwrap().dead = true;
    messages.extend([said("hello"), Message::user_text("again")]);
    run(&provider, request(messages)).await;
    let calls = fake.calls();
    assert_eq!(calls[2..4], ["close 1".to_string(), "open 2".to_string()]);
    assert!(calls[4].starts_with("send 2 ") && calls[4].contains("again"));
}

#[tokio::test]
async fn only_eight_sessions_are_kept() {
    let (fake, provider) = setup();
    for number in 0..9 {
        run(&provider, request(vec![Message::user_text(&format!("chat {number}"))])).await;
    }
    settle().await;
    assert!(fake.calls().contains(&"close 1".to_string()));
    assert_eq!(fake.calls().iter().filter(|call| call.starts_with("close")).count(), 1);
}
