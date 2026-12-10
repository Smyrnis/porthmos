use super::*;

#[test]
fn well_known_ports_have_their_usual_name() {
    for (port, name) in [
        (22, "SSH"),
        (21, "FTP"),
        (2121, "FTP"),
        (80, "HTTP"),
        (8080, "HTTP"),
        (8081, "HTTP"),
        (443, "HTTPS"),
        (5432, "PostgreSQL"),
        (6379, "Redis"),
        (3306, "MySQL"),
        (11434, "Ollama"),
        (2222, "SSH (alt)"),
    ] {
        assert_eq!(common_use(port), Some(name), "{port}");
    }
}

#[test]
fn an_unknown_port_has_no_name() {
    assert_eq!(common_use(0), None);
    assert_eq!(common_use(40249), None);
    assert_eq!(common_use(u16::MAX), None);
}

#[test]
fn no_port_is_listed_twice() {
    for (index, (port, _)) in COMMON.iter().enumerate() {
        assert!(COMMON[index + 1..].iter().all(|(other, _)| other != port), "{port}");
    }
}
