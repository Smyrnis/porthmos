use porthmos_redact::PathRules;
use porthmos_vfs::testing::FakeRunner;

use super::*;
use crate::tools::testing::{answering_bytes, failing, output, resolving};

async fn resolve(runner: &FakeRunner, path: &str) -> Result<Resolved, ToolError> {
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner, rules: &rules };
    read_resolved(&context, path, |quoted| format!("cat -- {quoted}")).await
}

fn reason(result: Result<Resolved, ToolError>) -> String {
    match result {
        Err(ToolError::Failed(reason)) => reason,
        Err(other) => panic!("expected a failed result, got {other:?}"),
        Ok(found) => panic!("expected a failed result, got {}", found.path),
    }
}

#[tokio::test]
async fn phase_one_prints_only_the_resolved_path_and_never_reads_content() {
    let runner = resolving("/srv/app/notes.txt", b"content", &[]);

    let found = resolve(&runner, "notes.txt").await.unwrap();

    let commands = runner.commands();
    assert_eq!(commands.len(), 2);
    assert!(commands[0].starts_with("p='notes.txt'; if r=$(readlink -f -- \"$p\""));
    assert!(commands[0].contains("realpath -- \"$p\""));
    for reader in ["cat", "head", "tail", "grep", "less", "sed", "awk", "< "] {
        assert!(!commands[0].split_whitespace().any(|word| word == reader), "phase one uses {reader}");
    }
    assert_eq!(commands[1], "cat -- '/srv/app/notes.txt'");
    assert_eq!(found.path, "/srv/app/notes.txt");
    assert_eq!(found.output.stdout, b"content");
}

#[tokio::test]
async fn the_fallback_refuses_a_symlink_it_cannot_resolve() {
    let runner = resolving("/srv/x", b"", &[]);

    resolve(&runner, "x").await.unwrap();

    let script = &runner.commands()[0];
    assert!(script.contains("[ ! -L \"$p\" ]"), "{script}");
    assert!(script.contains("cd -P"), "{script}");
}

#[tokio::test]
async fn a_given_path_that_matches_a_rule_runs_nothing() {
    let runner = resolving("/srv/x", b"", &[]);

    assert_eq!(resolve(&runner, "/home/u/.env").await.err(), Some(ToolError::Withheld));

    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn a_resolved_path_that_matches_a_rule_stops_before_phase_two() {
    let runner = resolving("/home/u/.env", b"SECRET", &["cat"]);

    assert_eq!(resolve(&runner, "notes.txt").await.err(), Some(ToolError::Withheld));

    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn phase_one_failures_are_fixed_reasons() {
    let secret = ["pass", "word=", "hunter2"].concat();
    for (status, stdout) in [
        (Some(1), "/srv/x\n"),
        (None, "/srv/x\n"),
        (Some(0), ""),
        (Some(0), "\n"),
        (Some(0), "relative\n"),
        (Some(0), "/srv/x"),
    ] {
        let runner = answering_bytes(status, stdout.as_bytes(), secret.as_bytes());

        let reason = reason(resolve(&runner, "x").await);

        assert_eq!(reason, "the path could not be resolved", "{status:?} {stdout:?}");
        assert_eq!(runner.calls(), 1);
    }
}

#[tokio::test]
async fn non_text_phase_one_output_is_withheld() {
    for stdout in [&b"/srv/\xff\n"[..], &b"/srv/a\0b\n"[..]] {
        let runner = answering_bytes(Some(0), stdout, b"");

        assert_eq!(resolve(&runner, "x").await.err(), Some(ToolError::Withheld));
        assert_eq!(runner.calls(), 1);
    }
}

#[tokio::test]
async fn a_runner_error_in_either_phase_is_a_fixed_reason() {
    assert_eq!(reason(resolve(&failing(), "x").await), "the command could not be run");

    let runner = FakeRunner::new();
    runner.respond_with(|command| {
        if command.starts_with("p=") {
            Ok(output(Some(0), b"/srv/x\n", b""))
        } else {
            Err(porthmos_vfs::ProtocolError::new(
                porthmos_vfs::ErrorKind::Other,
                anyhow::anyhow!("connection reset by peer"),
            ))
        }
    });
    let failure = reason(resolve(&runner, "x").await);
    assert_eq!(failure, "the command could not be run");
    assert!(!failure.contains("reset"));
}

#[tokio::test(start_paused = true)]
async fn a_hanging_phase_one_times_out() {
    let runner = resolving("/srv/x", b"", &[]);
    runner.hang();

    assert_eq!(reason(resolve(&runner, "x").await), "the command timed out");
    assert_eq!(runner.calls(), 1);
}

#[test]
fn preview_is_phase_one_then_a_line_about_the_read_that_follows() {
    let shown = preview("a b", |quoted| format!("cat -- {quoted}"));

    let (first, second) = shown.split_once('\n').unwrap();
    assert!(first.starts_with("p='a b'; if r=$(readlink -f"));
    assert_eq!(second, "the read command follows once the server has resolved the path: cat -- <resolved path>");
}

#[cfg(unix)]
mod real_shell {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use porthmos_vfs::CommandRunner;

    use super::*;
    use crate::tools::testing::{LocalShell, with_shims, without_readlink};

    const SECRET: &str = "SECRET-CONTENT";

    fn tree(root: &Path) {
        fs::write(root.join(".env"), SECRET).unwrap();
        symlink(".env", root.join("link")).unwrap();
        symlink("missing", root.join("dangling")).unwrap();
        symlink("sub/..", root.join("up")).unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("nl\nname"), "x").unwrap();
        fs::write(root.join("-dash"), "x").unwrap();
    }

    #[tokio::test]
    async fn the_real_phase_one_script_never_yields_a_symlink_or_an_unwithheld_secret() {
        let rules = PathRules::new(&[]);
        for fallback_only in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().canonicalize().unwrap();
            tree(&root);
            let path = fallback_only.then(|| without_readlink(&root));
            let shell = LocalShell { cwd: Some(root.clone()), path };
            let given_paths = [
                "link",
                "link/",
                "link//",
                "./link/",
                "link/.",
                "dangling",
                "dangling/",
                "up",
                "up/",
                "sub/..",
                "sub/../link",
                "sub",
                "sub/",
                "sub//",
                "nl\nname",
                "-dash",
                "./-dash",
            ];
            for given in given_paths {
                let found = shell.run_with_input("sh -s", resolve_script(given).as_bytes()).await.unwrap();
                let label = format!("{given:?} fallback_only={fallback_only}");
                assert!(!String::from_utf8_lossy(&found.stdout).contains(SECRET), "{label}");
                if found.status != Some(0) {
                    assert!(found.stdout.is_empty(), "{label}");
                    continue;
                }
                let text = String::from_utf8(found.stdout).unwrap();
                let resolved = text.strip_suffix('\n').unwrap_or_else(|| panic!("no newline: {label}"));
                assert!(resolved.starts_with('/'), "{label}: {resolved}");
                assert!(!Path::new(resolved).is_symlink(), "{label}: {resolved} is a symlink");
                if given.starts_with("link") {
                    assert!(rules.withheld(resolved), "{label}: {resolved} reaches .env without being withheld");
                }
            }
            for (given, name) in [("nl\nname", "nl\nname"), ("-dash", "-dash"), ("./-dash", "-dash"), ("sub", "sub")] {
                let found = shell.run_with_input("sh -s", resolve_script(given).as_bytes()).await.unwrap();
                assert_eq!(found.status, Some(0), "{given:?} fallback_only={fallback_only}");
                let expected = format!("{}/{name}\n", root.display());
                assert_eq!(
                    String::from_utf8(found.stdout).unwrap(),
                    expected,
                    "{given:?} fallback_only={fallback_only}"
                );
            }
        }
    }

    async fn resolved_with_shims(shims: &[(&str, &str)]) -> (Option<u32>, String) {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        symlink("missing", root.join("dangling")).unwrap();
        let path = with_shims(&root, shims);
        let shell = LocalShell { cwd: Some(root), path: Some(path) };
        let found = shell.run_with_input("sh -s", resolve_script("dangling").as_bytes()).await.unwrap();
        (found.status, String::from_utf8(found.stdout).unwrap())
    }

    #[tokio::test]
    async fn a_readlink_that_prints_a_partial_path_and_fails_leaves_stdout_empty() {
        let (status, stdout) = resolved_with_shims(&[
            ("readlink", "printf '/partial/dangling\\n'; exit 1"),
            ("realpath", "exit 1"),
        ])
        .await;

        assert_ne!(status, Some(0));
        assert_eq!(stdout, "");
    }

    #[tokio::test]
    async fn only_the_command_that_succeeds_prints_its_path() {
        let (status, stdout) = resolved_with_shims(&[
            ("readlink", "printf '/partial/dangling\\n'; exit 1"),
            ("realpath", "printf '/real/path\\n'"),
        ])
        .await;

        assert_eq!(status, Some(0));
        assert_eq!(stdout, "/real/path\n");
    }

    #[tokio::test]
    async fn read_resolved_on_a_real_shell_withholds_a_link_to_a_secret_in_every_spelling() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        tree(&root);
        let shell = LocalShell { cwd: None, path: None };

        for given in ["link", "link/", "link//"] {
            let rules = PathRules::new(&[]);
            let context = ToolContext { runner: &shell, rules: &rules };
            let path = format!("{}/{given}", root.display());
            let result = read_resolved(&context, &path, |quoted| format!("cat -- {quoted}")).await;
            match result {
                Err(ToolError::Withheld) => {}
                Err(ToolError::Failed(reason)) => assert_eq!(reason, "the path could not be resolved", "{given}"),
                Ok(found) => panic!("{given} was read: {}", String::from_utf8_lossy(&found.output.stdout)),
            }
        }
    }
}
