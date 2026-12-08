use super::{ContainerRef, ContainerVerb, MAX_CONTAINERS};
use crate::Privilege;
use crate::logs::script::quoted;
use crate::probe::{PRELUDE, Token, with_token};

const ACCESS: &str = r#"m access
if ! command -v docker >/dev/null 2>&1; then echo missing; m end; exit 0; fi
D=docker
if err=$(docker version --format '{{.Server.Version}}' </dev/null 2>&1 >/dev/null); then
  echo direct
else
  case $err in
    *"permission denied"*)
@@REFUSED@@
      ;;
    *) echo down; m end; exit 0 ;;
  esac
fi
"#;

const REFUSED_WITHOUT_SUDO: &str = "      echo refused; m end; exit 0";

const REFUSED_WITH_SUDO: &str = r#"      if err=$(sudo -n docker version --format '{{.Server.Version}}' </dev/null 2>&1 >/dev/null); then
        echo sudo
        D='sudo -n docker'
      else
        echo sudofailed; printf '%s\n' "$err" | head -n 5; m end; exit 0
      fi"#;

const LIST_FORMAT: &str = r#"{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Ports}}\t{{json (.Label "com.docker.compose.project")}}"#;

const INSPECT_FORMAT: &str = concat!(
    r#"image{{"\t"}}{{json .Config.Image}}{{println}}"#,
    r#"created{{"\t"}}{{json .Created}}{{println}}"#,
    r#"state{{"\t"}}{{json .State.Status}}{{println}}"#,
    r#"exit{{"\t"}}{{.State.ExitCode}}{{println}}"#,
    r#"restart{{"\t"}}{{json .HostConfig.RestartPolicy.Name}}{{println}}"#,
    r#"path{{"\t"}}{{json .Path}}{{println}}"#,
    r#"{{range .Args}}arg{{"\t"}}{{json .}}{{println}}{{end}}"#,
    r#"{{range $port, $bindings := .NetworkSettings.Ports}}port{{"\t"}}{{$port}}"#,
    r#"{{range $bindings}}{{"\t"}}{{.HostIp}}:{{.HostPort}}{{end}}{{println}}{{end}}"#,
    r#"{{range .Mounts}}mount{{"\t"}}{{.Type}}{{"\t"}}{{json .Source}}{{"\t"}}{{json .Destination}}{{"\t"}}{{.RW}}{{println}}{{end}}"#,
    r#"{{range $name, $_ := .NetworkSettings.Networks}}network{{"\t"}}{{json $name}}{{println}}{{end}}"#,
    r#"{{range .Config.Env}}env{{"\t"}}{{json (index (split . "=") 0)}}{{println}}{{end}}"#,
    r#"{{with index .Config.Labels "com.docker.compose.project"}}project{{"\t"}}{{json .}}{{println}}{{end}}"#,
    r#"{{with index .Config.Labels "com.docker.compose.service"}}service{{"\t"}}{{json .}}{{println}}{{end}}"#,
);

const MAX_INSPECT_LINES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoFallback {
    Allowed,
    Never,
}

pub(super) fn access_script(fallback: SudoFallback) -> String {
    let refused = match fallback {
        SudoFallback::Allowed => REFUSED_WITH_SUDO,
        SudoFallback::Never => REFUSED_WITHOUT_SUDO,
    };
    ACCESS.replace("@@REFUSED@@", refused)
}

pub fn containers_command(token: &Token, fallback: SudoFallback) -> String {
    let access = access_script(fallback);
    let rows = MAX_CONTAINERS + 1;
    let list = format!(
        "m containers\n{{ $D ps -a --no-trunc --format '{LIST_FORMAT}' </dev/null 2>/dev/null || echo '!failed'; }} | head -n {rows}\nm end\n"
    );
    with_token(&format!("{PRELUDE}{access}{list}"), token)
}

pub fn in_container(container: &ContainerRef, privilege: Privilege, input: bool, command: &str) -> String {
    let flags = if input { "-i " } else { "" };
    format!("{}docker exec {flags}{} sh -c {}", privilege.prefix(), container.as_str(), quoted(command))
}

pub fn inspect_command(token: &Token, container: &ContainerRef, privilege: Privilege) -> String {
    let read = format!(
        "m inspect\n{}docker inspect --type container --format '{INSPECT_FORMAT}' {} </dev/null 2>&1 | head -n {MAX_INSPECT_LINES}\nm end\n",
        privilege.prefix(),
        container.as_str()
    );
    with_token(&format!("{PRELUDE}{read}"), token)
}

impl ContainerVerb {
    fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Remove => "rm",
        }
    }
}

pub fn container_command(verb: ContainerVerb, container: &ContainerRef, privilege: Privilege) -> String {
    format!("{}docker {} {} </dev/null", privilege.prefix(), verb.word(), container.as_str())
}

pub fn shell_command(container: &ContainerRef, privilege: Privilege) -> String {
    let prefix = match privilege {
        Privilege::Direct => "",
        Privilege::Sudo => "sudo ",
    };
    format!("{prefix}docker exec -it {} sh", container.as_str())
}
