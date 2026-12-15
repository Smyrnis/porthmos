use super::*;

fn check(kind: CheckKind, host: &str, port: &str) -> Check {
    Check::new(kind, host, port).expect("a valid check")
}

fn port() -> Check {
    check(CheckKind::Port, "db.internal", "5432")
}

#[cfg(target_os = "linux")]
fn run(check: &Check) -> CheckOutcome {
    let output = std::process::Command::new("sh").arg("-c").arg(check_script(check)).output().unwrap();
    parse_check(check, &output.stdout).expect("a readable answer")
}

#[test]
fn only_host_names_and_addresses_are_accepted() {
    for host in ["example.com", "10.0.0.1", "::1", "fe80::1", "my_host", " padded.example "] {
        assert!(Check::new(CheckKind::Ping, host, "").is_some(), "{host}");
    }
    let long = "a".repeat(254);
    for host in
        ["", " ", "-c", "a b", "a;id", "a'b", "$(id)", "`id`", "a|b", "a&b", "a\nb", "a/b", "http://x", "é", &long]
    {
        assert!(Check::new(CheckKind::Ping, host, "").is_none(), "{host:?}");
    }
}

#[test]
fn a_port_check_needs_a_port_in_range() {
    for port in ["", "0", "65536", "-1", "80;id", "http"] {
        assert!(Check::new(CheckKind::Port, "host", port).is_none(), "{port:?}");
    }
    assert!(Check::new(CheckKind::Lookup, "host", "nonsense").is_some());
    assert_eq!(check(CheckKind::Port, "host", " 443 ").target(), "host:443");
    assert_eq!(check(CheckKind::Port, "::1", "22").target(), "[::1]:22");
}

#[test]
fn port_answers_are_told_apart() {
    let outcome = |text: &str| parse_check(&port(), text.as_bytes()).unwrap();

    assert_eq!(outcome("\n@porthmos bash 0 1000000000 1012000000\n"), CheckOutcome::Open { millis: Some(12) });
    assert_eq!(outcome("\n@porthmos nc 0 17N 18N\n"), CheckOutcome::Open { millis: None });
    assert_eq!(outcome("bash: connect: Connection refused\n@porthmos bash 1 1 2\n"), CheckOutcome::Refused);
    assert_eq!(outcome("\n@porthmos bash 124 1 2\n"), CheckOutcome::TimedOut);
    assert_eq!(outcome("bash: db: Name or service not known\n@porthmos bash 1 1 2\n"), CheckOutcome::NotResolved);
    assert_eq!(outcome("nc: connect: Network is unreachable\n@porthmos nc 1 1 2\n"), CheckOutcome::Unreachable);
    assert_eq!(outcome("odd\u{202e} thing\n@porthmos nc 1 1 2\n"), CheckOutcome::Failed("odd thing".into()));
    assert_eq!(outcome("\n@porthmos none 127 - -\n"), CheckOutcome::NoTool);
    assert_eq!(parse_check(&port(), b"cut off"), None);
}

#[test]
fn ping_summaries_from_iputils_and_busybox_are_read() {
    let ping = check(CheckKind::Ping, "host", "");
    let iputils = "4 packets transmitted, 4 received, 0% packet loss, time 3004ms\nrtt min/avg/max/mdev = 0.031/0.042/0.050/0.007 ms\n@porthmos ping 0 - -\n";
    let busybox = "4 packets transmitted, 3 packets received, 25% packet loss\nround-trip min/avg/max = 1.100/2.250/3.000 ms\n@porthmos ping 0 - -\n";
    let silent = "4 packets transmitted, 0 received, 100% packet loss, time 3070ms\n@porthmos ping 1 - -\n";

    assert_eq!(
        parse_check(&ping, iputils.as_bytes()).unwrap(),
        CheckOutcome::Replies { sent: 4, received: 4, average: Some("0.0".into()) }
    );
    assert_eq!(
        parse_check(&ping, busybox.as_bytes()).unwrap(),
        CheckOutcome::Replies { sent: 4, received: 3, average: Some("2.2".into()) }
    );
    assert_eq!(parse_check(&ping, silent.as_bytes()).unwrap(), CheckOutcome::NoReply { sent: 4 });
}

#[test]
fn lookup_lists_each_address_once() {
    let lookup = check(CheckKind::Lookup, "host", "");
    let found = "10.0.0.1 STREAM host\n10.0.0.1 DGRAM\n::1 STREAM\n@porthmos getent 0 - -\n";

    assert_eq!(
        parse_check(&lookup, found.as_bytes()).unwrap(),
        CheckOutcome::Addresses(vec!["10.0.0.1".into(), "::1".into()])
    );
    assert_eq!(parse_check(&lookup, b"\n@porthmos getent 2 - -\n").unwrap(), CheckOutcome::NotResolved);
}

#[cfg(target_os = "linux")]
#[test]
fn the_scripts_run_on_a_real_shell() {
    // The listener stays bound for the whole test so no other process can take the port. Nothing
    // listens on the same port of another loopback address, which is what refuses the second check.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    assert!(matches!(run(&check(CheckKind::Port, "127.0.0.1", &port)), CheckOutcome::Open { .. }));
    assert_eq!(run(&check(CheckKind::Port, "127.0.0.2", &port)), CheckOutcome::Refused);
    let CheckOutcome::Addresses(found) = run(&check(CheckKind::Lookup, "localhost", "")) else {
        panic!("localhost resolves")
    };
    assert!(!found.is_empty());
}
