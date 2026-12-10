use super::init::InitSystem;
use super::unit::UnitName;
use crate::probe::{PRELUDE, Token, with_token};

const BODY: &str = r#"PATH=$PATH:/sbin:/usr/sbin
m uid
id -u 2>/dev/null
init=none
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then init=yes
elif [ -f /etc/openwrt_release ] && [ -d /etc/init.d ]; then init=procd
elif [ -d /run/openrc ] && command -v rc-status >/dev/null 2>&1; then init=openrc
elif command -v sv >/dev/null 2>&1 && [ -d /etc/sv ] && [ -d /var/service ]; then init=runit
elif command -v service >/dev/null 2>&1 && [ -d /etc/init.d ]; then init=sysv
fi
m systemd
echo "$init"
m units
case $init in
yes) systemctl list-units --type=service --all --plain --no-legend --no-pager --full 2>/dev/null | head -n 2001 ;;
openrc) rc-status --servicelist 2>/dev/null | head -n 2001 ;;
runit) for d in /etc/sv/*; do
    [ -d "$d" ] || continue
    n=${d##*/}; s=
    if [ -e "/var/service/$n" ]; then s=$(sv status "/var/service/$n" 2>&1 </dev/null | head -n 1); fi
    printf '%s|%s\n' "$n" "$s"
  done | head -n 2001 ;;
sysv) service --status-all 2>&1 </dev/null | head -n 2001 ;;
procd) for f in /etc/init.d/*; do
    [ -x "$f" ] || continue
    "$f" enabled >/dev/null 2>&1 </dev/null; e=$?
    printf '%s|%s|%s\n' "${f##*/}" "$e" "$("$f" status 2>/dev/null </dev/null | head -n 1)"
  done | head -n 2001 ;;
esac
m files
case $init in
yes) systemctl list-unit-files --type=service --plain --no-legend --no-pager 2>/dev/null | head -n 4001 ;;
openrc) rc-update show 2>/dev/null | head -n 4001 ;;
runit) ls -1 /var/service/ 2>/dev/null | head -n 4001 ;;
sysv) ls -1 /etc/rc[2345].d/ 2>/dev/null | sed -n 's/^S[0-9][0-9]//p' | head -n 4001 ;;
esac
m end
"#;

pub fn services_command(token: &Token) -> String {
    with_token(&format!("{PRELUDE}{BODY}"), token)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceVerb {
    Start,
    Stop,
    Restart,
    Reload,
    Enable,
    Disable,
}

impl ServiceVerb {
    fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Reload => "reload",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privilege {
    Direct,
    Sudo,
}

impl Privilege {
    pub fn for_uid(uid: u32) -> Self {
        if uid == 0 { Self::Direct } else { Self::Sudo }
    }

    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Direct => "",
            Self::Sudo => "sudo -n ",
        }
    }
}

pub fn service_line(init: InitSystem, verb: ServiceVerb, unit: &UnitName, privilege: Privilege) -> String {
    let (prefix, word, name) = (privilege.prefix(), verb.word(), unit.as_str());
    let command = match (init, verb) {
        (InitSystem::Systemd, _) => format!("systemctl {word} {name}"),
        (InitSystem::OpenRc, ServiceVerb::Enable) => format!("rc-update add {name} default"),
        (InitSystem::OpenRc, ServiceVerb::Disable) => format!("rc-update del {name} default"),
        (InitSystem::OpenRc, _) => format!("rc-service {name} {word}"),
        (InitSystem::Runit, ServiceVerb::Enable) => format!("ln -s /etc/sv/{name} /var/service/{name}"),
        (InitSystem::Runit, ServiceVerb::Disable) => format!("rm /var/service/{name}"),
        (InitSystem::Runit, ServiceVerb::Start) => format!("sv up /var/service/{name}"),
        (InitSystem::Runit, ServiceVerb::Stop) => format!("sv down /var/service/{name}"),
        (InitSystem::Runit, ServiceVerb::Reload) => format!("sv hup /var/service/{name}"),
        (InitSystem::Runit, ServiceVerb::Restart) => format!("sv restart /var/service/{name}"),
        (InitSystem::SysV, ServiceVerb::Enable | ServiceVerb::Disable) => format!("update-rc.d {name} {word}"),
        (InitSystem::SysV, _) => format!("service {name} {word}"),
        (InitSystem::Procd, _) => format!("/etc/init.d/{name} {word}"),
    };
    format!("{prefix}{command}")
}

pub fn service_command(init: InitSystem, verb: ServiceVerb, unit: &UnitName, privilege: Privilege) -> String {
    format!("{} </dev/null", service_line(init, verb, unit, privilege))
}

pub fn status_command(init: InitSystem, unit: &UnitName) -> String {
    let name = unit.as_str();
    let command = match init {
        InitSystem::Systemd => return format!("systemctl status --no-pager --lines=20 {name} </dev/null"),
        InitSystem::OpenRc => format!("rc-service {name} status"),
        InitSystem::Runit => format!("sv status /var/service/{name}"),
        InitSystem::SysV => format!("service {name} status"),
        InitSystem::Procd => format!("/etc/init.d/{name} status"),
    };
    format!("PATH=$PATH:/sbin:/usr/sbin; {command} 2>&1 </dev/null")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoProblem {
    NeedsPassword,
    NotAllowed,
    NotInstalled,
}

pub fn sudo_problem(stderr: &str) -> Option<SudoProblem> {
    let text = stderr.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["a password is required"]) {
        Some(SudoProblem::NeedsPassword)
    } else if has(&["is not in the sudoers", "may not run sudo"]) {
        Some(SudoProblem::NotAllowed)
    } else if has(&["sudo: not found", "sudo: command not found"]) {
        Some(SudoProblem::NotInstalled)
    } else {
        None
    }
}
