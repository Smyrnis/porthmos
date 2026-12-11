mod lex;
pub(crate) mod rules;

use lex::{Segment, Word};

const MAX_COMMAND_BYTES: usize = 64 * 1024;
const MAX_SEGMENT_WORDS: usize = 1024;
const MAX_NESTED_SHELLS: usize = 3;
const ELEVATORS: [&str; 5] = ["sudo", "doas", "pkexec", "su", "runuser"];

const KEYWORDS: [&str; 12] = ["if", "then", "elif", "else", "while", "until", "do", "!", "}", "fi", "done", "esac"];
const SAFE_DEVICES: [&str; 6] = ["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty", "/dev/zero", "/dev/fd/"];
const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "ksh", "fish", "ash"];
const GUARDED_UNITS: [&str; 13] = [
    "dropbear",
    "ssh",
    "sshd",
    "firewalld",
    "ufw",
    "nftables",
    "iptables",
    "ip6tables",
    "netfilter-persistent",
    "network",
    "networking",
    "NetworkManager",
    "systemd-networkd",
];
const SERVICE_LINKS: &str = "/var/service/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caution {
    Removes,
    Disk,
    Power,
    Lockout,
    Wide,
    Unreadable,
    Overwrites,
    Sends,
    Opens,
}

struct Prefix {
    name: &'static str,
    switches: &'static str,
    valued: &'static str,
    operands: usize,
}

const fn prefix(name: &'static str, switches: &'static str, valued: &'static str, operands: usize) -> Prefix {
    Prefix { name, switches, valued, operands }
}

const PREFIXES: [Prefix; 21] = [
    prefix("sudo", "EHnSkKbPAB", "ughpCDRTUrt", 0),
    prefix("doas", "nLs", "uaC", 0),
    prefix("env", "i0v", "uC", 0),
    prefix("nohup", "", "", 0),
    prefix("nice", "0123456789", "n", 0),
    prefix("ionice", "t", "cnpPu", 0),
    prefix("timeout", "v", "sk", 1),
    prefix("command", "p", "", 0),
    prefix("builtin", "", "", 0),
    prefix("exec", "cl", "a", 0),
    prefix("setsid", "wcf", "", 0),
    prefix("stdbuf", "", "ioe", 0),
    prefix("xargs", "0rtpxo", "nIPLdEas", 0),
    prefix("time", "pv", "of", 0),
    prefix("busybox", "", "", 0),
    prefix("toybox", "", "", 0),
    prefix("systemd-run", "", "", 0),
    prefix("pkexec", "", "u", 0),
    prefix("chrt", "abdfiorv", "", 1),
    prefix("taskset", "ac", "", 1),
    prefix("setpriv", "", "", 0),
];

struct Options {
    short_switches: &'static str,
    short_valued: &'static str,
    long_switches: &'static [&'static str],
    long_valued: &'static [&'static str],
}

const ENGINE_OPTIONS: Options = Options {
    short_switches: "Dv",
    short_valued: "Hcl",
    long_switches: &["debug", "tls", "tlsverify", "remote", "version", "help"],
    long_valued: &["config", "context", "host", "log-level", "tlscacert", "tlscert", "tlskey", "url", "connection"],
};

const COMPOSE_OPTIONS: Options = Options {
    short_switches: "v",
    short_valued: "fp",
    long_switches: &["compatibility", "dry-run", "verbose", "all-resources", "version", "help"],
    long_valued: &["file", "project-name", "project-directory", "profile", "env-file", "ansi", "progress", "parallel"],
};

const EXEC_OPTIONS: Options = Options {
    short_switches: "ditT",
    short_valued: "euw",
    long_switches: &["detach", "interactive", "tty", "no-TTY", "privileged"],
    long_valued: &["env", "env-file", "user", "workdir", "detach-keys", "index"],
};

const ENGINE_GROUPS: [&str; 14] = [
    "container",
    "image",
    "volume",
    "network",
    "system",
    "builder",
    "buildx",
    "context",
    "secret",
    "config",
    "service",
    "stack",
    "plugin",
    "pod",
];

const ENGINE_REMOVALS: [&str; 5] = ["rm", "rmi", "remove", "prune", "reset"];

pub fn caution(command: &str) -> Option<Caution> {
    if command.len() > MAX_COMMAND_BYTES {
        return Some(Caution::Unreadable);
    }
    let Some(segments) = lex::segments(command) else {
        return Some(Caution::Unreadable);
    };
    segments.iter().find_map(segment)
}

pub fn elevates(command: &str) -> bool {
    elevated_within(command, MAX_NESTED_SHELLS)
}

fn elevated_within(command: &str, depth: usize) -> bool {
    if command.len() > MAX_COMMAND_BYTES {
        return false;
    }
    lex::segments(command).is_some_and(|segments| {
        segments.iter().any(|segment| {
            let start =
                segment.words.iter().position(|word| !is_assignment(word) && !KEYWORDS.contains(&word.text.as_str()));
            start.is_some_and(|start| elevated(&segment.words[start..], depth))
        })
    })
}

fn elevated(words: &[Word], depth: usize) -> bool {
    let mut words = words;
    loop {
        let Some(first) = words.first() else {
            return false;
        };
        let name = base_name(first);
        let arguments = &words[1..];
        if ELEVATORS.contains(&name) {
            return true;
        }
        if SHELLS.contains(&name) {
            return depth > 0 && arguments.iter().any(|word| elevated_within(&word.text, depth - 1));
        }
        let Some(wrapper) = PREFIXES.iter().find(|wrapper| wrapper.name == name) else {
            return false;
        };
        match command_position(wrapper, arguments) {
            Some(at) => words = &arguments[at..],
            None => return arguments.iter().any(|word| ELEVATORS.contains(&base_name(word))),
        }
    }
}

fn segment(segment: &Segment) -> Option<Caution> {
    if segment.writes.iter().any(|target| is_disk(target)) {
        return Some(Caution::Disk);
    }
    if segment.writes.iter().any(|target| target.starts_with('$') && !target.contains('/')) {
        return Some(Caution::Unreadable);
    }
    if segment.words.len() > MAX_SEGMENT_WORDS {
        return Some(Caution::Unreadable);
    }
    let start =
        segment.words.iter().position(|word| !is_assignment(word) && !KEYWORDS.contains(&word.text.as_str()))?;
    invocation(&segment.words[start..], segment.piped)
}

fn is_disk(target: &str) -> bool {
    target.starts_with("/dev/") && !SAFE_DEVICES.iter().any(|safe| target.starts_with(safe))
}

fn is_assignment(word: &Word) -> bool {
    let Some((name, _)) = word.text.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name);
    name.chars().next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn base_name(word: &Word) -> &str {
    word.text.rsplit('/').next().unwrap_or(&word.text)
}

fn invocation(words: &[Word], piped: bool) -> Option<Caution> {
    let mut words = words;
    loop {
        let first = words.first()?;
        if first.expands && !matches!(first.text.as_str(), "[" | "[[") {
            return Some(Caution::Unreadable);
        }
        let name = base_name(first);
        let arguments = &words[1..];
        if first.text.contains("init.d/") {
            return stops_access(name, arguments, &["stop", "disable"]);
        }
        if name == "env" && arguments.iter().any(|word| splits_a_string(&word.text)) {
            return Some(Caution::Unreadable);
        }
        let Some(wrapper) = PREFIXES.iter().find(|wrapper| wrapper.name == name) else {
            return named(name, arguments, piped);
        };
        if matches!(name, "sudo" | "doas") && arguments.iter().any(|word| starts_a_shell(&word.text)) {
            return Some(Caution::Unreadable);
        }
        match command_position(wrapper, arguments) {
            Some(at) => words = &arguments[at..],
            None => return anywhere(arguments, piped),
        }
    }
}

fn starts_a_shell(flag: &str) -> bool {
    matches!(flag, "-i" | "-s" | "--login" | "--shell")
}

fn splits_a_string(flag: &str) -> bool {
    flag.starts_with("-S") || flag.starts_with("--split-string")
}

fn stops_access(unit: &str, arguments: &[Word], verbs: &[&str]) -> Option<Caution> {
    (GUARDED_UNITS.contains(&unit) && has_word(arguments, verbs)).then_some(Caution::Lockout)
}

fn stops_access_to_any(arguments: &[Word], verbs: &[&str]) -> Option<Caution> {
    arguments.iter().find_map(|word| stops_access(&word.text, arguments, verbs))
}

fn firewall(name: &str, arguments: &[Word]) -> Option<Caution> {
    if name.ends_with("-save") {
        return None;
    }
    let restores = name.ends_with("-restore");
    let flushes = has_flag(arguments, &['F', 'X'], &["flush", "delete-chain"]);
    let drops = has_word(arguments, &["-P", "--policy"]) && has_word(arguments, &["DROP"]);
    (restores || flushes || drops).then_some(Caution::Lockout)
}

fn command_position(wrapper: &Prefix, arguments: &[Word]) -> Option<usize> {
    let mut operands = wrapper.operands;
    let mut at = 0;
    while let Some(word) = arguments.get(at) {
        let text = word.text.as_str();
        if text == "--" {
            return Some((at + 1 + operands).min(arguments.len()));
        }
        if let Some(long) = text.strip_prefix("--") {
            if !long.contains('=') {
                return None;
            }
        } else if let Some(flags) = text.strip_prefix('-').filter(|flags| !flags.is_empty()) {
            for (index, flag) in flags.char_indices() {
                if wrapper.valued.contains(flag) {
                    at += usize::from(index + flag.len_utf8() == flags.len());
                    break;
                }
                if !wrapper.switches.contains(flag) {
                    return None;
                }
            }
        } else if !is_assignment(word) {
            if operands == 0 {
                return Some(at);
            }
            operands -= 1;
        }
        at += 1;
    }
    Some(arguments.len())
}

fn anywhere(words: &[Word], piped: bool) -> Option<Caution> {
    words.iter().enumerate().find_map(|(at, word)| {
        if word.text.starts_with('$') {
            return Some(Caution::Unreadable);
        }
        named(base_name(word), &words[at + 1..], piped)
    })
}

fn has_flag(arguments: &[Word], short: &[char], long: &[&str]) -> bool {
    arguments.iter().any(|word| {
        let text = word.text.as_str();
        match text.strip_prefix("--") {
            Some(name) => !name.is_empty() && long.iter().any(|full| full.starts_with(name)),
            None => text.strip_prefix('-').is_some_and(|flags| flags.contains(short)),
        }
    })
}

fn has_word(arguments: &[Word], wanted: &[&str]) -> bool {
    arguments.iter().any(|word| wanted.contains(&word.text.as_str()))
}

fn is_interpreter(name: &str) -> bool {
    let bare = name.trim_end_matches(|character: char| character.is_ascii_digit() || character == '.');
    matches!(bare, "python" | "perl" | "ruby" | "node" | "php")
}

fn named(name: &str, arguments: &[Word], piped: bool) -> Option<Caution> {
    match name {
        "docker" | "podman" => container_engine(arguments, piped),
        "docker-compose" => compose(arguments, piped),
        "rm" if arguments.iter().any(|word| guarded_link(&word.text)) => Some(Caution::Lockout),
        "rm" => has_flag(arguments, &['r', 'R', 'f'], &["recursive", "force"]).then_some(Caution::Removes),
        "shred" => Some(Caution::Removes),
        "find" => found_by_find(arguments, piped),
        "mkfs" | "mke2fs" | "mkswap" | "wipefs" | "blkdiscard" | "fdisk" | "sfdisk" | "cfdisk" | "parted" | "gdisk"
        | "sgdisk" | "lvremove" | "vgremove" | "pvremove" => Some(Caution::Disk),
        "cryptsetup" => has_word(arguments, &["luksFormat", "luksErase", "erase"]).then_some(Caution::Disk),
        "zfs" | "zpool" => has_word(arguments, &["destroy"]).then_some(Caution::Disk),
        "cp" | "mv" | "install" => arguments.last().filter(|target| is_disk(&target.text)).map(|_| Caution::Disk),
        "dd" => arguments.iter().any(|word| word.text.starts_with("of=")).then_some(Caution::Disk),
        "tee" => arguments.iter().any(|word| is_disk(&word.text)).then_some(Caution::Disk),
        "shutdown" | "reboot" | "poweroff" | "halt" | "telinit" => Some(Caution::Power),
        "init" => has_word(arguments, &["0", "6"]).then_some(Caution::Power),
        "systemctl" => systemctl(arguments),
        "sv" => {
            let stops = has_word(arguments, &["down", "force-stop", "stop", "kill", "exit"]);
            let guarded = arguments.iter().any(|word| GUARDED_UNITS.contains(&base_name(word)));
            (stops && guarded).then_some(Caution::Lockout)
        }
        "service" | "rc-service" | "invoke-rc.d" => stops_access_to_any(arguments, &["stop"]),
        "rc-update" => stops_access_to_any(arguments, &["del", "delete"]),
        "update-rc.d" => stops_access_to_any(arguments, &["disable", "remove"]),
        "chkconfig" => stops_access_to_any(arguments, &["off"]),
        table if table.starts_with("iptables") || table.starts_with("ip6tables") => firewall(table, arguments),
        "nft" => arguments
            .iter()
            .flat_map(|word| word.text.split_whitespace())
            .any(|word| matches!(word, "flush" | "delete" | "destroy"))
            .then_some(Caution::Lockout),
        "ufw" => has_word(arguments, &["disable", "reset"]).then_some(Caution::Lockout),
        "firewall-cmd" => arguments
            .iter()
            .any(|word| ["--panic-on", "--remove-service", "--remove-port"].iter().any(|f| word.text.starts_with(f)))
            .then_some(Caution::Lockout),
        "userdel" | "deluser" | "ifdown" => Some(Caution::Lockout),
        "ifconfig" => has_word(arguments, &["down"]).then_some(Caution::Lockout),
        "nmcli" => has_word(arguments, &["off", "down", "disconnect", "delete"]).then_some(Caution::Lockout),
        "ip" => has_word(arguments, &["down", "flush", "del", "delete"]).then_some(Caution::Lockout),
        "chmod" | "chown" | "chgrp" => has_flag(arguments, &['R'], &["recursive"]).then_some(Caution::Wide),
        "kill" => arguments.iter().skip(1).any(|word| word.text == "-1").then_some(Caution::Wide),
        "killall" | "killall5" | "pkill" => Some(Caution::Wide),
        "eval" | "source" | "." | "ssh" | "su" | "runuser" | "watch" | "parallel" | "trap" | "flock" | "chroot"
        | "nsenter" | "unshare" | "sg" | "script" | "at" | "batch" | "function" | "coproc" | "select" => {
            Some(Caution::Unreadable)
        }
        shell if SHELLS.contains(&shell) => {
            let takes_text = has_flag(arguments, &['c'], &[]);
            let reads_input = piped || arguments.iter().all(|word| word.text.starts_with('-'));
            (takes_text || reads_input).then_some(Caution::Unreadable)
        }
        interpreter if is_interpreter(interpreter) => {
            let takes_text = has_flag(arguments, &['c', 'e', 'E', 'p', 'r'], &["eval", "print"]);
            (takes_text || piped).then_some(Caution::Unreadable)
        }
        other => other.starts_with("mkfs.").then_some(Caution::Disk),
    }
}

fn first_operand(options: &Options, words: &[Word]) -> Option<usize> {
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let text = word.text.as_str();
        if let Some(long) = text.strip_prefix("--") {
            if options.long_valued.contains(&long) {
                at += 1;
            } else if !long.contains('=') && !options.long_switches.contains(&long) {
                return None;
            }
        } else if let Some(flags) = text.strip_prefix('-').filter(|flags| !flags.is_empty()) {
            for (index, flag) in flags.char_indices() {
                if options.short_valued.contains(flag) {
                    at += usize::from(index + flag.len_utf8() == flags.len());
                    break;
                }
                if !options.short_switches.contains(flag) {
                    return None;
                }
            }
        } else {
            return Some(at);
        }
        at += 1;
    }
    Some(words.len())
}

fn unparsed_engine(arguments: &[Word]) -> Option<Caution> {
    if has_word(arguments, &ENGINE_REMOVALS) {
        return Some(Caution::Removes);
    }
    has_word(arguments, &["exec"]).then_some(Caution::Unreadable)
}

fn subcommand<'a>(options: &Options, arguments: &'a [Word]) -> Result<Option<(&'a Word, &'a [Word])>, Option<Caution>> {
    let at = first_operand(options, arguments).ok_or_else(|| unparsed_engine(arguments))?;
    match arguments.get(at) {
        Some(word) if word.expands => Err(Some(Caution::Unreadable)),
        Some(word) => Ok(Some((word, &arguments[at + 1..]))),
        None => Ok(None),
    }
}

fn inside_container(arguments: &[Word], piped: bool) -> Option<Caution> {
    let Some(at) = first_operand(&EXEC_OPTIONS, arguments) else {
        return anywhere(arguments, piped);
    };
    invocation(arguments.get(at + 1..)?, piped)
}

fn container_engine(arguments: &[Word], piped: bool) -> Option<Caution> {
    let (command, rest) = match subcommand(&ENGINE_OPTIONS, arguments) {
        Ok(found) => found?,
        Err(caution) => return caution,
    };
    match command.text.as_str() {
        "rm" | "rmi" => Some(Caution::Removes),
        "exec" => inside_container(rest, piped),
        "compose" => compose(rest, piped),
        group if ENGINE_GROUPS.contains(&group) => {
            let at = rest.iter().position(|word| !word.text.starts_with('-'))?;
            match rest[at].text.as_str() {
                _ if rest[at].expands => Some(Caution::Unreadable),
                "exec" => inside_container(&rest[at + 1..], piped),
                word => ENGINE_REMOVALS.contains(&word).then_some(Caution::Removes),
            }
        }
        _ => None,
    }
}

fn compose(arguments: &[Word], piped: bool) -> Option<Caution> {
    let (command, rest) = match subcommand(&COMPOSE_OPTIONS, arguments) {
        Ok(found) => found?,
        Err(caution) => return caution,
    };
    match command.text.as_str() {
        "rm" => Some(Caution::Removes),
        "down" => rest
            .iter()
            .any(|word| {
                let text = word.text.as_str();
                let long = text.strip_prefix("--").map(|name| name.split('=').next().unwrap_or(name));
                matches!(long, Some("volumes" | "rmi")) || long.is_none() && text.starts_with('-') && text.contains('v')
            })
            .then_some(Caution::Removes),
        "exec" => inside_container(rest, piped),
        _ => None,
    }
}

fn found_by_find(arguments: &[Word], piped: bool) -> Option<Caution> {
    if has_word(arguments, &["-delete"]) {
        return Some(Caution::Removes);
    }
    arguments.iter().enumerate().find_map(|(at, word)| {
        if !matches!(word.text.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
            return None;
        }
        let rest = &arguments[at + 1..];
        let end = rest.iter().position(|word| matches!(word.text.as_str(), ";" | "+")).unwrap_or(rest.len());
        let run = &rest[..end];
        if run.first().is_some_and(|first| base_name(first) == "rm") {
            return Some(Caution::Removes);
        }
        invocation(run, piped)
    })
}

fn guarded_link(path: &str) -> bool {
    path.strip_prefix(SERVICE_LINKS).is_some_and(|name| GUARDED_UNITS.contains(&name.trim_end_matches('/')))
}

fn systemctl(arguments: &[Word]) -> Option<Caution> {
    let mut plain = arguments.iter().map(|word| word.text.as_str()).filter(|text| !text.starts_with('-'));
    match plain.next()? {
        "poweroff"
        | "reboot"
        | "soft-reboot"
        | "halt"
        | "kexec"
        | "suspend"
        | "hibernate"
        | "hybrid-sleep"
        | "suspend-then-hibernate"
        | "rescue"
        | "emergency"
        | "isolate" => Some(Caution::Power),
        "stop" | "disable" | "mask" | "kill" => plain
            .any(|unit| {
                let unit = unit.trim_end_matches(".service").trim_end_matches(".socket");
                GUARDED_UNITS.contains(&unit)
            })
            .then_some(Caution::Lockout),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
