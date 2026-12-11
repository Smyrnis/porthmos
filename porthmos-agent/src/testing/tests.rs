use std::time::Duration;

use futures_util::FutureExt;
use serde_json::json;

use super::*;
use crate::{CancelHandle, FailureKind, GateDecision, ResultGate, ReviewRequest, ToolFailure, ToolHost, ToolText};

fn text(value: &str) -> ToolText {
    ToolText { text: value.into(), truncated: false, status: None, approval: None }
}

fn failure(kind: FailureKind) -> ToolFailure {
    ToolFailure { kind, message: "no".into(), approval: None }
}

#[tokio::test]
async fn fake_tool_host_records_calls_and_replays_results() {
    let host = FakeToolHost::new(Vec::new())
        .with_result("read_file", Ok(text("first")))
        .with_result("read_file", Err(failure(FailureKind::Denied)))
        .with_result("ls", Ok(text("listing")));
    let (_handle, token) = CancelHandle::new();

    assert_eq!(host.call("read_file", json!({"path": "/a"}), token.clone()).await, Ok(text("first")));
    assert_eq!(host.call("ls", json!({}), token.clone()).await, Ok(text("listing")));
    assert_eq!(host.call("read_file", json!({"path": "/b"}), token.clone()).await, Err(failure(FailureKind::Denied)));

    let calls = host.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], RecordedCall { name: "read_file".into(), arguments: json!({"path": "/a"}), cancelled: false });
    assert_eq!(calls[1].name, "ls");
    assert_eq!(calls[2].arguments, json!({"path": "/b"}));
}

#[tokio::test]
async fn fake_tool_host_fails_when_nothing_is_scripted() {
    let host = FakeToolHost::new(Vec::new());
    let (_handle, token) = CancelHandle::new();
    let error = host.call("ls", json!({}), token).await.unwrap_err();
    assert_eq!(error.kind, FailureKind::Failed);
    assert_eq!(host.calls().len(), 1);
}

#[tokio::test]
async fn fake_tool_host_lists_its_tools() {
    let tool = porthmos_provider::ToolDef { name: "ls".into(), description: "list".into(), schema: json!({}) };
    assert_eq!(FakeToolHost::new(vec![tool.clone()]).tools(), vec![tool]);
}

#[tokio::test]
async fn fake_tool_host_delay_ends_early_on_cancel_and_records_the_state() {
    let host =
        FakeToolHost::new(Vec::new()).with_result("slow", Ok(text("done"))).with_delay("slow", Duration::from_secs(30));
    let (handle, token) = CancelHandle::new();
    let canceller = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        handle.cancel();
    });
    let error = host.call("slow", json!({}), token).await.unwrap_err();
    canceller.await.unwrap();
    assert_eq!(error.kind, FailureKind::Cancelled);
    assert!(host.calls()[0].cancelled);
}

#[tokio::test]
async fn fake_tool_host_delay_then_replays_the_result() {
    let host = FakeToolHost::new(Vec::new())
        .with_result("slow", Ok(text("done")))
        .with_delay("slow", Duration::from_millis(10));
    let (_handle, token) = CancelHandle::new();
    assert_eq!(host.call("slow", json!({}), token).await, Ok(text("done")));
    assert!(!host.calls()[0].cancelled);
}

#[tokio::test]
async fn scripted_gate_returns_its_decision_and_records_reviews() {
    let gate = ScriptedGate::new(GateDecision::Withhold);
    let (_handle, token) = CancelHandle::new();
    let request = ReviewRequest { tool: "ls", text: "x", truncated: true };
    assert_eq!(gate.review(request, token).await, GateDecision::Withhold);
    assert_eq!(gate.reviews(), vec![RecordedReview { tool: "ls".into(), text: "x".into(), truncated: true }]);
}

#[tokio::test]
async fn scripted_gate_withholds_when_cancelled_while_waiting() {
    let gate = ScriptedGate::new(GateDecision::Release).with_delay(Duration::from_secs(30));
    let (handle, token) = CancelHandle::new();
    handle.cancel();
    let request = ReviewRequest { tool: "ls", text: "x", truncated: false };
    assert_eq!(gate.review(request, token).await, GateDecision::Withhold);
}

#[tokio::test]
async fn scripted_gate_delay_then_decides() {
    let gate = ScriptedGate::new(GateDecision::Release).with_delay(Duration::from_millis(10));
    let (_handle, token) = CancelHandle::new();
    let request = ReviewRequest { tool: "ls", text: "x", truncated: false };
    assert_eq!(gate.review(request, token).await, GateDecision::Release);
}

async fn both_ready<F: std::future::Future + Unpin>(mut pending: F, handle: &CancelHandle) -> F::Output {
    assert!((&mut pending).now_or_never().is_none());
    tokio::time::advance(Duration::from_millis(10)).await;
    handle.cancel();
    pending.now_or_never().expect("the delay and the cancel are both ready")
}

#[tokio::test(start_paused = true)]
async fn fake_tool_host_reports_the_cancel_when_the_delay_is_over_at_the_same_time() {
    for _ in 0..64 {
        let host = FakeToolHost::new(Vec::new())
            .with_result("slow", Ok(text("done")))
            .with_delay("slow", Duration::from_millis(10));
        let (handle, token) = CancelHandle::new();
        let outcome = both_ready(host.call("slow", json!({}), token), &handle).await;
        assert_eq!(outcome.unwrap_err().kind, FailureKind::Cancelled);
        assert!(host.calls()[0].cancelled);
    }
}

#[tokio::test(start_paused = true)]
async fn scripted_gate_withholds_when_the_delay_is_over_at_the_same_time_as_the_cancel() {
    for _ in 0..64 {
        let gate = ScriptedGate::new(GateDecision::Release).with_delay(Duration::from_millis(10));
        let (handle, token) = CancelHandle::new();
        let request = ReviewRequest { tool: "ls", text: "x", truncated: false };
        assert_eq!(both_ready(gate.review(request, token), &handle).await, GateDecision::Withhold);
    }
}

#[tokio::test]
async fn fake_tool_host_keeps_a_cancel_it_saw_when_the_call_began() {
    let host = FakeToolHost::new(Vec::new()).with_result("ls", Ok(text("done")));
    let (handle, token) = CancelHandle::new();
    handle.cancel();
    let _ = host.call("ls", json!({}), token).await;
    assert!(host.calls()[0].cancelled);
}
