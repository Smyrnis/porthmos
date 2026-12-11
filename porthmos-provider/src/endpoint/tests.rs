use std::{process::Command, time::Duration};

use super::*;
use crate::testing::server::{Canned, FixtureServer};

fn ok_reply() -> Canned {
    Canned { status: 200, chunks: vec![(b"{}".to_vec(), Duration::ZERO)], ..Canned::default() }
}

fn parsed(text: &str) -> Result<Address, AddressError> {
    Address::parse(text)
}

#[test]
fn plain_http_is_only_for_this_computer() {
    for text in [
        "http://localhost:11434",
        "http://LocalHost:1234",
        "http://127.0.0.1:8080",
        "http://127.5.5.5",
        "http://[::1]:11434",
        "https://localhost",
    ] {
        let address = parsed(text).expect(text);
        assert!(address.is_this_computer(), "{text}");
    }
    for text in [
        "http://192.168.1.5:11434",
        "http://10.0.0.1",
        "http://0.0.0.0:11434",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example",
        "http://example.com/v1",
        "http://[fe80::1]",
        "http://localhost.",
    ] {
        assert_eq!(parsed(text), Err(AddressError::PlainHttp), "{text}");
    }
    let remote = parsed("https://llm.example/v1/").unwrap();
    assert!(!remote.is_this_computer());
    assert_eq!(remote.as_str(), "https://llm.example/v1");
}

#[test]
fn user_names_queries_and_fragments_are_refused() {
    for text in ["https://user@llm.example", "https://user:secret@llm.example", "http://a:b@localhost:1"] {
        assert_eq!(parsed(text), Err(AddressError::Credentials), "{text}");
    }
    for text in ["https://llm.example/v1?key=secret", "https://llm.example/#x", "http://localhost?"] {
        assert_eq!(parsed(text), Err(AddressError::QueryOrFragment), "{text}");
    }
    for text in ["ftp://localhost", "file:///etc/passwd", "ws://localhost"] {
        assert_eq!(parsed(text), Err(AddressError::Scheme), "{text}");
    }
    for text in ["", "   ", "localhost:11434", "not an address", "http://"] {
        assert!(parsed(text).is_err(), "{text:?}");
    }
    let long = format!("https://llm.example/{}", "a".repeat(2048));
    assert_eq!(parsed(&long), Err(AddressError::Invalid));
}

#[test]
fn the_origin_leaves_out_the_path_and_joins_stay_under_the_address() {
    let address = parsed("  HTTPS://LLM.example:443/openai/v1/  ").unwrap();
    assert_eq!(address.origin(), "https://llm.example");
    assert_eq!(address.join("/models"), "https://llm.example/openai/v1/models");
    assert_eq!(parsed("http://localhost:11434").unwrap().origin(), "http://localhost:11434");
    assert_eq!(parsed("http://localhost:11434").unwrap().join("/api/tags"), "http://localhost:11434/api/tags");
}

#[test]
fn locality_needs_this_computer_and_the_owners_word() {
    let here = parsed("http://localhost:11434").unwrap();
    let there = parsed("https://llm.example").unwrap();
    let endpoint =
        |address: &Address, runs_here| Endpoint { address: address.clone(), runs_here, context_window: 16_384 };

    assert_eq!(endpoint(&here, true).locality(), Locality::Local);
    assert_eq!(endpoint(&here, false).locality(), Locality::Cloud);
    assert_eq!(endpoint(&there, true).locality(), Locality::Cloud);
    assert_eq!(endpoint(&there, false).locality(), Locality::Cloud);
}

const TARGET_VARIABLE: &str = "PORTHMOS_TEST_PROXY_TARGET";

#[tokio::test]
#[ignore = "run by requests_to_this_computer_ignore_the_proxy with a proxy set"]
async fn proxy_probe() {
    let target = std::env::var(TARGET_VARIABLE).expect("a target");
    let timeouts = Timeouts::default();
    let direct = client_for(&parsed(&target).unwrap(), &timeouts).unwrap();
    let general = crate::client(&timeouts).unwrap();

    direct.get(format!("{target}/direct")).send().await.expect("the direct request");
    let _ = general.get(format!("{target}/general")).send().await;
}

#[tokio::test]
async fn requests_to_this_computer_ignore_the_proxy() {
    let server = FixtureServer::start(vec![ok_reply()]);
    let proxy = FixtureServer::start(vec![ok_reply()]);
    let test_binary = std::env::current_exe().unwrap();
    let (target, proxy_url) = (server.base_url(), proxy.base_url());

    let output = tokio::task::spawn_blocking(move || {
        Command::new(test_binary)
            .args(["--exact", "endpoint::tests::proxy_probe", "--ignored", "--nocapture"])
            .env(TARGET_VARIABLE, target)
            .env("HTTP_PROXY", &proxy_url)
            .env("http_proxy", &proxy_url)
            .env("ALL_PROXY", &proxy_url)
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .output()
            .unwrap()
    })
    .await
    .unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    let direct: Vec<String> = server.requests().iter().map(|request| request.path.clone()).collect();
    assert_eq!(direct, ["/direct"]);
    let proxied: Vec<String> = proxy.requests().iter().map(|request| request.path.clone()).collect();
    assert!(proxied.iter().all(|path| !path.contains("direct")), "{proxied:?}");
    assert!(proxied.iter().any(|path| path.contains("general")), "the proxy trap never fired: {proxied:?}");
}

#[test]
fn the_name_localhost_is_never_asked_of_the_resolver() {
    for text in ["http://localhost:11434", "http://LocalHost:1234/v1", "https://localhost"] {
        let pinned = parsed(text).unwrap().pinned().expect(text);
        assert!(pinned.iter().all(|address| address.ip().is_loopback() && address.port() == 0), "{text}");
    }
    for text in ["http://127.0.0.1:8080", "http://[::1]:1", "https://llm.example", "https://localhost.example"] {
        assert_eq!(parsed(text).unwrap().pinned(), None, "{text}");
    }
}

#[tokio::test]
async fn localhost_still_reaches_a_server_on_this_computer() {
    let server = FixtureServer::start(vec![ok_reply()]);
    let target = server.base_url().replace("127.0.0.1", "localhost");
    let client = client_for(&parsed(&target).unwrap(), &Timeouts::default()).unwrap();

    client.get(format!("{target}/named")).send().await.expect("the request");

    assert_eq!(server.requests()[0].path, "/named");
}
