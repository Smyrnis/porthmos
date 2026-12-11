use serde_json::json;

use super::*;
use crate::tools::testing::{PORTS, answering, failure, run};

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

#[tokio::test]
async fn get_listening_ports_lists_sockets_and_filters() {
    let runner = answering(PORTS);

    let all = run(&GetListeningPorts, &runner, json!({})).await.unwrap();
    let listed = lines(&all.text);
    assert_eq!(listed.len(), 6, "{}", all.text);
    assert!(listed.contains(&"protocol=tcp local=0.0.0.0:22 owner=sshd (pid 812)"), "{}", all.text);
    assert!(listed.contains(&"protocol=tcp local=[::]:80 owner=nginx (pid 905)"), "{}", all.text);
    assert!(listed.iter().any(|line| line.starts_with("protocol=udp local=0.0.0.0:68 owner=dhclient")), "{}", all.text);
    assert!(!all.text.contains("10.0.0.9"), "an established connection is not a listener");

    let ssh = run(&GetListeningPorts, &runner, json!({"filter": "SSHD"})).await.unwrap();
    assert_eq!(lines(&ssh.text), ["protocol=tcp local=0.0.0.0:22 owner=sshd (pid 812)"]);

    let port = run(&GetListeningPorts, &runner, json!({"filter": ":80"})).await.unwrap();
    assert_eq!(lines(&port.text), ["protocol=tcp local=[::]:80 owner=nginx (pid 905)"]);

    let none = run(&GetListeningPorts, &runner, json!({"filter": "no-such-process"})).await.unwrap();
    assert!(none.text.is_empty());
}

#[tokio::test]
async fn a_port_filter_never_reaches_the_remote_command_and_bad_filters_are_refused() {
    let runner = answering(PORTS);
    let long = "x".repeat(101);

    run(&GetListeningPorts, &runner, json!({"filter": "zz-marker; $(id)"})).await.unwrap();
    assert!(!runner.commands()[0].contains("zz-marker"));

    for refused in [json!({"filter": ""}), json!({"filter": long}), json!({"filter": "a\u{0}"}), json!({"filter": 80})]
    {
        assert!(GetListeningPorts.preview(&refused).is_err(), "{refused}");
        assert_eq!(failure(run(&GetListeningPorts, &runner, refused).await), "the arguments are not valid");
    }
    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn a_socket_without_a_visible_owner_is_listed_with_an_unknown_owner() {
    let runner = answering(PORTS.replace("socket:[12001]", "socket:[99999]"));

    let all = run(&GetListeningPorts, &runner, json!({"filter": ":22"})).await.unwrap();

    assert_eq!(lines(&all.text), ["protocol=tcp local=0.0.0.0:22 owner=unknown"]);
}

#[tokio::test]
async fn a_port_check_needs_approval_and_refuses_a_host_that_could_carry_a_command() {
    assert_eq!(CheckPort.risk(), Risk::Execute);
    assert_eq!(CheckPort.caution(&serde_json::json!({"host": "db", "port": 5432})), None);
    for host in ["db'; reboot #", "-oops", "a b", "$(id)"] {
        assert!(CheckPort.preview(&serde_json::json!({"host": host, "port": 80})).is_err(), "{host}");
    }
    assert!(CheckPort.preview(&serde_json::json!({"host": "db"})).is_err());
    assert!(CheckPort.preview(&serde_json::json!({"host": "db", "kind": "lookup"})).is_ok());
}
