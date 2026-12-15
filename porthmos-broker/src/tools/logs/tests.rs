use porthmos_ops::{OWNER_ROLE, Subject};
use serde_json::{Value, json};

use super::*;
use crate::quote::shell_quote;
use crate::tools::testing::{answering_bytes, failure, github_token, output, resolving, run, through_broker};

fn agent() -> Subject {
    Subject::agent("diagnostics").with_roles([OWNER_ROLE])
}

fn follows(command: &str) -> bool {
    command.split(['|', ';', '&']).any(|segment| {
        let mut words = segment.split_whitespace();
        let follow_flags: &[&str] = match words.next() {
            Some("tail") => &["-F", "-f", "--follow"],
            Some("journalctl") => &["-f", "--follow"],
            _ => return false,
        };
        words.any(|word| follow_flags.contains(&word))
    })
}

#[tokio::test]
async fn read_logs_uses_non_follow_commands() {
    let unit = answering_bytes(Some(0), b"line\n", b"");
    run(&ReadLogs, &unit, json!({"unit": "nginx.service", "lines": 50})).await.unwrap();
    assert_eq!(
        unit.commands(),
        ["journalctl -n 50 --no-pager --all -o short-iso -u 'nginx.service' 2>&1 | tail -c 262145"]
    );

    let file = resolving("/var/log/syslog", b"line\n", &[]);
    run(&ReadLogs, &file, json!({"path": "/var/log/syslog"})).await.unwrap();
    assert_eq!(
        file.commands()[1],
        "[ -f '/var/log/syslog' ] && [ -r '/var/log/syslog' ] || exit 1; tail -c 262145 -- '/var/log/syslog' | tail -n 200"
    );

    for command in unit.commands().iter().chain(&file.commands()[1..]) {
        assert!(!follows(command), "{command}");
        assert!(!command.contains("--follow"), "{command}");
    }
}

#[test]
fn the_follow_detector_catches_follow_flags() {
    assert!(follows("tail -F -- x"));
    assert!(follows("tail -n 5 -f x"));
    assert!(follows("journalctl --follow"));
    assert!(follows("journalctl -n 5 -f -u x 2>&1 | tail -c 5"));
    assert!(follows("[ -f x ] && tail -c 5 -- x | tail -F y"));
    assert!(!follows("[ -f x ] && tail -c 5 -- x | grep -a -F -e y | tail -n 3"));
}

#[tokio::test]
async fn read_logs_requires_exactly_one_of_unit_or_path() {
    let runner = answering_bytes(Some(0), b"", b"");

    for arguments in [
        json!({}),
        json!({"lines": 5}),
        json!({"unit": "nginx.service", "path": "/var/log/syslog"}),
        json!({"unit": null, "path": null}),
    ] {
        assert!(ReadLogs.preview(&arguments).is_err(), "{arguments}");
        assert_eq!(failure(run(&ReadLogs, &runner, arguments).await), "the arguments are not valid");
    }
    assert_eq!(runner.calls(), 0);
    assert_eq!(ReadLogs.preview(&json!({})).unwrap_err(), ArgumentError::Missing("unit or path".to_string()));
    assert_eq!(
        ReadLogs.preview(&json!({"unit": "a.service", "path": "/a"})).unwrap_err(),
        ArgumentError::Invalid("unit or path".to_string())
    );
    assert!(ReadLogs.preview(&json!({"unit": "a.service"})).is_ok());
    assert!(ReadLogs.preview(&json!({"path": "/a"})).is_ok());
}

#[tokio::test]
async fn read_logs_path_goes_through_the_same_resolve_and_rules() {
    let runner = resolving("/srv/app/.env", b"SECRET=1\n", &["tail"]);
    assert_eq!(run(&ReadLogs, &runner, json!({"path": "app.log"})).await, Err(ToolError::Withheld));
    assert_eq!(runner.calls(), 1);
    assert!(runner.commands()[0].starts_with("p='app.log'; if r=$(readlink -f"));

    let runner = resolving("/var/log/syslog", b"SECRET=1\n", &["tail"]);
    assert_eq!(run(&ReadLogs, &runner, json!({"path": "/home/u/.env"})).await, Err(ToolError::Withheld));
    assert_eq!(run(&SearchLogs, &runner, json!({"path": "../x.log", "pattern": "e"})).await, Err(ToolError::Withheld));
    assert_eq!(runner.calls(), 0);

    let runner = resolving("/var/log/real.log", b"ok\n", &[]);
    run(&ReadLogs, &runner, json!({"path": "link.log"})).await.unwrap();
    assert!(runner.commands()[1].contains("'/var/log/real.log'") && !runner.commands()[1].contains("link.log"));

    let runner = resolving("/home/u/.env", b"SECRET=1\n", &["tail", "grep"]);
    assert_eq!(run(&SearchLogs, &runner, json!({"path": "app.log", "pattern": "e"})).await, Err(ToolError::Withheld));
    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn read_logs_returns_lines_and_marks_a_cut_line() {
    let long = "x".repeat(5000);
    let text = format!("short\n{long}\nlast\n");
    let runner = resolving("/var/log/a.log", text.as_bytes(), &[]);

    let output = run(&ReadLogs, &runner, json!({"path": "/var/log/a.log"})).await.unwrap();
    assert_eq!((output.text.as_str(), output.truncated, output.line_limit), (text.as_str(), false, Some(4096)));

    let runner = resolving("/var/log/a.log", text.as_bytes(), &[]);
    let result = through_broker(agent(), &*runner, "read_logs", json!({"path": "/var/log/a.log"})).await.unwrap();
    assert_eq!(result.text, format!("short\n{}\nlast\n", "x".repeat(4096)));
    assert!(result.truncated);

    let runner = resolving("/var/log/a.log", "a\n\u{e9}\u{e9}\n".as_bytes(), &[]);
    let result = through_broker(agent(), &*runner, "read_logs", json!({"path": "/var/log/a.log"})).await.unwrap();
    assert_eq!((result.text.as_str(), result.truncated), ("a\n\u{e9}\u{e9}\n", false));

    let multi = format!("{}\n", "\u{e9}".repeat(3000));
    let runner = resolving("/var/log/a.log", multi.as_bytes(), &[]);
    let result = through_broker(
        Subject::user("you").with_roles([OWNER_ROLE]),
        &*runner,
        "read_logs",
        json!({"path": "/var/log/a.log"}),
    )
    .await
    .unwrap();
    assert_eq!(result.text, format!("{}\n", "\u{e9}".repeat(2048)));
    assert!(result.truncated);
}

#[tokio::test]
async fn read_logs_drops_the_partial_first_line_when_the_byte_cap_was_reached() {
    let mut bytes = b"partial tail of a line\n".to_vec();
    bytes.resize(262_146, b'a');
    bytes[262_144] = b'\n';
    let runner = answering_bytes(Some(0), &bytes, b"");

    let output = run(&ReadLogs, &runner, json!({"unit": "nginx.service"})).await.unwrap();

    assert!(output.truncated);
    assert!(!output.text.contains("partial"));
    assert!(output.text.len() < 262_145);
}

#[tokio::test]
async fn read_logs_withholds_non_text_and_reports_fixed_failures() {
    for bytes in [&b"\xff\n"[..], &b"a\0b\n"[..]] {
        let runner = answering_bytes(Some(0), bytes, b"");
        assert_eq!(run(&ReadLogs, &runner, json!({"unit": "a.service"})).await, Err(ToolError::Withheld));
    }
    let secret = ["pass", "word=", "hunter2"].concat();
    let runner = answering_bytes(Some(1), secret.as_bytes(), secret.as_bytes());
    let reason = failure(run(&ReadLogs, &runner, json!({"unit": "a.service"})).await);
    assert_eq!(reason, "the command exited with an error");
    assert!(!reason.contains(&secret));

    let runner = porthmos_vfs::testing::FakeRunner::new();
    runner.respond_with(|command| {
        if command.starts_with("p=") { Ok(output(Some(0), b"/var/log\n", b"")) } else { Ok(output(Some(1), b"", b"")) }
    });
    assert_eq!(failure(run(&ReadLogs, &runner, json!({"path": "/var/log"})).await), "the command exited with an error");
    assert!(runner.commands()[1].starts_with("[ -f '/var/log' ] && [ -r '/var/log' ] || exit 1;"));
}

#[tokio::test]
async fn read_logs_line_and_unit_limits() {
    let runner = answering_bytes(Some(0), b"", b"");
    run(&ReadLogs, &runner, json!({"unit": "a.service"})).await.unwrap();
    run(&ReadLogs, &runner, json!({"unit": "a.service", "lines": 2000})).await.unwrap();
    run(&ReadLogs, &runner, json!({"unit": "a.service", "lines": 1})).await.unwrap();
    assert!(runner.commands()[0].contains("journalctl -n 200 "));
    assert!(runner.commands()[1].contains("journalctl -n 2000 "));
    assert!(runner.commands()[2].contains("journalctl -n 1 "));

    for lines in [json!(0), json!(2001), json!(-1), json!(1.5), json!("5"), json!([5])] {
        assert!(ReadLogs.preview(&json!({"unit": "a.service", "lines": lines})).is_err(), "{lines}");
    }
    for unit in
        ["nginx", "-x.service", "a b.service", "x.service; id", "$(id).service", "a\nb.service", &"a".repeat(300)]
    {
        assert_eq!(
            ReadLogs.preview(&json!({"unit": unit})).unwrap_err(),
            ArgumentError::Invalid("unit".to_string()),
            "{unit:.20}"
        );
    }
    assert_eq!(runner.calls(), 3);
}

#[tokio::test]
async fn search_logs_pattern_is_quoted_and_fixed_string() {
    let patterns =
        ["error", "a b", "it's", "$(id)", "`id`", "-v", "--help", "-e x", "a'; id; '", ".*", "x\ty", "\"q\"", "a\\b"];
    for pattern in patterns {
        let runner = resolving("/var/log/a.log", b"hit\n", &[]);

        let output = run(&SearchLogs, &runner, json!({"path": "/var/log/a.log", "pattern": pattern})).await.unwrap();

        assert_eq!(output.text, "hit\n");
        let read = &runner.commands()[1];
        let quoted = shell_quote(pattern);
        assert!(
            read.ends_with(&format!(" | grep -a -F -e {quoted} | tail -n 200; [ $s -le 262144 ] || exit 3")),
            "{pattern:?}: {read}"
        );
        assert_eq!(read.matches(&quoted).count(), 1, "{pattern:?}");
    }

    let partial = resolving("/var/log/a.log", b"hit\n", &[]);
    run(&SearchLogs, &partial, json!({"path": "/var/log/a.log", "pattern": "e", "lines": 7})).await.unwrap();
    assert_eq!(
        partial.commands()[1],
        "[ -f '/var/log/a.log' ] && [ -r '/var/log/a.log' ] || exit 1; s=$(wc -c < '/var/log/a.log'); if [ $s -gt 262144 ]; then tail -c 262144 -- '/var/log/a.log' | sed 1d; else tail -c 262144 -- '/var/log/a.log'; fi | grep -a -F -e 'e' | tail -n 7; [ $s -le 262144 ] || exit 3"
    );
    assert!(!follows(&partial.commands()[1]));

    let runner = answering_bytes(Some(0), b"hit\n", b"");
    run(&SearchLogs, &runner, json!({"unit": "nginx.service", "pattern": "err", "lines": 7})).await.unwrap();
    assert_eq!(
        runner.commands(),
        [
            "journalctl -n 5000 --no-pager --all -o short-iso -u 'nginx.service' 2>&1 | grep -a -F -e 'err' | tail -n 7 | tail -c 262145"
        ]
    );
    assert!(!follows(&runner.commands()[0]));
}

#[tokio::test]
async fn search_logs_rejects_a_directory_style_path() {
    let runner = resolving("/var/log", b"", &[]);

    for path in ["/var/log/", "logs/", "/"] {
        assert!(SearchLogs.preview(&json!({"path": path, "pattern": "e"})).is_err(), "{path}");
        let reason = failure(run(&SearchLogs, &runner, json!({"path": path, "pattern": "e"})).await);
        assert_eq!(reason, "the arguments are not valid");
        let reason = failure(run(&ReadLogs, &runner, json!({"path": path})).await);
        assert_eq!(reason, "the arguments are not valid");
    }
    assert_eq!(runner.calls(), 0);

    run(&SearchLogs, &runner, json!({"path": "/var/log", "pattern": "e"})).await.unwrap();
    let read = &runner.commands()[1];
    assert!(read.starts_with("[ -f '/var/log' ] && [ -r '/var/log' ] || exit 1;"), "{read}");
    assert!(!read.contains("grep -r") && !read.contains("-R"));
}

#[tokio::test]
async fn search_logs_requires_a_pattern_and_exactly_one_source() {
    let runner = answering_bytes(Some(0), b"", b"");
    let long = "p".repeat(201);

    for arguments in [
        json!({"unit": "a.service"}),
        json!({"path": "/a"}),
        json!({"pattern": "e"}),
        json!({"unit": "a.service", "path": "/a", "pattern": "e"}),
        json!({"unit": "a.service", "pattern": ""}),
        json!({"unit": "a.service", "pattern": long}),
        json!({"unit": "a.service", "pattern": "a\nb"}),
        json!({"unit": "a.service", "pattern": "a\rb"}),
        json!({"unit": "a.service", "pattern": "a\0b"}),
        json!({"unit": "a.service", "pattern": 5}),
        json!({"unit": "a.service", "pattern": "e", "lines": 0}),
        json!({"unit": "a.service", "pattern": "e", "lines": 2001}),
    ] {
        assert!(SearchLogs.preview(&arguments).is_err(), "{arguments:.60}");
        assert_eq!(failure(run(&SearchLogs, &runner, arguments).await), "the arguments are not valid");
    }
    assert_eq!(runner.calls(), 0);
    assert!(SearchLogs.preview(&json!({"unit": "a.service", "pattern": "p".repeat(200)})).is_ok());
    assert_eq!(
        ReadLogs.preview(&json!({"unit": "a.service", "pattern": "e"})).unwrap_err(),
        ArgumentError::Unknown("pattern".to_string())
    );
}

#[test]
fn log_previews_show_the_exact_commands() {
    let unit = ReadLogs.preview(&json!({"unit": "nginx.service", "lines": 5})).unwrap();
    assert_eq!(unit, "journalctl -n 5 --no-pager --all -o short-iso -u 'nginx.service' 2>&1 | tail -c 262145");

    let path = SearchLogs.preview(&json!({"path": "/var/log/a b.log", "pattern": "e'x"})).unwrap();
    let (first, second) = path.split_once('\n').unwrap();
    assert!(first.starts_with("p='/var/log/a b.log'; if r=$(readlink -f -- \"$p\""));
    assert_eq!(
        second,
        "the read command follows once the server has resolved the path: [ -f <resolved path> ] && [ -r <resolved path> ] || exit 1; s=$(wc -c < <resolved path>); if [ $s -gt 262144 ]; then tail -c 262144 -- <resolved path> | sed 1d; else tail -c 262144 -- <resolved path>; fi | grep -a -F -e 'e'\\''x' | tail -n 200; [ $s -le 262144 ] || exit 3"
    );
}

#[tokio::test]
async fn unknown_and_hostile_arguments_are_rejected_without_echoing_values() {
    let secret = ["sk", "-live-", "abc123"].concat();
    let long = "a".repeat(4097);
    let tools: [&dyn Tool; 2] = [&ReadLogs, &SearchLogs];

    for tool in tools {
        let runner = answering_bytes(Some(0), b"", b"");
        let base = |extra: Value| {
            let mut arguments = json!({"unit": "a.service", "pattern": "e"});
            if tool.name() == "read_logs" {
                arguments.as_object_mut().unwrap().remove("pattern");
            }
            for (key, value) in extra.as_object().unwrap() {
                arguments[key] = value.clone();
            }
            arguments
        };
        let cases = [
            base(json!({"bogus": secret})),
            base(json!({"unit": null, "path": null})),
            base(json!({"unit": 7})),
            base(json!({"unit": ""})),
            base(json!({"unit": "a\0.service"})),
            base(json!({"unit": null, "path": "a\0b"})),
            base(json!({"unit": null, "path": long})),
            base(json!({"unit": null, "path": 7})),
            base(json!({"unit": null, "path": ""})),
            base(json!({"lines": "many"})),
            json!([secret]),
            json!(secret),
        ];
        for arguments in cases {
            let error = tool.preview(&arguments).unwrap_err();
            let shown = format!("{error:?} {error}");
            assert!(!shown.contains(&secret) && !shown.contains("aaaa") && !shown.contains("many"), "{shown:.80}");
            let reason = failure(run(tool, &runner, arguments).await);
            assert_eq!(reason, "the arguments are not valid", "{}", tool.name());
        }
        assert_eq!(runner.calls(), 0, "{}", tool.name());
    }
}

#[test]
fn schemas_name_exactly_the_arguments_each_tool_accepts() {
    let properties = |tool: &dyn Tool| {
        let schema: Value = serde_json::from_str(tool.schema()).unwrap();
        let mut keys: Vec<String> = schema["properties"].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        (keys, schema["additionalProperties"].clone(), schema.get("required").cloned())
    };

    assert_eq!(properties(&ReadLogs), (vec!["lines".into(), "path".into(), "unit".into()], json!(false), None));
    assert_eq!(
        properties(&SearchLogs),
        (vec!["lines".into(), "path".into(), "pattern".into(), "unit".into()], json!(false), Some(json!(["pattern"])))
    );
    assert_eq!(ReadLogs.risk(), Risk::Read);
    assert_eq!(SearchLogs.risk(), Risk::Read);
}

#[tokio::test]
async fn a_long_log_line_is_cut_only_after_its_token_was_redacted() {
    let token = github_token();
    for offset in 0..=token.len() {
        let filler = format!("{} ", "x".repeat(MAX_LOG_LINE_BYTES - offset - 1));
        let line = format!("{filler}{token} tail\n");
        let redacted = format!("{filler}[REDACTED:github_token] tail\n");
        let runner = answering_bytes(Some(0), line.as_bytes(), b"");

        let result = through_broker(agent(), &*runner, "read_logs", json!({"unit": "nginx.service"})).await.unwrap();

        assert!(!result.text.contains('q'), "offset {offset}");
        let expected = if redacted.len() > MAX_LOG_LINE_BYTES {
            format!("{}\n", &redacted[..MAX_LOG_LINE_BYTES])
        } else {
            redacted.clone()
        };
        assert_eq!(result.text, expected, "offset {offset}");
        assert_eq!(result.truncated, redacted.len() > MAX_LOG_LINE_BYTES, "offset {offset}");
        assert_eq!(result.redactions, 1, "offset {offset}");
    }
}

#[tokio::test]
async fn a_file_search_says_when_the_file_was_larger_than_the_searched_window() {
    let runner = porthmos_vfs::testing::FakeRunner::new();
    runner.respond_with(|command| {
        if command.starts_with("p=") {
            Ok(output(Some(0), b"/var/log/a.log\n", b""))
        } else {
            Ok(output(Some(3), b"hit\n", b""))
        }
    });

    let result = run(&SearchLogs, &runner, json!({"path": "/var/log/a.log", "pattern": "hit"})).await.unwrap();

    assert_eq!((result.text.as_str(), result.truncated), ("hit\n", true));
    assert!(runner.commands()[1].ends_with("; [ $s -le 262144 ] || exit 3"), "{}", runner.commands()[1]);

    let small = resolving("/var/log/a.log", b"hit\n", &[]);
    let result = run(&SearchLogs, &small, json!({"path": "/var/log/a.log", "pattern": "hit"})).await.unwrap();
    assert_eq!((result.text.as_str(), result.truncated), ("hit\n", false));

    let journal = answering_bytes(Some(3), b"hit\n", b"");
    let reason = failure(run(&SearchLogs, &journal, json!({"unit": "a.service", "pattern": "hit"})).await);
    assert_eq!(reason, "the command exited with an error");
}

#[cfg(unix)]
mod real_shell {
    use super::*;
    use crate::tools::testing::{LocalShell, run_on};

    #[tokio::test]
    async fn a_file_search_on_a_real_shell_flags_only_a_file_past_the_window() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let mut large = "filler line\n".repeat(30_000);
        large.push_str("hit here\n");
        std::fs::write(root.join("large.log"), large).unwrap();
        std::fs::write(root.join("small.log"), "hit here\nother\n").unwrap();
        let shell = LocalShell { cwd: Some(root), path: None };

        for (name, expected) in [("large.log", true), ("small.log", false)] {
            let result = run_on(&SearchLogs, &shell, json!({"path": name, "pattern": "hit"})).await.unwrap();

            assert_eq!((result.text.as_str(), result.truncated), ("hit here\n", expected), "{name}");
        }
    }
}

#[tokio::test]
async fn following_a_log_is_bounded_in_time_and_withholds_secret_files() {
    let shown = FollowLogs.preview(&serde_json::json!({"unit": "nginx.service"})).unwrap();
    assert!(shown.contains("timeout 10 journalctl -f"), "{shown}");
    assert!(FollowLogs.preview(&serde_json::json!({"unit": "nginx.service", "seconds": 600})).is_err());
    assert!(FollowLogs.preview(&serde_json::json!({"unit": "a.service", "path": "/var/log/a"})).is_err());

    let runner = porthmos_vfs::testing::FakeRunner::new();
    let rules = porthmos_redact::PathRules::new(&[]);
    let context = ToolContext { runner: runner.as_ref(), rules: &rules, desk: None };
    let secret = serde_json::json!({"path": "/srv/app/.env"});
    assert_eq!(FollowLogs.call(&context, &secret).await.unwrap_err(), ToolError::Withheld);
    assert!(runner.commands().is_empty());
}
