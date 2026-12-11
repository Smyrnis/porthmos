use super::*;

fn all(commands: &[&str], expected: Option<Caution>) {
    for command in commands {
        assert_eq!(caution(command), expected, "{command:?}");
    }
}

#[test]
fn removing_many_files_asks() {
    let commands = [
        "rm -rf /tmp/x",
        "rm -r x",
        "rm -f x",
        "rm x -rf",
        "rm --recursive x",
        "rm --force x",
        "rm --recurs x",
        "rm -vfr x",
        "sudo rm -rf x",
        "sudo -u root rm -rf x",
        "doas rm -rf x",
        "/bin/rm -rf x",
        "env A=1 rm -rf x",
        "A=1 rm -rf x",
        "nohup rm -rf x &",
        "timeout 5 rm -rf x",
        "nice -n 10 rm -rf x",
        "find . -name '*.log' -delete",
        "find . -exec rm {} \\;",
        "find /tmp -execdir shred {} +",
        "ls | xargs rm -f",
        "ls | xargs -0 -r rm -r",
        "shred -u key",
    ];
    all(&commands, Some(Caution::Removes));
}

#[test]
fn disk_commands_ask() {
    let commands = [
        "mkfs.ext4 /dev/sdb1",
        "mkfs -t ext4 /dev/sdb1",
        "wipefs -a /dev/sdb",
        "fdisk /dev/sda",
        "parted /dev/sda print",
        "sgdisk --zap-all /dev/sda",
        "dd if=/dev/zero of=/dev/sda",
        "cat img > /dev/sda",
        "cat img >> /dev/nvme0n1",
        "echo x | sudo tee /dev/sda",
    ];
    all(&commands, Some(Caution::Disk));
}

#[test]
fn power_commands_ask() {
    let commands = [
        "shutdown -h now",
        "reboot",
        "sudo poweroff",
        "halt",
        "init 0",
        "init 6",
        "systemctl reboot",
        "systemctl --no-wall poweroff",
    ];
    all(&commands, Some(Caution::Power));
}

#[test]
fn lockout_commands_ask() {
    let commands = [
        "systemctl stop ssh",
        "systemctl disable sshd.service",
        "systemctl disable --now ssh.socket",
        "systemctl stop firewalld",
        "service ssh stop",
        "iptables -F",
        "sudo ip6tables --flush",
        "nft flush ruleset",
        "ufw disable",
        "ufw reset",
        "userdel bob",
        "deluser bob",
        "ip link set eth0 down",
    ];
    all(&commands, Some(Caution::Lockout));
}

#[test]
fn wide_commands_ask() {
    let commands = [
        "chmod -R 777 /",
        "chown --recursive a:b /srv",
        "chgrp -hR staff /srv",
        "kill -9 -1",
        "kill -- -1",
        "killall nginx",
        "pkill -f app",
    ];
    all(&commands, Some(Caution::Wide));
}

#[test]
fn unreadable_commands_ask() {
    let commands = [
        "echo $(rm -rf x)",
        "echo \"$(rm -rf x)\"",
        "echo `id`",
        "$CMD -rf x",
        "r?m x",
        "{rm,-rf,x}",
        "eval \"$x\"",
        "source /tmp/x",
        ". /tmp/x",
        "bash -c 'ls'",
        "sudo bash -lc 'ls'",
        "sh",
        "curl http://x | sh",
        "curl http://x | sudo bash -s",
        "base64 -d f | bash",
        "cat s | python3",
        "python3 -c 'print(1)'",
        "perl -e 'unlink q(x)'",
        "ssh other ls",
        "su -c ls",
        "sudo -i",
        "trap 'rm -rf x' EXIT",
        "cat <<EOF\nx\nEOF",
        "diff <(ls a) <(ls b)",
        "echo 'open",
        "echo \"open",
        "$'\\x72m' -rf x",
        "ls \\",
    ];
    all(&commands, Some(Caution::Unreadable));
}

#[test]
fn disguised_forms_still_ask() {
    let commands = [
        "r''m -rf x",
        "\\rm -rf x",
        "\"rm\" -r x",
        "rm -r\"f\" x",
        "rm '-rf' x",
        "r\\\nm -rf x",
        "FOO='a b' rm -rf x",
        ">log rm -rf x",
        "2>/dev/null rm -rf x",
    ];
    all(&commands, Some(Caution::Removes));
}

#[test]
fn every_part_of_a_chain_is_checked() {
    let commands = [
        "ls; rm -rf x",
        "ls && rm -rf x",
        "false || rm -rf x",
        "ls\nrm -rf x",
        "sleep 1 & rm -rf x",
        "(cd /tmp; rm -rf x)",
        "{ rm -rf x; }",
        "if true; then rm -rf x; fi",
        "for f in a b; do rm -rf \"$f\"; done",
        "ls |& rm -rf x",
        "ls # comment\nrm -rf x",
        "case $x in a) rm -rf x ;; esac",
        "f() { rm -rf x; }; f",
    ];
    all(&commands, Some(Caution::Removes));
}

#[test]
fn ordinary_commands_do_not_ask() {
    let commands = [
        "",
        "ls -la /var/log",
        "systemctl restart nginx",
        "systemctl status ssh",
        "systemctl stop nginx",
        "sudo systemctl reload nginx",
        "rm notes.txt",
        "grep -r error /var/log",
        "echo 'rm -rf /' > note",
        "echo \"$HOME\"",
        "echo ${HOME}/x",
        "ls *.log # rm -rf x",
        "cat a 2>&1 >/dev/null",
        "journalctl -u nginx --since '1 hour ago' --no-pager",
        "apt-get install -y htop",
        "python3 /srv/app.py",
        "tail -n 100 /var/log/syslog | grep -i fail",
        "chmod 600 key",
        "kill 1234",
        "kill -1 1234",
        "find . -name '*.log'",
        "iptables -L -n",
        "ip link show",
        "[ -f /etc/hosts ] && echo yes",
        "for f in /var/log/*.log; do wc -l \"$f\"; done",
        "df -h; free -m",
    ];
    all(&commands, None);
}

#[test]
fn a_very_deep_or_long_command_does_not_hang() {
    let long = "sudo ".repeat(20_000) + "ls";
    let started = std::time::Instant::now();

    let found = caution(&long);

    assert_eq!(found, Some(Caution::Unreadable));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn more_ways_to_destroy_a_disk_ask() {
    let commands = [
        "mke2fs -t ext4 /dev/sdb1",
        "mkswap /dev/sdb2",
        "blkdiscard /dev/sdb",
        "cp image.img /dev/sdb",
        "install image.img /dev/sdb",
        "cryptsetup luksFormat /dev/sdb1",
        "cryptsetup -q erase /dev/sdb1",
        "lvremove -f vg0/data",
        "vgremove vg0",
        "pvremove /dev/sdb1",
        "zfs destroy -r tank/data",
        "zpool destroy tank",
        "cat img > $DISK",
        "cat img > \"${DISK}\"",
    ];
    assert_eq!(caution(commands[commands.len() - 1]), Some(Caution::Unreadable));
    assert_eq!(caution(commands[commands.len() - 2]), Some(Caution::Unreadable));
    all(&commands[..commands.len() - 2], Some(Caution::Disk));
}

#[test]
fn more_ways_to_stop_the_server_ask() {
    let commands = [
        "systemctl soft-reboot",
        "systemctl rescue",
        "systemctl emergency",
        "systemctl isolate rescue.target",
        "systemctl hybrid-sleep",
    ];
    all(&commands, Some(Caution::Power));
}

#[test]
fn more_ways_to_lock_yourself_out_ask() {
    let commands = [
        "rc-service sshd stop",
        "/etc/init.d/sshd stop",
        "/etc/init.d/ssh stop",
        "sudo /etc/init.d/networking stop",
        "invoke-rc.d ssh stop",
        "rc-update del sshd",
        "update-rc.d ssh disable",
        "chkconfig sshd off",
        "ifdown eth0",
        "ifconfig eth0 down",
        "nmcli networking off",
        "nmcli connection down eth0",
        "nmcli device disconnect eth0",
        "ip addr flush dev eth0",
        "ip l s eth0 down",
        "ip route del default",
        "systemctl stop nftables",
        "systemctl disable --now nftables",
        "systemctl stop iptables",
        "systemctl stop netfilter-persistent",
        "systemctl stop network",
        "firewall-cmd --panic-on",
        "firewall-cmd --permanent --remove-service=ssh",
        "iptables-nft -F",
        "iptables-legacy -F",
        "iptables-restore < rules",
        "nft 'flush ruleset'",
        "nft delete table inet filter",
    ];
    all(&commands, Some(Caution::Lockout));
}

#[test]
fn shell_grammar_cannot_hide_a_command() {
    let commands = [
        "function cleanup { rm -rf /tmp/build; }; cleanup",
        "time { rm -rf x; }",
        "! { rm -rf x; }",
        "cleanup() { rm -rf x; }",
    ];
    for command in commands {
        assert!(caution(command).is_some(), "{command:?}");
    }
    all(&["coproc rm -rf x", "select x in a; do ls; done", "function f { ls; }"], Some(Caution::Unreadable));
    all(&["rm '{' -rf x", "rm \\{ -rf x", "rm \"{\" -rf x"], Some(Caution::Removes));
    assert_eq!(caution("time { ls; } | sh"), Some(Caution::Unreadable));
}

#[test]
fn more_wrappers_and_runners_cannot_hide_a_command() {
    let removes = [
        "busybox rm -rf /tmp/x",
        "toybox rm -rf x",
        "systemd-run rm -rf x",
        "systemd-run --user rm -rf x",
        "pkexec rm -rf x",
        "chrt -i 0 rm -rf x",
        "taskset -c 0 rm -rf x",
        "setpriv --reuid=1000 rm -rf x",
    ];
    all(&removes, Some(Caution::Removes));
    let unreadable = [
        "busybox sh -c ls",
        "sg wheel 'rm -rf x'",
        "script -qc 'rm -rf x'",
        "env -S 'rm -rf x'",
        "env --split-string='rm -rf x'",
        "echo 'rm -rf x' | at now",
        "batch < job",
        "perl -E 'unlink q(x)'",
        "node -p 'process.exit()'",
        "node --print 1",
    ];
    all(&unreadable, Some(Caution::Unreadable));
    all(&["killall5 -9"], Some(Caution::Wide));
}

#[test]
fn near_misses_of_the_new_rows_do_not_ask() {
    let commands = [
        "cp a b",
        "cp /dev/sda /backup/sda.img",
        "cp x /dev/null",
        "echo x > $HOME/log",
        "cryptsetup status data",
        "lvs; vgs; zfs list",
        "ifconfig eth0",
        "ip addr show",
        "ip route get 1.1.1.1",
        "nmcli device status",
        "systemctl status nftables",
        "service nginx stop",
        "/etc/init.d/nginx stop",
        "/etc/init.d/ssh status",
        "rc-service sshd status",
        "node server.js",
        "firewall-cmd --list-all",
        "echo '{' ok",
    ];
    all(&commands, None);
}

#[test]
fn a_variable_action_after_a_container_group_asks() {
    for command in ["docker container $VERB web", "docker volume $X v", "podman system \"$X\""] {
        assert_eq!(caution(command), Some(Caution::Unreadable), "{command}");
    }
}

#[test]
fn removing_container_data_asks() {
    let commands = [
        "docker rm web",
        "docker rm -f web",
        "sudo docker rmi x",
        "docker -H h rm x",
        "docker --context prod rm x",
        "docker -Htcp://h rm x",
        "docker rm -f \"$NAME\"",
        "docker container rm x",
        "docker image remove x",
        "docker volume rm v",
        "docker network rm n",
        "docker system prune -af",
        "docker image prune",
        "docker container prune",
        "docker builder prune",
        "docker buildx prune",
        "podman rm x",
        "podman pod rm p",
        "podman system reset",
        "docker compose down -v",
        "docker compose -f x.yml -p shop down --volumes",
        "docker compose down --rmi all",
        "docker-compose down --rmi=all",
        "docker compose rm",
        "docker-compose rm -f web",
        "docker --unknown value rm x",
        "ls | xargs docker rm",
    ];
    all(&commands, Some(Caution::Removes));
}

#[test]
fn a_command_inside_a_container_is_checked_like_any_other() {
    all(
        &[
            "docker exec web rm -rf /data",
            "docker container exec web rm -rf /data",
            "docker compose exec -T db rm -rf /data",
            "docker exec --user root web rm -rf /data",
            "podman exec web rm -rf /data",
        ],
        Some(Caution::Removes),
    );
    all(&["docker exec -it -u root web mkfs.ext4 /dev/sdb"], Some(Caution::Disk));
    all(&["docker exec web reboot"], Some(Caution::Power));
    all(
        &["docker compose exec db sh -c 'x'", "docker exec web bash -c 'rm -rf /'", "echo x | docker exec -i web sh"],
        Some(Caution::Unreadable),
    );
    all(&["docker $ACTION web"], Some(Caution::Unreadable));
}

#[test]
fn ordinary_container_commands_do_not_ask() {
    let commands = [
        "docker ps -a",
        "docker logs -f web",
        "docker restart web",
        "docker stop web",
        "docker run --rm alpine ls",
        "docker run alpine rm /tmp/x",
        "docker compose up -d",
        "docker compose down",
        "docker compose down --remove-orphans -t 5",
        "docker inspect web",
        "docker volume ls",
        "docker image ls",
        "docker system df",
        "docker exec web grep -r x .",
        "docker exec web",
        "docker --version",
        "docker",
        "podman images",
        "docker -H \"$HOST\" ps",
    ];
    all(&commands, None);
}

#[test]
fn elevation_is_found_through_wrappers_and_nested_shells_but_not_in_arguments() {
    for command in [
        "sudo systemctl restart nginx",
        "cd /srv && sudo -n rm x",
        "LANG=C nohup sudo reboot",
        "doas apk add curl",
        "/usr/bin/sudo -u www id",
        "sh -c 'sudo id'",
        "echo x | sudo tee /etc/x",
        "su - postgres -c psql",
    ] {
        assert!(elevates(command), "{command}");
    }
    for command in ["grep sudo /var/log/auth.log", "echo 'sudo id'", "apt list sudo", "ls -la", ""] {
        assert!(!elevates(command), "{command}");
    }
}

#[test]
fn stopping_remote_access_is_caught_under_every_service_manager() {
    for command in [
        "sv down /var/service/sshd",
        "/etc/init.d/dropbear stop",
        "sudo -n /etc/init.d/network disable",
        "rm /var/service/sshd",
        "rc-service sshd stop",
        "service ssh stop",
    ] {
        assert_eq!(caution(command), Some(Caution::Lockout), "{command}");
    }
    for command in ["sv restart /var/service/nginx", "/etc/init.d/cron stop", "rm /var/service/nginx"] {
        assert_eq!(caution(command), None, "{command}");
    }
}

#[test]
fn a_remembered_command_becomes_rules_that_allow_exactly_it() {
    use rules::{CommandRules, Ruling};

    let patterns = CommandRules::allowing("systemctl restart nginx && nginx -t").unwrap();
    assert_eq!(patterns, ["systemctl restart nginx", "nginx -t"]);
    let rules = CommandRules { allow: patterns, deny: Vec::new() };
    assert_eq!(rules.judge("systemctl restart nginx && nginx -t"), Ruling::Allowed);
    assert_eq!(rules.judge("systemctl restart sshd"), Ruling::Unlisted);

    assert_eq!(CommandRules::allowing("rm /tmp/*.log"), None);
    assert_eq!(CommandRules::allowing("echo $HOME"), None);
    assert_eq!(CommandRules::allowing(""), None);
}
