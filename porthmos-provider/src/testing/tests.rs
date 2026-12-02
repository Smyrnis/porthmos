use std::time::{Duration, Instant};

use futures_util::StreamExt;

use super::*;
use crate::{ErrorKind, Message, StopReason, TurnEvent, TurnRequest, Usage};

fn request(text: &str) -> TurnRequest {
    TurnRequest {
        model: "m".into(),
        system: "s".into(),
        messages: vec![Message::user_text(text)],
        tools: Vec::new(),
        max_output_tokens: 100,
    }
}

async fn drain(provider: &ScriptedProvider, text: &str) -> Vec<Result<TurnEvent, ProviderError>> {
    provider.turn(request(text)).await.unwrap().collect().await
}

fn text_then_done(text: &str) -> Script {
    Script::new(vec![Ok(TurnEvent::TextDelta(text.into())), Ok(TurnEvent::Done(StopReason::EndTurn))])
}

#[tokio::test]
async fn scripted_provider_replays_scripts_in_order_and_records_requests() {
    let provider = ScriptedProvider::new(
        ProviderKind::OpenAi,
        Locality::Local,
        vec![text_then_done("one"), text_then_done("two")],
    );
    assert_eq!(provider.kind(), ProviderKind::OpenAi);
    assert_eq!(provider.locality(), Locality::Local);
    assert_eq!(provider.turn_count(), 0);

    let first = drain(&provider, "a").await;
    let second = drain(&provider, "b").await;

    assert_eq!(first[0], Ok(TurnEvent::TextDelta("one".into())));
    assert_eq!(second[0], Ok(TurnEvent::TextDelta("two".into())));
    assert_eq!(second[1], Ok(TurnEvent::Done(StopReason::EndTurn)));
    assert_eq!(provider.turn_count(), 2);
    assert_eq!(provider.requests(), vec![request("a"), request("b")]);
}

#[tokio::test]
async fn scripted_provider_errors_when_scripts_run_out() {
    let provider = ScriptedProvider::new(ProviderKind::Anthropic, Locality::Cloud, vec![text_then_done("only")]);
    drain(&provider, "a").await;

    let error = provider.turn(request("b")).await.err().expect("no script left");

    assert_eq!(error.kind, ErrorKind::Protocol);
    assert_eq!(provider.turn_count(), 2);
    assert_eq!(provider.requests().len(), 2);
}

#[tokio::test]
async fn scripted_provider_passes_stream_errors_through_in_position() {
    let failure = ProviderError::new(ErrorKind::Overloaded, Some(529), "busy");
    let provider = ScriptedProvider::new(
        ProviderKind::Anthropic,
        Locality::Cloud,
        vec![Script::new(vec![
            Ok(TurnEvent::Usage(Usage { input_tokens: 5, output_tokens: 1, cached_input_tokens: 2 })),
            Err(failure.clone()),
        ])],
    );

    let events = drain(&provider, "a").await;

    assert_eq!(events.len(), 2);
    assert_eq!(events[1], Err(failure));
}

#[tokio::test]
async fn scripted_provider_waits_the_delay_before_each_event() {
    let delay = Duration::from_millis(40);
    let provider =
        ScriptedProvider::new(ProviderKind::Anthropic, Locality::Cloud, vec![text_then_done("slow").with_delay(delay)]);
    let started = Instant::now();

    let events = drain(&provider, "a").await;

    assert_eq!(events.len(), 2);
    assert!(started.elapsed() >= delay * 2);
}

#[tokio::test]
async fn scripted_provider_lists_no_models() {
    let provider = ScriptedProvider::new(ProviderKind::Anthropic, Locality::Cloud, Vec::new());
    assert_eq!(provider.models().await, Ok(Vec::new()));
}

#[tokio::test]
async fn scripted_provider_clones_share_one_script_queue() {
    let provider = ScriptedProvider::new(
        ProviderKind::Anthropic,
        Locality::Cloud,
        vec![text_then_done("one"), text_then_done("two")],
    );
    let clone = provider.clone();
    drain(&provider, "a").await;
    let second = drain(&clone, "b").await;
    assert_eq!(second[0], Ok(TurnEvent::TextDelta("two".into())));
    assert_eq!(provider.turn_count(), 2);
}
