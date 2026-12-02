use std::sync::Arc;

use porthmos_agent::{CancelHandle, GateDecision, ResultGate, ReviewRequest};
use porthmos_audit::{Actor, Outcome};
use porthmos_broker::Tier;

use super::CoreResultGate;
use crate::engine::handlers::agent::testing::RecordingSink;

fn gate(tier: Option<Tier>, sink: &Arc<RecordingSink>) -> CoreResultGate {
    CoreResultGate::new(tier, sink.clone(), "web-1".to_string(), "prod".to_string())
}

async fn review(gate: &CoreResultGate, tool: &str, text: &str) -> GateDecision {
    let (_handle, cancel) = CancelHandle::new();
    gate.review(ReviewRequest { tool, text, truncated: false }, cancel).await
}

#[tokio::test]
async fn prod_withholds_and_audits() {
    let sink = Arc::new(RecordingSink::default());
    let decision = review(&gate(Some(Tier::Prod), &sink), "read_file", "hello world").await;
    assert_eq!(decision, GateDecision::Withhold);
    let entries = sink.entries();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor, Actor::Agent("assistant".to_string()));
    assert_eq!(entry.action, "result_review");
    assert_eq!(entry.outcome, Outcome::Declined);
    assert_eq!(entry.summary, "tool=read_file bytes=11");
    assert_eq!(entry.connection, "web-1");
    assert_eq!(entry.environment, "prod");
}

#[tokio::test]
async fn dev_and_staging_release_without_a_record() {
    for tier in [Tier::Dev, Tier::Staging] {
        let sink = Arc::new(RecordingSink::default());
        let decision = review(&gate(Some(tier), &sink), "read_file", "hello").await;
        assert_eq!(decision, GateDecision::Release, "{tier:?}");
        assert!(sink.log().is_empty(), "{tier:?}");
    }
}

#[tokio::test]
async fn an_unlabelled_host_releases() {
    let sink = Arc::new(RecordingSink::default());
    let decision = review(&gate(None, &sink), "read_file", "hello").await;
    assert_eq!(decision, GateDecision::Release);
    assert!(sink.log().is_empty());
}

#[tokio::test]
async fn an_audit_failure_still_withholds_on_prod() {
    let sink = Arc::new(RecordingSink::default());
    sink.fail_on(Outcome::Declined);
    let decision = review(&gate(Some(Tier::Prod), &sink), "read_file", "hello").await;
    assert_eq!(decision, GateDecision::Withhold);
    assert_eq!(sink.log(), vec!["audit:Declined".to_string()]);
    assert!(sink.entries().is_empty());
}

#[tokio::test]
async fn the_record_has_the_byte_count_not_the_text() {
    let sink = Arc::new(RecordingSink::default());
    let secret = ["pass", "word=", "Hunter", "2-", "Zq9"].concat();
    let text = format!("ένα {secret} two");
    let decision = review(&gate(Some(Tier::Prod), &sink), "read_file", &text).await;
    assert_eq!(decision, GateDecision::Withhold);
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
    review(&gate(Some(Tier::Prod), &sink), "read file\n", "hello").await;
    assert_eq!(sink.entries()[0].summary, "tool=(hidden) bytes=5");
}
