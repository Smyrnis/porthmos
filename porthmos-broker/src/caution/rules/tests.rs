use super::*;

fn rules(allow: &[&str], deny: &[&str]) -> CommandRules {
    let owned = |list: &[&str]| list.iter().map(|rule| rule.to_string()).collect();
    CommandRules { allow: owned(allow), deny: owned(deny) }
}

#[test]
fn a_star_stands_for_anything_and_a_trailing_one_for_nothing_too() {
    let listed = rules(&["df -h", "systemctl status *", "journalctl * -n *"], &[]);
    for command in ["df -h", "  df   -h ", "systemctl status", "systemctl status nginx", "journalctl -u web -n 50"] {
        assert_eq!(listed.judge(command), Ruling::Allowed, "{command}");
    }
    for command in ["df", "df -h /", "systemctl statusx", "systemctl restart nginx", "journalctl -u web"] {
        assert_eq!(listed.judge(command), Ruling::Unlisted, "{command}");
    }
}

#[test]
fn every_part_of_a_command_must_be_allowed() {
    let listed = rules(&["uptime", "df *", "grep *"], &[]);
    for command in ["uptime; df -h", "df -h | grep sda", "uptime && df >/dev/null", "df -h 2>&1"] {
        assert_eq!(listed.judge(command), Ruling::Allowed, "{command}");
    }
    for command in [
        "uptime; id",
        "uptime && rm x",
        "df | sh",
        "uptime\nid",
        "uptime & id",
        "df $(id)",
        "df `id`",
        "df \"$(id)\"",
        "df $HOME",
        "df /*",
        "df {a,b}",
        "df > /etc/passwd",
        "df >> log",
        "df >& log",
        "df > 1x",
        "grep x < /etc/shadow",
        "grep x <<EOF",
        "PATH=/tmp uptime",
        "sudo uptime",
        "/tmp/uptime",
        "uptime 'unclosed",
        "",
        "# uptime",
    ] {
        assert_eq!(listed.judge(command), Ruling::Unlisted, "{command:?}");
    }
}

#[test]
fn a_denied_command_is_found_behind_prefixes_paths_and_shells() {
    let listed = rules(&["*"], &["reboot", "rm *", "systemctl stop *"]);
    for command in [
        "reboot",
        "rm -rf /tmp/x",
        "/bin/rm x",
        "sudo rm x",
        "sudo -u root rm x",
        "sudo --unknown rm x",
        "nohup nice -n 5 reboot",
        "env A=1 reboot",
        "A=1 reboot",
        "uptime; rm x",
        "uptime | xargs rm",
        "if true; then reboot; fi",
        "sh -c 'rm x'",
        "sudo bash -lc 'uptime; reboot'",
        "'r'm x",
        "\\rm x",
        "sudo systemctl stop nginx",
    ] {
        assert_eq!(listed.judge(command), Ruling::Denied, "{command}");
    }
    for command in ["grep reboot /var/log/syslog", "echo 'rm x'", "systemctl status nginx", "rmdir x"] {
        assert_ne!(listed.judge(command), Ruling::Denied, "{command}");
    }
}

#[test]
fn no_rules_change_nothing() {
    assert_eq!(CommandRules::default().judge("uptime"), Ruling::Unlisted);
    assert_eq!(rules(&["", "   "], &["", " "]).judge("uptime"), Ruling::Unlisted);
}

#[test]
fn commands_that_only_report_the_state_of_the_machine_count_as_read_only() {
    for command in [
        "df -h /",
        "uptime",
        "hostname",
        "ls -la /var/log",
        "ps aux | grep nginx",
        "ps aux | head -20",
        "ss -tlnp | wc -l",
        "systemctl status nginx",
        "ip addr show",
        "docker ps",
        "free -m; df -h",
    ] {
        assert!(is_read_only(command), "{command}");
    }
}

#[test]
fn anything_that_reads_files_writes_expands_or_changes_something_is_not_read_only() {
    for command in [
        "cat /etc/passwd",
        "tail -f /var/log/syslog",
        "ls > /etc/x",
        "ls $HOME",
        "ls `id`",
        "FOO=1 ls",
        "/tmp/evil/ls",
        "ps aux | grep nginx /etc/shadow",
        "ps aux | tail -f",
        "ip addr add 10.0.0.1/24 dev eth0",
        "systemctl restart nginx",
        "docker rm web",
        "df; rm x",
        "sort -o /etc/x",
        "grep password /etc/shadow",
        "",
    ] {
        assert!(!is_read_only(command), "{command:?}");
    }
}
