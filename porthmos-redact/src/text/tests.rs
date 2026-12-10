use std::time::{Duration, Instant};

use super::*;

fn token_of(prefix: &str, filler: char, count: usize) -> String {
    format!("{prefix}{}", filler.to_string().repeat(count))
}

fn pem_edge(edge: &str, flavour: &str) -> String {
    format!("-----{edge} {flavour}{}-----", ["PRI", "VATE KEY"].concat())
}

fn pem_block(flavour: &str, body: &str) -> String {
    format!("{}\n{body}\n{}", pem_edge("BEGIN", flavour), pem_edge("END", flavour))
}

fn private_key() -> String {
    pem_block("RSA ", "MIIEowIBAAKCAQEAfakefakefake\nabcdefghijklmnop")
}

fn jwt() -> String {
    ["ey", "Jaaaaaaaaaaaa.", "ey", "Jbbbbbbbbbbbb.", "cccccccccccccccccccc"].concat()
}

fn aws_key() -> String {
    ["AK", "IAABCDEFGHIJKLMNOP"].concat()
}

fn slack_token() -> String {
    ["xo", "xb-1234567890-abcdefghij"].concat()
}

fn positives() -> Vec<(&'static str, String, String)> {
    vec![
        ("private_key", format!("before\n{}\nafter", private_key()), "MIIEowIBAAKCAQEAfakefakefake".into()),
        ("auth_header", "curl -H \"Authorization: Bearer abc.def.ghi\" https://x".into(), "abc.def.ghi".into()),
        ("auth_header", "Cookie: session=abc123; theme=dark".into(), "abc123".into()),
        ("auth_header", "Set-Cookie: sid=zzz999; HttpOnly".into(), "zzz999".into()),
        ("auth_header", "Proxy-Authorization: Basic dXNlcjpwYXNz".into(), "dXNlcjpwYXNz".into()),
        ("secret_value", "DB_PASSWORD=hunter2".into(), "hunter2".into()),
        ("url_password", "postgres://app:s3cretpw@db.internal:5432/shop".into(), "s3cretpw".into()),
        ("aws_key", format!("key id {} end", aws_key()), aws_key()),
        ("github_token", format!("used {}", token_of("ghp_", 'a', 36)), token_of("ghp_", 'a', 36)),
        ("github_token", token_of("github_pat_", 'b', 30), token_of("github_pat_", 'b', 30)),
        ("slack_token", slack_token(), "1234567890-abcdefghij".into()),
        ("stripe_key", token_of("sk_live_", 'c', 24), token_of("sk_live_", 'c', 24)),
        ("google_key", token_of("AIza", 'd', 35), token_of("AIza", 'd', 35)),
        ("jwt", format!("got {}", jwt()), jwt()),
    ]
}

fn negatives() -> Vec<String> {
    vec![
        "-----BEGIN CERTIFICATE-----\nMIIDfake\n-----END CERTIFICATE-----".into(),
        "-----BEGIN PUBLIC KEY-----\nMIIBfake\n-----END PUBLIC KEY-----".into(),
        "Authorized users: 4".into(),
        "the cookie banner: shown".into(),
        "user=bob mode=fast".into(),
        "passwords are hashed with argon2".into(),
        "https://example.com:8080/path".into(),
        "ssh://git@github.com/owner/repo".into(),
        "AKIA123".into(),
        "ghp_short".into(),
        "xoxz-123".into(),
        token_of("sk_te", 's', 1) + "t_abcdefghijklmnopqrstuvwx",
        "sk_live_short".into(),
        "AIzaShort".into(),
        "eyJ.short.token".into(),
        "listening on 0.0.0.0:8080".into(),
    ]
}

#[test]
fn every_kind_is_found_and_counted_once() {
    for (kind, input, secret) in positives() {
        let redacted = redact_text(&input);
        assert_eq!(redacted.kinds.get(kind), Some(&1), "{kind}: {input}");
        assert!(redacted.text.contains(&format!("[REDACTED:{kind}]")), "{kind}: {}", redacted.text);
        assert!(!redacted.text.contains(&secret), "{kind} left {secret}");
        assert_eq!(redacted.total, 1, "{kind}: {}", redacted.text);
    }
}

#[test]
fn near_misses_are_left_alone_with_a_zero_count() {
    for input in negatives() {
        let redacted = redact_text(&input);
        assert_eq!(redacted.text, input);
        assert_eq!(redacted.total, 0, "{input}");
        assert!(redacted.kinds.is_empty());
    }
}

#[test]
fn names_with_prefixes_and_other_spellings_are_redacted() {
    let cases = [
        ("DB_PASSWORD=hunter2", "hunter2", "DB_PASSWORD="),
        ("MYSQL_ROOT_PASSWORD: s3cret", "s3cret", "MYSQL_ROOT_PASSWORD: "),
        ("x-api-key: abc123", "abc123", "x-api-key: "),
        ("\"clientSecret\": \"xyz\"", "xyz", "\"clientSecret\": "),
        ("Authorization: Bearer abc.def", "abc.def", "Authorization: "),
        ("name = \"value-1\" # password = 'quoted'", "quoted", "password = "),
        ("AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMIK7MDENG", "wJalrXUtnFEMIK7MDENG", "AWS_SECRET_ACCESS_KEY="),
        ("pwd=letmein", "letmein", "pwd="),
        ("access_key: AbCdEf", "AbCdEf", "access_key: "),
        ("PRIVATE_KEY=abc", "abc", "PRIVATE_KEY="),
        ("app_credentials: zzz", "zzz", "app_credentials: "),
        ("auth: tokenvalue", "tokenvalue", "auth: "),
        ("GET /x?token=abc123&page=2", "abc123", "token="),
    ];
    for (input, secret, kept) in cases {
        let redacted = redact_text(input);
        assert!(!redacted.text.contains(secret), "{input} -> {}", redacted.text);
        assert!(redacted.text.contains(kept), "{input} -> {}", redacted.text);
        assert!(redacted.total >= 1, "{input}");
    }
}

#[test]
fn a_page_parameter_after_a_token_is_kept() {
    assert_eq!(redact_text("GET /x?token=abc123&page=2").text, "GET /x?token=[REDACTED:secret_value]&page=2");
}

#[test]
fn quotes_around_a_value_are_kept() {
    assert_eq!(redact_text("password = \"p w d\"").text, "password = \"[REDACTED:secret_value]\"");
    assert_eq!(redact_text("token: 'abc'").text, "token: '[REDACTED:secret_value]'");
}

#[test]
fn an_empty_value_is_not_a_secret() {
    let redacted = redact_text("password=\"\"\nsecret=\n");
    assert_eq!(redacted.total, 0);
}

#[test]
fn secrets_are_gone_from_the_output_in_every_fixture() {
    let table: Vec<(String, &str)> = vec![
        ("a DB_PASSWORD=hunter2 b".into(), "hunter2"),
        ("{\"api_key\":\"k-123-456\"}".into(), "k-123-456"),
        ("secret: \"two words\"".into(), "two words"),
        ("(token=abc123xyz)".into(), "abc123xyz"),
        ("mysql://root:rootpw@host/db".into(), "rootpw"),
        ("Authorization: Token abcdef".into(), "abcdef"),
        (format!("[{}]", token_of("ghp_", 'q', 36)), "qqqqqqqqqq"),
        ("x\nPASSWORD=line-one-secret\ny".into(), "line-one-secret"),
        (pem_block("OPENSSH ", "b3BlbnNzaC1rZXk"), "b3BlbnNzaC1rZXk"),
    ];
    for (input, secret) in table {
        assert!(!redact_text(&input).text.contains(secret), "{input}");
    }
}

#[test]
fn redaction_is_idempotent() {
    let mut inputs: Vec<String> = positives().into_iter().map(|(_, input, _)| input).collect();
    inputs.extend(negatives());
    inputs.push("password: \"[REDACTED:secret_value]\" and DB_PASSWORD=hunter2 and Cookie: a=b".into());
    inputs.push(format!("{}\nDB_TOKEN=abc\nhttp://u:p@h/", private_key()));
    for input in inputs {
        let once = redact_text(&input).text;
        assert_eq!(redact_text(&once).text, once, "{input}");
        assert_eq!(redact_text(&once).total, 0, "second pass counted something for {input}");
    }
}

#[test]
fn plain_text_is_unchanged_with_a_zero_count() {
    let text = "Nov 28 14:02:11 web1 nginx[812]: upstream prematurely closed connection\nload average: 14.20\n";
    let redacted = redact_text(text);
    assert_eq!(redacted.text, text);
    assert_eq!(redacted.total, 0);
}

#[test]
fn newlines_and_crlf_are_preserved() {
    let text = "first line\r\nDB_PASSWORD=hunter2\r\nthird line\nfourth\r\n";
    let redacted = redact_text(text);
    assert_eq!(redacted.text, "first line\r\nDB_PASSWORD=[REDACTED:secret_value]\r\nthird line\nfourth\r\n");
}

#[test]
fn an_unterminated_private_key_block_is_cut_to_the_end() {
    let redacted = redact_text(&format!("before\n{}\nMIIEvQIBADANBgkq\nmore key text", pem_edge("BEGIN", "")));
    assert_eq!(redacted.text, "before\n[REDACTED:private_key]");
    assert_eq!(redacted.kinds.get("private_key"), Some(&1));
}

#[test]
fn text_after_a_private_key_block_is_kept() {
    let redacted = redact_text(&format!("{}\nnext line\n", private_key()));
    assert_eq!(redacted.text, "[REDACTED:private_key]\nnext line\n");
}

#[test]
fn a_json_blob_keeps_its_structure_with_values_replaced() {
    let json = r#"{"user":"bob","password":"abc","nested":{"api_key":"k","count":3},"list":["x","y"]}"#;
    let redacted = redact_text(json);
    assert_eq!(
        redacted.text,
        r#"{"user":"bob","password":"[REDACTED:secret_value]","nested":{"api_key":"[REDACTED:secret_value]","count":3},"list":["x","y"]}"#
    );
    assert_eq!(redacted.total, 2);
}

#[test]
fn counts_are_kept_per_kind() {
    let redacted =
        redact_text(&format!("a=1\nDB_PASSWORD=x1\nAPI_TOKEN=y2\nhttp://u:p1@h/\n{}", token_of("ghp_", 'z', 36)));
    assert_eq!(redacted.kinds.get("secret_value"), Some(&2));
    assert_eq!(redacted.kinds.get("url_password"), Some(&1));
    assert_eq!(redacted.kinds.get("github_token"), Some(&1));
    assert_eq!(redacted.total, 4);
}

#[test]
fn large_input_is_linear() {
    let text = "a=b\n".repeat(3 * 1024 * 1024 / 4);
    let started = Instant::now();
    let redacted = redact_text(&text);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
    assert_eq!(redacted.total, 0);
    let hostile = "password=".repeat(100_000);
    let started = Instant::now();
    let _ = redact_text(&hostile);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
}

#[test]
fn prose_keeps_a_secret_word_followed_by_a_colon_but_not_a_value_that_looks_like_one() {
    let said = "password: reset flow broken, token: expired, secret: show me the env file";
    assert_eq!(redact_prose(said).text, said);
    assert_eq!(redact_prose(said).total, 0);
    for (typed, hidden) in [
        ("password: hunter2hunter2", "hunter2hunter2"),
        ("password: p@ssw0rd", "p@ssw0rd"),
        ("password=reset", "reset"),
        ("the token: \"expired\"", "expired"),
        ("secret: 0123456789abcdef0123", "0123456789abcdef0123"),
    ] {
        let shown = redact_prose(typed);
        assert!(!shown.text.contains(hidden), "{typed} -> {}", shown.text);
        assert_eq!(shown.total, 1, "{typed}");
    }
    assert_eq!(redact_text("password: reset").total, 1, "other text still removes it");
}
