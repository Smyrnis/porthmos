use porthmos_ops::{OWNER_ROLE, Subject};
use serde_json::json;

use super::*;
use crate::quote::shell_quote;
use crate::tools::testing::{answering_bytes, failure, github_token, output, resolving, run, through_broker};

fn agent() -> Subject {
    Subject::agent("diagnostics").with_roles([OWNER_ROLE])
}

const READ_DEFAULT: &str = "head -c 66561 -- ";

fn reading(resolved: &str) -> String {
    format!("{READ_DEFAULT}{}", shell_quote(resolved))
}

#[tokio::test]
async fn read_file_withholds_a_path_that_matches_a_rule() {
    let runner = resolving("/home/u/.env", b"SECRET", &["head", "cat", "tail"]);

    for path in
        [".env", "/home/u/.env", "/srv/app/id_rsa", "/home/u/.ssh/id_ed25519", "deploy/server.pem", ".env.production"]
    {
        let result = run(&ReadFile, &runner, json!({"path": path})).await;
        assert_eq!(result, Err(ToolError::Withheld), "{path}");
    }

    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn read_file_withholds_when_the_resolved_path_matches() {
    let runner = resolving("/home/u/.env", b"SECRET", &["head"]);

    let result = run(&ReadFile, &runner, json!({"path": "notes.txt"})).await;

    assert_eq!(result, Err(ToolError::Withheld));
    let commands = runner.commands();
    assert_eq!(commands.len(), 1);
    assert!(commands[0].starts_with("p='notes.txt'; if r=$(readlink -f"));
}

#[tokio::test]
async fn read_file_withholds_dotdot_and_upper_case_env_and_trailing_slash_variants() {
    let given_paths = [
        "../notes.txt",
        "a/../b",
        "/srv/..",
        "/home/u/.ENV",
        "/home/u/.Env.Local",
        "C:\\Users\\u\\.env",
        "/home/u/.SSH/ID_RSA",
        "/home/u/./.env",
    ];
    let runner = resolving("/srv/x", b"", &["head"]);
    for path in given_paths {
        assert_eq!(run(&ReadFile, &runner, json!({"path": path})).await, Err(ToolError::Withheld), "{path}");
    }
    assert_eq!(runner.calls(), 0);

    for (given, resolved) in [("link-to-env", "/home/u/.env.local"), ("deploy/key", "/home/u/.ssh/id_rsa")] {
        let runner = resolving(resolved, b"SECRET", &["head"]);
        let result = run(&ReadFile, &runner, json!({"path": given})).await;
        assert_eq!(result, Err(ToolError::Withheld), "{given} -> {resolved}");
        assert_eq!(runner.calls(), 1, "{given}");
    }
}

#[tokio::test]
async fn read_file_withholds_a_secret_name_given_with_trailing_slashes() {
    let runner = resolving("/home/u/.env", b"SECRET", &["head"]);

    for path in ["/home/u/.env/", "/home/u/.env//", "/home/u/.ENV/", "id_rsa/"] {
        let result = run(&ReadFile, &runner, json!({"path": path})).await;
        assert!(result.is_err(), "{path}");
    }

    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn read_file_reads_the_resolved_path_not_the_given_one() {
    let runner = resolving("/srv/app/real name.txt", b"hello\n", &[]);

    let output = run(&ReadFile, &runner, json!({"path": "link.txt"})).await.unwrap();

    assert_eq!(runner.commands()[1], reading("/srv/app/real name.txt"));
    assert!(!runner.commands()[1].contains("link.txt"));
    assert_eq!(
        output,
        ToolOutput { text: "hello\n".into(), status: Some(0), limit: Some(65536), ..ToolOutput::default() }
    );
    assert_eq!(runner.shells(), ["sh -s", "sh -s"]);
}

#[tokio::test]
async fn read_file_fetches_a_redaction_margin_past_max_bytes_and_reports_the_limit() {
    let runner = resolving("/srv/a.txt", &[b'a'; 1125], &[]);

    let output = run(&ReadFile, &runner, json!({"path": "a.txt", "max_bytes": 100})).await.unwrap();

    assert_eq!(runner.commands()[1], "head -c 1125 -- '/srv/a.txt'");
    assert_eq!((output.text.len(), output.truncated, output.limit), (1124, true, Some(100)));

    let within_margin = resolving("/srv/a.txt", &[b'a'; 150], &[]);
    let output = run(&ReadFile, &within_margin, json!({"path": "a.txt", "max_bytes": 100})).await.unwrap();
    assert_eq!((output.text.len(), output.truncated, output.limit), (150, false, Some(100)));

    let default = resolving("/srv/a.txt", b"", &[]);
    run(&ReadFile, &default, json!({"path": "a.txt"})).await.unwrap();
    assert_eq!(default.commands()[1], "head -c 66561 -- '/srv/a.txt'");
    let largest = resolving("/srv/a.txt", b"", &[]);
    run(&ReadFile, &largest, json!({"path": "a.txt", "max_bytes": 262144})).await.unwrap();
    assert_eq!(largest.commands()[1], "head -c 263169 -- '/srv/a.txt'");
}

#[tokio::test]
async fn the_broker_cuts_a_read_at_max_bytes_and_says_so() {
    for (size, cut) in [(1125, true), (150, true), (101, true), (100, false), (99, false)] {
        let runner = resolving("/srv/a.txt", &vec![b'a'; size], &[]);

        let result =
            through_broker(agent(), &*runner, "read_file", json!({"path": "a.txt", "max_bytes": 100})).await.unwrap();

        assert_eq!((result.text.len(), result.truncated), (size.min(100), cut), "{size}");
    }
}

#[tokio::test]
async fn read_file_does_not_split_a_character_when_it_truncates() {
    let runner = resolving("/srv/a.txt", "a\u{e9}\u{e9}".as_bytes(), &[]);

    let result =
        through_broker(agent(), &*runner, "read_file", json!({"path": "a.txt", "max_bytes": 2})).await.unwrap();

    assert_eq!((result.text.as_str(), result.truncated), ("a", true));

    let runner = resolving("/srv/a.txt", "a\u{e9}\u{e9}".as_bytes(), &[]);
    let result =
        through_broker(agent(), &*runner, "read_file", json!({"path": "a.txt", "max_bytes": 3})).await.unwrap();
    assert_eq!((result.text.as_str(), result.truncated), ("a\u{e9}", true));
}

#[tokio::test]
async fn read_file_withholds_non_text_content() {
    for content in [&b"\xff\xfe"[..], &b"ok\0"[..], &b"ok\xc3\x28"[..]] {
        let runner = resolving("/srv/a.bin", content, &[]);
        assert_eq!(run(&ReadFile, &runner, json!({"path": "a.bin"})).await, Err(ToolError::Withheld));
    }
    let runner = resolving("/srv/a.bin", format!("aa{}", "\u{e9}".repeat(600)).as_bytes(), &[]);
    let cut_in_the_middle_of_a_character =
        run(&ReadFile, &runner, json!({"path": "a.bin", "max_bytes": 3})).await.unwrap();
    assert_eq!(cut_in_the_middle_of_a_character.text, format!("aa{}", "\u{e9}".repeat(512)));
    assert!(cut_in_the_middle_of_a_character.truncated);
    let runner = resolving("/srv/a.bin", b"a\xc3\xa9\xc3", &[]);
    assert_eq!(run(&ReadFile, &runner, json!({"path": "a.bin", "max_bytes": 3})).await, Err(ToolError::Withheld));
    let runner = resolving("/srv/a.bin", b"a\xff\xffbbbbb", &[]);
    assert_eq!(run(&ReadFile, &runner, json!({"path": "a.bin", "max_bytes": 3})).await, Err(ToolError::Withheld));
}

#[tokio::test]
async fn read_file_failures_are_fixed_reasons_without_output() {
    let secret = ["pass", "word=", "hunter2"].concat();
    let runner = porthmos_vfs::testing::FakeRunner::new();
    let leaked = secret.clone();
    runner.respond_with(move |command| {
        if command.starts_with("p=") {
            Ok(output(Some(0), b"/srv/dir\n", b""))
        } else {
            Ok(output(Some(1), leaked.as_bytes(), leaked.as_bytes()))
        }
    });

    let reason = failure(run(&ReadFile, &runner, json!({"path": "dir"})).await);

    assert_eq!(reason, "the command exited with an error");
    assert!(!reason.contains(&secret));
}

#[tokio::test]
async fn read_file_quotes_hostile_paths() {
    let hostile = ["a b", "it's", "$(id)", "`id`", "line\nbreak", "-rf", "a'; id; '", "--version", "x\ty", "\"q\""];
    for path in hostile {
        let resolved = format!("/srv/{path}");
        let runner = resolving(&resolved, b"ok", &[]);

        run(&ReadFile, &runner, json!({"path": path})).await.unwrap();

        let commands = runner.commands();
        let quoted = shell_quote(path);
        assert!(commands[0].starts_with(&format!("p={quoted}; if r=$(readlink -f -- \"$p\"")), "{path:?}");
        if path.len() > 3 {
            assert!(!commands[0].replacen(&quoted, "", 1).contains(path), "{path:?}");
        }
        assert_eq!(commands[1], format!("{READ_DEFAULT}{}", shell_quote(&resolved)), "{path:?}");
    }
    let long = format!("/{}", "a".repeat(4095));
    let runner = resolving(&long, b"ok", &[]);
    run(&ReadFile, &runner, json!({"path": long})).await.unwrap();
}

#[test]
fn read_file_preview_is_phase_one_then_the_read_that_follows() {
    let shown = ReadFile.preview(&json!({"path": "a b", "max_bytes": 10})).unwrap();

    let (first, second) = shown.split_once('\n').unwrap();
    assert!(first.starts_with("p='a b'; if r=$(readlink -f -- \"$p\""));
    assert_eq!(
        second,
        "the read command follows once the server has resolved the path: head -c 1035 -- <resolved path>"
    );
}

#[tokio::test]
async fn read_file_preview_matches_the_commands_it_sends() {
    let runner = resolving("/srv/a.txt", b"x", &[]);

    run(&ReadFile, &runner, json!({"path": "a.txt"})).await.unwrap();

    let shown = ReadFile.preview(&json!({"path": "a.txt"})).unwrap();
    let expected = format!(
        "{}\nthe read command follows once the server has resolved the path: {}",
        runner.commands()[0],
        runner.commands()[1].replace("'/srv/a.txt'", "<resolved path>")
    );
    assert_eq!(shown, expected);
}

#[tokio::test]
async fn list_directory_marks_withheld_entries_and_does_not_read_them() {
    let listing = "file\t120\t.env\nfile\t5\tnotes.txt\ndir\t0\t.ssh\nfile\t9\tid_rsa\nlink\t11\ta b\nfile\t1\tSERVER.PEM\nfile\t2\ttab\tname\n";
    let runner = resolving("/home/u", listing.as_bytes(), &[]);

    let output = run(&ListDirectory, &runner, json!({"path": "~u"})).await.unwrap();

    assert_eq!(
        output.text,
        "file\t120\t.env [withheld]\nfile\t5\tnotes.txt\ndir\t0\t.ssh\nfile\t9\tid_rsa [withheld]\nlink\t11\ta b\nfile\t1\tSERVER.PEM [withheld]\nfile\t2\ttab\tname\n"
    );
    assert!(!output.truncated);
    let commands = runner.commands();
    assert_eq!(commands.len(), 2);
    assert!(commands[1].starts_with("cd -- '/home/u' || exit 1; for f in"), "{}", commands[1]);
    for read in ["cat", "tail", "grep", "readlink", "less", "sed", "awk"] {
        assert!(!commands[1].split_whitespace().any(|word| word == read), "{read}");
    }
    assert!(!commands[1].contains(".env") && !commands[1].contains("id_rsa"));
}

#[tokio::test]
async fn list_directory_ignores_lines_that_are_not_entries() {
    let listing = "bogus\nfile\tabc\tx\nsocket\t1\tx\nfile\t1\t\ndir\t?\tweird\nfile\t3\tok\n";
    let runner = resolving("/srv", listing.as_bytes(), &[]);

    let output = run(&ListDirectory, &runner, json!({"path": "/srv"})).await.unwrap();

    assert_eq!(output.text, "dir\t?\tweird\nfile\t3\tok\n");
}

#[tokio::test]
async fn list_directory_of_the_root_builds_entry_paths_without_a_double_slash() {
    let runner = resolving("/", b"file\t1\t.env\ndir\t0\tetc\n", &[]);

    let output = run(&ListDirectory, &runner, json!({"path": "/"})).await.unwrap();

    assert_eq!(output.text, "file\t1\t.env [withheld]\ndir\t0\tetc\n");
}

#[tokio::test]
async fn list_directory_withholds_a_dotdot_path_and_quotes_the_resolved_directory() {
    let runner = resolving("/home/u/.ssh/../x", b"", &[]);
    assert_eq!(run(&ListDirectory, &runner, json!({"path": "d"})).await, Err(ToolError::Withheld));
    assert_eq!(runner.calls(), 1);

    let runner = resolving("/srv/it's $(id)", b"", &[]);
    run(&ListDirectory, &runner, json!({"path": "-d"})).await.unwrap();
    assert!(runner.commands()[1].starts_with("cd -- '/srv/it'\\''s $(id)' || exit 1;"));

    let runner = resolving("/srv/x", b"", &[]);
    assert_eq!(run(&ListDirectory, &runner, json!({"path": "../x"})).await, Err(ToolError::Withheld));
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn list_directory_of_an_ssh_directory_is_allowed_and_marks_the_private_keys() {
    let listing = "file\t400\tid_ed25519\nfile\t90\tid_ed25519.pub\nfile\t800\tknown_hosts\nfile\t70\tconfig\nfile\t3\tauthorized_keys\nfile\t9\tid_rsa\n";
    let runner = resolving("/home/u/.ssh", listing.as_bytes(), &[]);

    let output = run(&ListDirectory, &runner, json!({"path": "~/.ssh"})).await.unwrap();

    assert_eq!(
        output.text,
        "file\t400\tid_ed25519 [withheld]\nfile\t90\tid_ed25519.pub\nfile\t800\tknown_hosts\nfile\t70\tconfig\nfile\t3\tauthorized_keys\nfile\t9\tid_rsa [withheld]\n"
    );
    assert_eq!(runner.calls(), 2);
}

#[tokio::test]
async fn list_directory_caps_the_entries_and_says_so() {
    let listing: String = (0..1005).map(|index| format!("file\t1\tn{index}\n")).collect();
    let runner = resolving("/srv", listing.as_bytes(), &[]);

    let output = run(&ListDirectory, &runner, json!({"path": "/srv"})).await.unwrap();

    assert_eq!(output.text.lines().count(), 1000);
    assert!(output.truncated);
    assert!(runner.commands()[1].ends_with("| head -n 1001"));
}

#[tokio::test]
async fn list_directory_failures_are_fixed_reasons() {
    let runner = porthmos_vfs::testing::FakeRunner::new();
    runner.respond_with(|command| {
        if command.starts_with("p=") {
            Ok(output(Some(0), b"/srv/file\n", b""))
        } else {
            Ok(output(Some(1), b"", b"cd: not a directory"))
        }
    });
    assert_eq!(
        failure(run(&ListDirectory, &runner, json!({"path": "file"})).await),
        "the command exited with an error"
    );

    let runner = resolving("/srv", b"file\t1\t\xff\n", &[]);
    assert_eq!(run(&ListDirectory, &runner, json!({"path": "/srv"})).await, Err(ToolError::Withheld));
}

#[test]
fn list_directory_preview_is_phase_one_then_the_listing_that_follows() {
    let shown = ListDirectory.preview(&json!({"path": "/srv/a b"})).unwrap();

    let (first, second) = shown.split_once('\n').unwrap();
    assert!(first.starts_with("p='/srv/a b'; if r=$(readlink -f"));
    assert!(second.starts_with(
        "the read command follows once the server has resolved the path: cd -- <resolved path> || exit 1;"
    ));
}

#[tokio::test]
async fn unknown_and_hostile_arguments_are_rejected_without_echoing_values() {
    let secret = ["sk", "-live-", "abc123"].concat();
    let long = "a".repeat(4097);
    let tools: [(&dyn Tool, serde_json::Value); 2] =
        [(&ReadFile, json!({"path": "a"})), (&ListDirectory, json!({"path": "a"}))];

    for (tool, valid) in tools {
        let runner = answering_bytes(Some(0), b"", b"");
        let mut cases = vec![
            json!({}),
            json!({"path": ""}),
            json!({"path": null}),
            json!({"path": 7}),
            json!({"path": ["a"]}),
            json!({"path": "a\0b"}),
            json!({"path": long}),
            json!({"path": "a", "bogus": secret}),
            json!({"path": "a", "path2": "b"}),
            json!([secret]),
            json!(secret),
        ];
        if tool.name() == "read_file" {
            for max in [json!(0), json!(262145), json!(-1), json!(1.5), json!("10"), json!([1]), json!(u64::MAX)] {
                cases.push(json!({"path": "a", "max_bytes": max}));
            }
        } else {
            cases.push(json!({"path": "a", "max_bytes": 10}));
        }
        for arguments in cases {
            let error = tool.preview(&arguments).unwrap_err();
            let shown = format!("{error:?} {error}");
            assert!(!shown.contains(&secret) && !shown.contains("aaaa") && !shown.contains("a\0b"), "{shown:.80}");
            let reason = failure(run(tool, &runner, arguments).await);
            assert_eq!(reason, "the arguments are not valid", "{}", tool.name());
        }
        assert_eq!(runner.calls(), 0, "{}", tool.name());
        assert!(tool.preview(&valid).is_ok());
    }
}

#[test]
fn schemas_name_exactly_the_arguments_each_tool_accepts() {
    let properties = |tool: &dyn Tool| {
        let schema: serde_json::Value = serde_json::from_str(tool.schema()).unwrap();
        let mut keys: Vec<String> = schema["properties"].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        (keys, schema["required"].clone(), schema["additionalProperties"].clone())
    };

    assert_eq!(
        properties(&ReadFile),
        (vec!["max_bytes".to_string(), "offset".to_string(), "path".to_string()], json!(["path"]), json!(false))
    );
    assert_eq!(properties(&ListDirectory), (vec!["path".to_string()], json!(["path"]), json!(false)));
    assert_eq!(ReadFile.risk(), Risk::Read);
    assert_eq!(ListDirectory.risk(), Risk::Read);
}

#[tokio::test]
async fn read_file_rejects_a_path_with_a_trailing_slash_without_running_anything() {
    let runner = resolving("/srv/notes", b"SECRET", &[]);

    for path in ["notes/", "notes//", "/srv/notes/", "/", "./"] {
        let arguments = json!({"path": path});
        assert_eq!(ReadFile.preview(&arguments).unwrap_err(), ArgumentError::Invalid("path".to_string()), "{path}");
        assert_eq!(failure(run(&ReadFile, &runner, arguments).await), "the arguments are not valid", "{path}");
    }
    assert_eq!(runner.calls(), 0);
}

#[cfg(unix)]
mod real_shell {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::tools::testing::{LocalShell, run_on, without_readlink};

    #[tokio::test]
    async fn read_file_never_returns_a_secret_through_a_symlink_in_any_spelling() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        fs::write(root.join(".env"), "SECRET-CONTENT").unwrap();
        fs::write(root.join("readme.txt"), "hello\n").unwrap();
        symlink(".env", root.join("notes")).unwrap();
        for fallback_only in [false, true] {
            if fallback_only {
                fs::remove_dir_all(root.join("shims")).ok();
            }
            let path = fallback_only.then(|| without_readlink(&root));
            let shell = LocalShell { cwd: Some(root.clone()), path };

            for given in ["notes", "notes/", "notes//", "./notes", "./notes/", "notes/."] {
                for absolute in [false, true] {
                    let path = if absolute { format!("{}/{given}", root.display()) } else { given.to_string() };
                    let result = run_on(&ReadFile, &shell, json!({"path": path})).await;
                    assert!(result.is_err(), "{path:?} fallback_only={fallback_only} returned {result:?}");
                }
            }

            let readme = run_on(&ReadFile, &shell, json!({"path": "readme.txt"})).await.unwrap();
            assert_eq!(readme.text, "hello\n");
        }
    }
}

#[tokio::test]
async fn a_max_bytes_cut_through_a_token_never_leaves_part_of_it_in_the_result() {
    let token = github_token();
    let prefix = format!("{} ", "x".repeat(99));
    let content = format!("{prefix}{token} tail\n");
    let redacted = format!("{prefix}[REDACTED:github_token] tail\n");
    for offset in 0..=token.len() {
        let max = prefix.len() + offset;
        let runner = resolving("/srv/a.txt", content.as_bytes(), &[]);

        let result =
            through_broker(agent(), &*runner, "read_file", json!({"path": "a.txt", "max_bytes": max})).await.unwrap();

        assert!(!result.text.contains('q'), "offset {offset}: {}", result.text);
        assert_eq!(result.text, redacted[..max.min(redacted.len())], "offset {offset}");
        assert_eq!(result.truncated, max < redacted.len(), "offset {offset}");
    }
}

#[tokio::test]
async fn the_owner_gets_the_same_cut_at_max_bytes() {
    let runner = resolving("/srv/a.txt", "a\u{e9}\u{e9}".as_bytes(), &[]);

    let result = through_broker(
        Subject::user("you").with_roles([OWNER_ROLE]),
        &*runner,
        "read_file",
        json!({"path": "a.txt", "max_bytes": 2}),
    )
    .await
    .unwrap();

    assert_eq!((result.text.as_str(), result.truncated, result.redactions), ("a", true, 0));
}

#[tokio::test]
async fn comparing_never_reads_a_file_that_holds_secrets() {
    let runner = porthmos_vfs::testing::FakeRunner::new();
    let rules = porthmos_redact::PathRules::new(&[]);
    let context = ToolContext { runner: runner.as_ref(), rules: &rules, desk: None };
    let arguments = serde_json::json!({"first": "/etc/hosts", "second": "/root/.ssh/id_ed25519"});

    assert_eq!(CompareFiles.call(&context, &arguments).await.unwrap_err(), ToolError::Withheld);
    assert!(runner.commands().is_empty());
}

#[tokio::test]
async fn read_file_with_an_offset_skips_that_many_bytes_first() {
    let runner = resolving("/srv/a.txt", b"rest", &[]);
    run(&ReadFile, &runner, json!({"path": "a.txt", "max_bytes": 100, "offset": 8192})).await.unwrap();
    assert_eq!(runner.commands()[1], "tail -c +8193 -- '/srv/a.txt' | head -c 1125");
}
