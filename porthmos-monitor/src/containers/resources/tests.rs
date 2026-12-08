use super::*;

const ID: &str = "sha256:aaaabbbbccccddddeeeeffff0000111122223333";

fn answer(token: &Token, rows: &str, used: &str) -> Vec<u8> {
    let t = token.as_str();
    format!("@@{t}:os\nLinux\n@@{t}:access\ndirect\n@@{t}:resources\n{rows}@@{t}:used\n{used}@@{t}:end\n").into_bytes()
}

fn rows(kind: ResourceKind, listed: &str, used: &str) -> Vec<Resource> {
    let token = Token::new();
    parse_resources(&answer(&token, listed, used), &token, kind).expect("a list").rows
}

fn reference(text: &str) -> ResourceRef {
    ResourceRef::new(text).expect("a safe reference")
}

#[test]
fn references_that_a_shell_could_read_are_refused() {
    for text in ["web", "repo/name:1.2", ID, "reg.local:5000/a@sha256:ab"] {
        assert!(ResourceRef::new(text).is_some(), "{text}");
    }
    for text in ["", "-f", "a b", "a;id", "$(id)", "a'b", "a\nb", "<none>", "a|b", "*"] {
        assert!(ResourceRef::new(text).is_none(), "{text:?}");
    }
}

#[test]
fn images_are_named_by_tag_or_id_and_know_who_uses_them() {
    let listed = format!("{ID}\tnginx\t1.27\t180MB\t2 days ago\nsha256:ffff\t<none>\t<none>\t5MB\t1 year ago\n");
    let used = format!("{ID}\t/web\n{ID}\t/web\n");

    let found = rows(ResourceKind::Images, &listed, &used);

    assert_eq!(found[0].reference.as_str(), "nginx:1.27");
    assert_eq!(found[0].used_by, ["web"]);
    assert_eq!(found[1].reference.as_str(), "sha256:ffff");
    assert!(!resource_allows(ResourceKind::Images, &found[0], ResourceVerb::Remove));
    assert!(resource_allows(ResourceKind::Images, &found[1], ResourceVerb::Remove));
    assert!(!resource_allows(ResourceKind::Images, &found[1], ResourceVerb::Down));
}

#[test]
fn builtin_and_used_networks_cannot_be_removed() {
    let listed = "bridge\tbridge\tlocal\nfront\tbridge\tlocal\nspare\tbridge\tlocal\n";

    let found = rows(ResourceKind::Networks, listed, "front\t/web\n");
    let removable: Vec<&str> = found
        .iter()
        .filter(|row| resource_allows(ResourceKind::Networks, row, ResourceVerb::Remove))
        .map(|row| row.name.as_str())
        .collect();

    assert_eq!(removable, ["spare"]);
}

#[test]
fn compose_projects_are_grouped_from_their_containers() {
    let listed = "shop\tweb\trunning\tshop-web-1\nshop\tdb\texited\tshop-db-1\n\t\trunning\tlone\n";

    let found = rows(ResourceKind::Projects, listed, "");

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].columns, ["1/2", "db, web"]);
    assert_eq!(found[0].used_by, ["shop-db-1", "shop-web-1"]);
}

#[test]
fn a_failed_listing_and_a_missing_docker_are_reported() {
    let token = Token::new();
    let failed = answer(&token, "!failed\n", "");
    let t = token.as_str();
    let missing = format!("@@{t}:os\nLinux\n@@{t}:access\nmissing\n@@{t}:end\n");

    assert!(matches!(parse_resources(&failed, &token, ResourceKind::Volumes), Err(ParsedContainers::Garbled)));
    assert!(matches!(
        parse_resources(missing.as_bytes(), &token, ResourceKind::Volumes),
        Err(ParsedContainers::NoDocker)
    ));
}

#[test]
fn details_keep_variable_names_only() {
    let token = Token::new();
    let t = token.as_str();
    let output = format!(
        "@@{t}:os\nLinux\n@@{t}:inspect\nenv\t\"PASSWORD=hunter2\"\nenv\t\"PATH\"\ncommand\t\"nginx\"\ncommand\t\"-g\"\n@@{t}:end\n"
    );

    let details = parse_resource_inspect(output.as_bytes(), &token).unwrap();

    assert_eq!(details[0], (ResourceDetail::EnvNames, "PASSWORD, PATH".to_string()));
    assert_eq!(details[1], (ResourceDetail::Command, "nginx -g".to_string()));
}

#[test]
fn actions_never_force_and_down_keeps_volumes() {
    let target = reference("shop");
    for kind in [ResourceKind::Images, ResourceKind::Volumes, ResourceKind::Networks] {
        let command = resource_command(kind, &target, ResourceVerb::Remove, Privilege::Direct).unwrap();
        assert!(command.contains(" rm shop ") && !command.contains("-f") && !command.contains("force"), "{command}");
    }
    let down = resource_command(ResourceKind::Projects, &target, ResourceVerb::Down, Privilege::Sudo).unwrap();
    assert_eq!(down, "cd / && sudo -n docker compose -p shop down </dev/null");
    assert_eq!(resource_command(ResourceKind::Projects, &target, ResourceVerb::Remove, Privilege::Direct), None);
    assert_eq!(
        resource_command(ResourceKind::Projects, &reference("a/b"), ResourceVerb::Stop, Privilege::Direct),
        None
    );
}

#[test]
fn prune_pull_and_up_from_a_file_build_the_expected_commands() {
    let command = |task: DockerTask| docker_task_command(&task, Privilege::Direct);
    assert_eq!(command(DockerTask::Prune(ResourceKind::Images)).unwrap(), "docker image prune -f </dev/null");
    assert_eq!(command(DockerTask::Prune(ResourceKind::Volumes)).unwrap(), "docker volume prune -f </dev/null");
    assert_eq!(command(DockerTask::Prune(ResourceKind::Networks)).unwrap(), "docker network prune -f </dev/null");
    assert_eq!(command(DockerTask::Prune(ResourceKind::Projects)), None);
    let image = ResourceRef::new("nginx:latest").unwrap();
    assert_eq!(command(DockerTask::Pull(image)).unwrap(), "docker pull nginx:latest </dev/null");
    assert_eq!(
        command(compose_file(" /srv/it's;here/compose.yml ").unwrap()).unwrap(),
        r"cd / && docker compose -f '/srv/it'\''s;here/compose.yml' up -d </dev/null"
    );
    for path in ["", "compose.yml", "-f", "/a\nb", "/a\0b"] {
        assert_eq!(compose_file(path), None, "{path:?}");
        assert_eq!(command(DockerTask::UpFile(path.to_string())), None, "{path:?}");
    }
}

#[cfg(unix)]
#[test]
fn up_hands_compose_every_file_the_project_was_made_from() {
    let fake = r#"docker() {
  case "$1" in
    ps) echo abc ;;
    inspect) case "$3" in *working_dir*) echo / ;; *) echo '/a b.yml,/*' ;; esac ;;
    compose) for a in "$@"; do echo "[$a]"; done ;;
  esac
}
"#;
    let project = ResourceRef::new("shop").unwrap();
    let script = resource_command(ResourceKind::Projects, &project, ResourceVerb::Up, Privilege::Direct).unwrap();

    let output = std::process::Command::new("sh").arg("-c").arg(format!("{fake}{script}")).output().unwrap();

    let expected = "[compose]\n[-p]\n[shop]\n[--project-directory]\n[/]\n[-f]\n[/a b.yml]\n[-f]\n[/*]\n[up]\n[-d]\n";
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{}", String::from_utf8_lossy(&output.stderr));
}
