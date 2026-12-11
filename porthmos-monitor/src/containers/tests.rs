use super::*;
use crate::{LogSource, Privilege, SudoProblem, Token, log_script};

fn token() -> Token {
    Token::from_hex("00112233445566778899aabbccddeeff").unwrap()
}

fn render(body: &str) -> Vec<u8> {
    body.replace("@@T:", &format!("@@{}:", token().as_str())).into_bytes()
}

fn answer(access: &str, rows: &str) -> Vec<u8> {
    render(&format!("@@T:os\nLinux\n@@T:access\n{access}\n@@T:containers\n{rows}@@T:end\n"))
}

fn row(id: &str, name: &str, state: &str) -> String {
    format!("{id}\t{name}\timg:1\t{state}\tUp 2 hours\t0.0.0.0:80->80/tcp\t\"\"\n")
}

fn snapshot(output: &[u8]) -> Box<ContainersSnapshot> {
    match parse_containers(output, &token()) {
        ParsedContainers::Linux(snapshot) => snapshot,
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

fn container(name: &str) -> ContainerRef {
    ContainerRef::new(name).unwrap()
}

fn listed(name: &str, image: &str, state: ContainerState) -> Container {
    Container {
        id: container(name),
        name: name.to_string(),
        image: image.to_string(),
        state,
        status: String::new(),
        ports: String::new(),
        project: None,
    }
}

#[test]
fn a_container_ref_takes_names_and_ids_and_nothing_a_shell_would_read() {
    for good in ["web", "a1b2c3", "my_app-1.2", &"a".repeat(255)] {
        assert_eq!(ContainerRef::new(good).map(|r| r.as_str().to_string()), Some(good.to_string()));
    }
    let long = "a".repeat(256);
    for bad in ["", "-f", "_a", ".a", "a b", "a;rm", "$(x)", "a'", "a\n", "a/b", "a*", "é", long.as_str()] {
        assert!(ContainerRef::new(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn a_listing_is_read_with_state_ports_and_project() {
    let rows = "abc123\tweb\tnginx:1.27\trunning\tUp 3 days\t0.0.0.0:80->80/tcp, :::80->80/tcp\t\"shop\"\n\
                def456\tjob\talpine\texited\tExited (1) 2 months ago\t\t\"\"\n";
    let found = snapshot(&answer("direct", rows));
    assert_eq!(found.privilege, Privilege::Direct);
    assert_eq!(
        found.containers,
        [
            Container {
                id: container("abc123"),
                name: "web".to_string(),
                image: "nginx:1.27".to_string(),
                state: ContainerState::Running,
                status: "Up 3 days".to_string(),
                ports: "0.0.0.0:80->80/tcp, :::80->80/tcp".to_string(),
                project: Some("shop".to_string()),
            },
            Container {
                id: container("def456"),
                name: "job".to_string(),
                image: "alpine".to_string(),
                state: ContainerState::Exited,
                status: "Exited (1) 2 months ago".to_string(),
                ports: String::new(),
                project: None,
            },
        ]
    );
    assert_eq!(snapshot(&answer("sudo", rows)).privilege, Privilege::Sudo);
    assert!(snapshot(&answer("direct", "")).containers.is_empty());
}

#[test]
fn hostile_names_and_statuses_cannot_make_rows_and_are_cleaned() {
    let rows = "abc\tw\u{202e}e\u{7}b\timg\trunning\tUp\u{1b}[31m\t\t\"a\\nfff\\tx\\ty\"\n\
                bad id\tx\timg\trunning\tUp\t\t\"\"\n\
                $(rm)\tx\timg\trunning\tUp\t\t\"\"\n\
                fff\tshort\trow\n\
                ggg\tx\timg\trunning\tUp\t\t\"\"\textra\n\
                hhh\t\u{200b}\timg\trunning\tUp\t\t\"\"\n";
    let found = snapshot(&answer("direct", rows));
    assert_eq!(found.containers.len(), 1);
    let only = &found.containers[0];
    assert_eq!((only.name.as_str(), only.status.as_str()), ("web", "Up[31m"));
    assert_eq!(only.project.as_deref(), Some("a\\nfff\\tx\\ty"));
}

#[test]
fn the_list_is_capped() {
    let rows: String = (0..MAX_CONTAINERS + 5).map(|n| row(&format!("c{n}"), &format!("n{n}"), "running")).collect();
    assert_eq!(snapshot(&answer("direct", &rows)).containers.len(), MAX_CONTAINERS);
}

#[test]
fn each_unavailable_case_is_told_apart() {
    let parsed = |output: &[u8]| parse_containers(output, &token());
    let access = |access: &str| parsed(&render(&format!("@@T:os\nLinux\n@@T:access\n{access}\n@@T:end\n")));
    assert!(matches!(access("missing"), ParsedContainers::NoDocker));
    assert!(matches!(access("down"), ParsedContainers::NotRunning));
    assert!(matches!(access("refused"), ParsedContainers::NoAccess(None)));
    assert!(matches!(
        access("sudofailed\nsudo: a password is required"),
        ParsedContainers::NoAccess(Some(SudoProblem::NeedsPassword))
    ));
    assert!(matches!(
        access("sudofailed\nme is not in the sudoers file."),
        ParsedContainers::NoAccess(Some(SudoProblem::NotAllowed))
    ));
    assert!(matches!(
        access("sudofailed\nsh: 1: sudo: not found"),
        ParsedContainers::NoAccess(Some(SudoProblem::NotInstalled))
    ));
    assert!(matches!(access("sudofailed\nCannot connect to the Docker daemon"), ParsedContainers::NotRunning));
    assert!(matches!(
        access("sudofailed\nSorry, user me is not allowed to execute '/usr/bin/docker version' as root on web."),
        ParsedContainers::NoAccess(None)
    ));
    assert!(matches!(
        parsed(&render("@@T:os\nDarwin\n@@T:end\n")),
        ParsedContainers::Unsupported { os } if os == "Darwin"
    ));
    assert!(matches!(parsed(b"nonsense"), ParsedContainers::Garbled));
    assert!(matches!(access("what"), ParsedContainers::Garbled));
    let cut = render("@@T:os\nLinux\n@@T:access\ndirect\n@@T:containers\nabc\tweb");
    assert!(matches!(parsed(&cut), ParsedContainers::Garbled));
    assert!(matches!(parsed(&answer("direct", "!failed\n")), ParsedContainers::Garbled));
}

#[test]
fn sudo_is_only_tried_after_a_permission_refusal_and_never_when_not_allowed() {
    let never = containers_command(&token(), SudoFallback::Never);
    assert!(!never.contains("sudo -n"), "{never}");
    let allowed = containers_command(&token(), SudoFallback::Allowed);
    let refusal = allowed.find("*\"permission denied\"*)").expect("a permission branch");
    assert!(allowed.find("sudo -n").expect("sudo") > refusal);
    for script in [&never, &allowed] {
        assert!(script.contains("command -v docker"));
        assert!(script.contains("*\"permission denied\"*)"));
        assert!(script.contains(&format!("@@{}:%s", token().as_str())));
        for line in script.lines().filter(|line| line.contains("$D ps") || line.contains("docker version")) {
            assert!(line.contains("</dev/null"), "{line}");
        }
        assert!(script.contains("head -n 1001"));
    }
}

#[test]
fn containers_are_filtered_and_running_ones_come_first() {
    let all = [
        listed("zeta", "nginx", ContainerState::Running),
        listed("alpha", "postgres", ContainerState::Exited),
        listed("beta", "redis", ContainerState::Paused),
        listed("gamma", "Nginx:alpine", ContainerState::Created),
    ];
    let names = |text: &str, filter| -> Vec<&str> {
        arranged_containers(&all, text, filter).iter().map(|c| c.name.as_str()).collect()
    };
    assert_eq!(names("", ContainerFilter::All), ["beta", "zeta", "alpha", "gamma"]);
    assert_eq!(names("", ContainerFilter::Running), ["beta", "zeta"]);
    assert_eq!(names("", ContainerFilter::Stopped), ["alpha", "gamma"]);
    assert_eq!(names("nginx", ContainerFilter::All), ["zeta", "gamma"]);
    assert_eq!(names("ALP", ContainerFilter::All), ["alpha", "gamma"]);
}

#[test]
fn each_state_offers_only_the_actions_docker_accepts() {
    use ContainerState::*;
    use ContainerVerb::*;
    let offered = |state| -> Vec<ContainerVerb> {
        [Start, Stop, Restart, Remove].into_iter().filter(|&verb| container_allows(state, verb)).collect()
    };
    assert_eq!(offered(Running), [Stop, Restart]);
    assert_eq!(offered(Restarting), [Stop, Restart]);
    assert_eq!(offered(Paused), [Stop]);
    assert_eq!(offered(Created), [Start, Remove]);
    assert_eq!(offered(Exited), [Start, Remove]);
    assert_eq!(offered(Dead), [Remove]);
    assert_eq!(offered(Removing), []);
    assert_eq!(offered(Other), []);
}

#[test]
fn action_commands_use_fixed_verbs_and_remove_never_forces() {
    let web = container("web");
    let direct = |verb| container_command(verb, &web, Privilege::Direct);
    assert_eq!(direct(ContainerVerb::Start), "docker start web </dev/null");
    assert_eq!(direct(ContainerVerb::Restart), "docker restart web </dev/null");
    assert_eq!(direct(ContainerVerb::Remove), "docker rm web </dev/null");
    assert_eq!(container_command(ContainerVerb::Stop, &web, Privilege::Sudo), "sudo -n docker stop web </dev/null");
    assert_eq!(shell_command(&web, Privilege::Direct), "docker exec -it web sh");
    assert_eq!(shell_command(&web, Privilege::Sudo), "sudo docker exec -it web sh");
}

const INSPECT: &str = "image\t\"postgres:16\"\n\
created\t\"2026-09-01T10:00:00.5Z\"\n\
state\t\"exited\"\n\
exit\t137\n\
restart\t\"unless-stopped\"\n\
path\t\"sh\"\n\
arg\t\"-c\"\n\
arg\t\"echo \\\"a b\\\" \\\\ done\"\n\
port\t5432/tcp\t0.0.0.0:5433\t:::5433\n\
port\t80/tcp\n\
mount\tvolume\t\"/var/lib/docker/volumes/data/_data\"\t\"/data\"\ttrue\n\
mount\tbind\t\"/etc/app\"\t\"/config\"\tfalse\n\
network\t\"shop_default\"\n\
env\t\"POSTGRES_PASSWORD\"\n\
env\t\"PATH=/leaked\"\n\
env\t\"\"\n\
project\t\"shop\"\n\
service\t\"db\"\n";

fn read(body: &str) -> ParsedInspect {
    parse_inspect(&render(&format!("@@T:os\nLinux\n@@T:inspect\n{body}@@T:end\n")), &token())
}

fn inspected(body: &str) -> Option<ContainerDetails> {
    match read(body) {
        ParsedInspect::Found(details) => Some(*details),
        _ => None,
    }
}

#[test]
fn inspect_asks_for_environment_names_only() {
    let command = inspect_command(&token(), &container("web"), Privilege::Direct);
    assert!(command.contains(r#"{{range .Config.Env}}env{{"\t"}}{{json (index (split . "=") 0)}}{{println}}{{end}}"#));
    assert_eq!(command.matches(".Config.Env").count(), 1);
    assert!(command.contains("docker inspect --type container --format '"));
    assert!(command.contains("' web </dev/null"));
    assert!(!command.contains("sudo"));
    assert!(inspect_command(&token(), &container("web"), Privilege::Sudo).contains("sudo -n docker inspect"));

    let details = inspected(INSPECT).unwrap();
    assert_eq!(
        details,
        ContainerDetails {
            image: "postgres:16".to_string(),
            created: "2026-09-01T10:00:00.5Z".to_string(),
            state: ContainerState::Exited,
            exit_code: Some(137),
            restart_policy: "unless-stopped".to_string(),
            command: r#"sh -c echo "a b" \ done"#.to_string(),
            ports: vec!["5432/tcp -> 0.0.0.0:5433, :::5433".to_string(), "80/tcp".to_string()],
            mounts: vec![
                "volume /var/lib/docker/volumes/data/_data -> /data".to_string(),
                "bind /etc/app -> /config (ro)".to_string(),
            ],
            networks: vec!["shop_default".to_string()],
            project: Some("shop".to_string()),
            service: Some("db".to_string()),
            env_names: vec!["POSTGRES_PASSWORD".to_string(), "PATH".to_string()],
        }
    );
    assert!(matches!(read(""), ParsedInspect::Garbled));
    assert!(matches!(parse_inspect(b"nonsense", &token()), ParsedInspect::Garbled));
    assert!(matches!(parse_inspect(&render("@@T:os\nDarwin\n@@T:end\n"), &token()), ParsedInspect::Unsupported));
}

#[test]
fn each_docker_error_is_told_apart() {
    let cases = [
        ("Error response from daemon: No such container: web", DockerProblem::NoSuchContainer),
        ("Error: No such object: web", DockerProblem::NoSuchContainer),
        ("permission denied while trying to connect to the Docker daemon socket", DockerProblem::NoAccess),
        ("sh: 1: docker: not found", DockerProblem::NoDocker),
        ("bash: docker: command not found", DockerProblem::NoDocker),
        ("Cannot connect to the Docker daemon at unix:///x. Is the docker daemon running?", DockerProblem::NotRunning),
        ("failed to connect to the docker API at unix:///x", DockerProblem::NotRunning),
    ];
    for (text, problem) in cases {
        assert_eq!(docker_problem(text), Some(problem), "{text}");
        assert!(matches!(read(&format!("{text}\n")), ParsedInspect::Problem(found) if found == problem), "{text}");
    }
    assert_eq!(docker_problem("something else"), None);
    let warned = format!("WARNING: config.json: permission denied\n{INSPECT}");
    assert!(matches!(read(&warned), ParsedInspect::Found(_)));
}

#[test]
fn multi_line_values_cannot_inject_inspect_fields() {
    let details = inspected("image\t\"x\"\narg\t\"a\\nenv\\t\\\"SECRET\\\"\"\n").unwrap();
    assert!(details.env_names.is_empty());
    assert!(details.command.contains("\\n"));
    let command = inspect_command(&token(), &container("web"), Privilege::Direct);
    let template = command.split('\'').find(|part| part.starts_with("image{{")).unwrap();
    for free in [".Config.Image", ".Created", ".State.Status", ".Path", "$name"] {
        assert!(template.contains(&format!("json {free}")), "{free}");
    }
}

#[test]
fn a_container_log_follows_both_streams_with_the_chosen_privilege() {
    let source = |privilege| LogSource::Container { container: container("web"), privilege };
    assert_eq!(
        log_script(&source(Privilege::Sudo), 200).unwrap(),
        crate::change_script("exec sudo -n docker logs -f --tail 200 web 2>&1 </dev/null")
    );
    assert_eq!(
        log_script(&source(Privilege::Direct), 999_999).unwrap(),
        crate::change_script("exec docker logs -f --tail 5000 web 2>&1 </dev/null")
    );
}
