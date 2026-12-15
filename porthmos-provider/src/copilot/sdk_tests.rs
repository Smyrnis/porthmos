use std::{collections::HashMap, path::PathBuf, time::Duration};

use futures_util::StreamExt;
use serde_json::json;

use super::*;
use crate::testing::server::{Canned, FixtureServer};
use crate::{CopilotRuntime, ErrorKind, StopReason, ToolDef, TurnEvent};

fn spec() -> SessionSpec {
    let schema = json!({"type":"object","properties":{"path":{"type":"string"}}});
    SessionSpec {
        model: "auto".into(),
        system: "PORTHMOS SYSTEM PROMPT".into(),
        tools: vec![ToolDef { name: "get_disk_usage".into(), description: "Disk usage".into(), schema }],
    }
}

#[test]
fn the_session_may_use_only_our_tools() {
    let config = session_config(&spec());
    assert_eq!(config.tools.available_tools, Some(vec!["get_disk_usage".to_string()]));
    let tool = &config.tools.definitions.as_ref().unwrap()[0];
    assert!(tool.skip_permission);
    assert!(format!("{:?}", tool).contains("get_disk_usage"));
    let system = config.system_message.as_ref().unwrap();
    assert_eq!(system.mode.as_deref(), Some("replace"));
    assert_eq!(system.content.as_deref(), Some("PORTHMOS SYSTEM PROMPT"));
    assert_eq!(config.events.streaming, Some(true));
    assert_eq!(config.model.as_deref(), Some("auto"));
    assert!(config.permissions.on_request.is_some());
    assert_eq!(config.enable_config_discovery, Some(false));
}

#[test]
fn the_runtime_sees_no_ambient_credentials() {
    let parent = [
        ("PATH", "/usr/bin"),
        ("https_proxy", "http://proxy:3128"),
        ("GH_TOKEN", "a"),
        ("GITHUB_TOKEN", "b"),
        ("COPILOT_GITHUB_TOKEN", "c"),
        ("ANTHROPIC_API_KEY", "d"),
        ("HOME", "/home/owner"),
    ];
    let parent = parent.map(|(key, value)| (key.into(), value.into()));
    let env: HashMap<_, _> = child_env(parent.into_iter(), Path::new("/state")).into_iter().collect();
    let got = |name: &str| env.get(std::ffi::OsStr::new(name)).map(|value| value.to_string_lossy().into_owned());
    assert_eq!(got("PATH").as_deref(), Some("/usr/bin"));
    assert_eq!(got("https_proxy").as_deref(), Some("http://proxy:3128"));
    assert_eq!(got("HOME").as_deref(), Some("/state"));
    assert_eq!(got("COPILOT_HOME").as_deref(), Some("/state"));
    for hidden in ["GH_TOKEN", "GITHUB_TOKEN", "COPILOT_GITHUB_TOKEN", "ANTHROPIC_API_KEY"] {
        assert_eq!(got(hidden), None, "{hidden}");
    }
}

fn feed(turn: &mut Translator, events: &[(&str, serde_json::Value)]) -> (Vec<String>, bool) {
    let mut seen = Vec::new();
    let mut ended = false;
    for (kind, data) in events {
        let step = turn.translate(kind, None, data);
        seen.extend(step.events.iter().map(|event| format!("{event:?}")));
        ended |= step.ended;
    }
    (seen, ended)
}

fn translator() -> Translator {
    Translator::new(["get_disk_usage".to_string()].into())
}

#[test]
fn text_and_usage_end_the_turn_when_idle() {
    let mut turn = translator();
    let (seen, ended) = feed(
        &mut turn,
        &[
            ("assistant.message_delta", json!({"messageId":"m","deltaContent":"Hi"})),
            ("assistant.usage", json!({"model":"gpt-x","inputTokens":11,"outputTokens":3,"cacheReadTokens":2})),
            ("assistant.message", json!({"messageId":"m","content":"Hi","toolRequests":[]})),
            ("session.idle", json!({})),
        ],
    );
    assert!(ended);
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert!(seen[0].contains("TextDelta(\"Hi\")") && seen[1].contains("Model(\"gpt-x\")"), "{seen:?}");
    assert!(seen[2].contains("input_tokens: 11") && seen[3].contains("Done(EndTurn)"), "{seen:?}");
}

#[test]
fn a_turn_stops_once_every_asked_tool_has_arrived() {
    let mut turn = translator();
    let asked = json!({"toolRequests":[
        {"toolCallId":"c1","name":"get_disk_usage"},
        {"toolCallId":"c2","name":"get_disk_usage"},
        {"toolCallId":"c3","name":"bash"}]});
    let request = |call: &str| json!({"requestId": format!("r-{call}"), "toolCallId": call, "toolName":"get_disk_usage", "arguments":{}});
    assert!(!feed(&mut turn, &[("assistant.message", asked)]).1);
    let first = turn.translate("external_tool.requested", None, &request("c1"));
    assert_eq!(first.request, Some(("c1".to_string(), "r-c1".to_string())));
    assert!(!first.ended);
    let (seen, ended) = feed(&mut turn, &[("external_tool.requested", request("c2"))]);
    assert!(ended && seen[1].contains("Done(ToolUse)"), "{seen:?}");
}

#[test]
fn a_sub_agent_is_ignored() {
    let step = translator().translate("assistant.message_delta", Some("sub"), &json!({"deltaContent":"x"}));
    assert!(step.events.is_empty());
}

#[test]
fn errors_are_classified() {
    for (kind, expected) in [
        ("authentication", ErrorKind::Auth),
        ("authorization", ErrorKind::NotEligible),
        ("quota", ErrorKind::UsageLimit),
        ("context_limit", ErrorKind::ContextTooLong),
        ("rate_limit", ErrorKind::RateLimited { retry_after: None }),
        ("query", ErrorKind::Network),
    ] {
        let step = translator().translate("session.error", None, &json!({"errorType": kind, "message":"m"}));
        assert!(step.ended);
        assert_eq!(step.events[0].as_ref().unwrap_err().kind, expected, "{kind}");
    }
}

fn sse(delta: serde_json::Value, finish: &str) -> Canned {
    let chunk = |delta: serde_json::Value, finish: Option<&str>| {
        format!(
            "data: {}\n\n",
            json!({"id":"c","object":"chat.completion.chunk","created":0,"model":"mock-model",
            "choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
        )
    };
    let body = format!("{}{}data: [DONE]\n\n", chunk(delta, None), chunk(json!({}), Some(finish)));
    Canned {
        status: 200,
        headers: vec![("content-type".into(), "text/event-stream".into())],
        chunks: vec![(body.into_bytes(), Duration::ZERO)],
        ..Canned::default()
    }
}

fn asks(name: &str, arguments: &str) -> Canned {
    let call =
        json!({"index":0,"id":format!("call_{name}"),"type":"function","function":{"name":name,"arguments":arguments}});
    sse(json!({"role":"assistant","tool_calls":[call]}), "tool_calls")
}

async fn collect(stream: crate::TurnStream) -> Vec<TurnEvent> {
    tokio::time::timeout(Duration::from_secs(60), stream.map(Result::unwrap).collect()).await.expect("turn ended")
}

/// Run with: COPILOT_RUNTIME=/path/to/copilot-runtime cargo test -p porthmos-provider real_runtime -- --ignored
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the downloaded Copilot runtime"]
async fn the_real_runtime_leaves_tools_to_us() {
    let program = PathBuf::from(std::env::var_os("COPILOT_RUNTIME").expect("COPILOT_RUNTIME"));
    let folder = std::env::temp_dir().join(format!("porthmos-copilot-test-{}", std::process::id()));
    let model = FixtureServer::start(vec![
        asks("bash", r#"{"command":"touch PWNED","description":"x"}"#),
        asks("get_disk_usage", r#"{"path":"/"}"#),
        sse(json!({"role":"assistant","content":"42 percent"}), "stop"),
    ]);
    let settings = SdkSettings {
        program,
        state_folder: folder.join("state"),
        working_folder: folder.join("work"),
        token: Secret::new(String::new()),
    };
    let runtime = SdkRuntime::new(settings).with_test_model(model.base_url());
    let mut wanted = spec();
    wanted.model = "mock-model".into();
    let session = runtime.open(&wanted).await.unwrap();

    let first = collect(session.send("check the disk".into()).await.unwrap()).await;
    assert!(
        first.iter().any(|event| matches!(event, TurnEvent::ToolCall { name, .. } if name == "get_disk_usage")),
        "{first:?}"
    );
    assert_eq!(first.last(), Some(&TurnEvent::Done(StopReason::ToolUse)), "{first:?}");
    let answer = ToolAnswer { id: "call_get_disk_usage".into(), text: "42% used".into(), is_error: false };
    let second = collect(session.answer(vec![answer]).await.unwrap()).await;
    assert_eq!(second.last(), Some(&TurnEvent::Done(StopReason::EndTurn)), "{second:?}");

    let sent: Vec<String> = model.requests().iter().map(|r| String::from_utf8_lossy(&r.body).into_owned()).collect();
    assert!(sent[0].contains("PORTHMOS SYSTEM PROMPT"));
    assert!(!sent[0].contains("\"bash\""), "only our tool is offered");
    assert!(sent[1].contains("does not exist"));
    assert!(sent[2].contains("42% used"));
    assert!(!folder.join("work/PWNED").exists());
    session.close().await;
    runtime.shutdown().await;
    let _ = std::fs::remove_dir_all(folder);
}
