use std::sync::Arc;

use porthmos_agent::{CancelHandle, GateDecision, ResultGate, ReviewRequest};
use porthmos_audit::{Actor, Outcome};
use porthmos_broker::{ConsentAnswer, Mode, Tier};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use super::CoreResultGate;
use crate::engine::{
    Internal,
    handlers::agent::{
        approval::{Approver, Body},
        testing::RecordingSink,
    },
};

fn gate(tier: Option<Tier>, sink: &Arc<RecordingSink>) -> (Arc<CoreResultGate>, UnboundedReceiver<Internal>) {
    let (internal, asked) = mpsc::unbounded_channel();
    let approver = Approver::new(internal, 1, 1, "web-1".to_string(), true, "me".to_string());
    (
        Arc::new(CoreResultGate::new(
            tier,
            Mode::Auto,
            sink.clone(),
            "web-1".to_string(),
            "prod".to_string(),
            approver,
        )),
        asked,
    )
}

async fn review(gate: &CoreResultGate, tool: &str, text: &str) -> GateDecision {
    let (_handle, cancel) = CancelHandle::new();
    gate.review(ReviewRequest { tool, text, truncated: true }, cancel).await
}

async fn answered(sink: &Arc<RecordingSink>, tool: &str, text: &str, allow: bool) -> GateDecision {
    let (gate, mut asked) = gate(Some(Tier::Prod), sink);
    let owner = async {
        let Some(Internal::AgentAsked { question, reply, .. }) = asked.recv().await else {
            panic!("a question");
        };
        assert_eq!((question.connection.as_str(), question.tool.as_str()), ("web-1", tool));
        let Body::Send { text: shown, truncated: true } = question.body else {
            panic!("a send question");
        };
        assert_eq!(shown.as_str(), text);
        let said = if allow { ConsentAnswer::Approved } else { ConsentAnswer::Declined };
        reply.send(said).unwrap();
    };
    tokio::join!(review(&gate, tool, text), owner).0
}

#[tokio::test]
async fn an_approved_result_is_recorded_before_it_is_released() {
    let sink = Arc::new(RecordingSink::default());

    assert_eq!(answered(&sink, "read_file", "hello world", true).await, GateDecision::Release);

    let entries = sink.entries();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor, Actor::Agent("assistant".to_string()));
    assert_eq!((entry.action.as_str(), entry.outcome), ("result_review", Outcome::Approved));
    assert_eq!(entry.summary, "tool=read_file bytes=11");
    assert_eq!((entry.connection.as_str(), entry.environment.as_str()), ("web-1", "prod"));
}

#[tokio::test]
async fn a_withheld_result_is_recorded_as_declined() {
    let sink = Arc::new(RecordingSink::default());

    assert_eq!(answered(&sink, "read_file", "hello", false).await, GateDecision::Withhold);

    assert_eq!(sink.log(), ["audit:Declined"]);
}

#[tokio::test]
async fn an_approval_that_cannot_be_recorded_withholds() {
    let sink = Arc::new(RecordingSink::default());
    sink.fail_on(Outcome::Approved);

    assert_eq!(answered(&sink, "read_file", "hello", true).await, GateDecision::Withhold);

    assert!(sink.entries().is_empty());
}

#[tokio::test]
async fn a_gate_dropped_while_waiting_records_declined() {
    let sink = Arc::new(RecordingSink::default());
    let (gate, mut asked) = gate(Some(Tier::Prod), &sink);
    let waiting = tokio::spawn(async move { review(&gate, "read_file", "hello").await });
    let question = asked.recv().await.expect("a question");

    waiting.abort();
    assert!(waiting.await.is_err());
    drop(question);

    assert_eq!(sink.log(), ["audit:Declined"]);
}

#[tokio::test(start_paused = true)]
async fn a_discarded_question_is_never_answered() {
    let sink = Arc::new(RecordingSink::default());
    let (gate, mut asked) = gate(Some(Tier::Prod), &sink);
    let waiting = tokio::spawn(async move { review(&gate, "read_file", "hello").await });
    drop(asked.recv().await.expect("a question"));

    tokio::time::sleep(std::time::Duration::from_secs(24 * 3600)).await;

    assert!(!waiting.is_finished());
    assert!(sink.log().is_empty());
}

#[tokio::test]
async fn other_tiers_release_without_asking() {
    for tier in [None, Some(Tier::Dev), Some(Tier::Staging)] {
        let sink = Arc::new(RecordingSink::default());
        let (gate, mut asked) = gate(tier, &sink);

        assert_eq!(review(&gate, "read_file", "hello").await, GateDecision::Release, "{tier:?}");

        assert!(sink.log().is_empty() && asked.try_recv().is_err(), "{tier:?}");
    }
}

#[tokio::test]
async fn the_record_has_the_byte_count_not_the_text() {
    let sink = Arc::new(RecordingSink::default());
    let secret = ["pass", "word=", "Hunter", "2-", "Zq9"].concat();
    let text = format!("ένα {secret} two");

    answered(&sink, "read_file", &text, true).await;

    let entries = sink.entries();
    assert_eq!(entries[0].summary, format!("tool=read_file bytes={}", text.len()));
    let recorded = format!("{entries:?}");
    for fragment in ["Hunter", "Zq9", "ένα", "two"] {
        assert!(!recorded.contains(fragment), "{fragment}");
    }
}

#[tokio::test]
async fn a_tool_name_that_is_not_plain_is_hidden_in_the_record() {
    let sink = Arc::new(RecordingSink::default());

    answered(&sink, "read file\n", "hello", false).await;

    assert_eq!(sink.entries()[0].summary, "tool=(hidden) bytes=5");
}
