use super::{
    ContainerRef, DockerProblem, ParsedContainers, docker_problem,
    parse::{access, filled, text, unquoted},
    script::access_script,
};
use crate::{
    Privilege, SudoFallback,
    logs::script::quoted,
    parse::{
        sections,
        split::{self, Name},
    },
    probe::{PRELUDE, Token, with_token},
};

pub const MAX_RESOURCES: usize = 1000;
const MAX_REFERENCE_CHARS: usize = 512;
const MAX_USERS: usize = 50;
const MAX_LINES: usize = 5000;
const NONE: &str = "<none>";
const SHORT_ID: usize = 19;
const BUILTIN_NETWORKS: [&str; 3] = ["bridge", "host", "none"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Images,
    Volumes,
    Networks,
    Projects,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResourceRef(String);

impl ResourceRef {
    pub fn new(text: &str) -> Option<Self> {
        let valid = text.len() <= MAX_REFERENCE_CHARS
            && text.bytes().next().is_some_and(|first| first.is_ascii_alphanumeric())
            && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-/:@".contains(&byte));
        valid.then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub reference: ResourceRef,
    pub name: String,
    pub columns: Vec<String>,
    pub used_by: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceList {
    pub kind: ResourceKind,
    pub rows: Vec<Resource>,
    pub privilege: Privilege,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceVerb {
    Remove,
    Start,
    Stop,
    Restart,
    Down,
    Up,
    Pull,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerTask {
    Prune(ResourceKind),
    Pull(ResourceRef),
    UpFile(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceDetail {
    Tags,
    Created,
    Size,
    Platform,
    Command,
    EnvNames,
    Driver,
    Mountpoint,
    Scope,
    Internal,
    Subnet,
    Gateway,
}

impl ResourceDetail {
    fn from_text(text: &[u8]) -> Option<Self> {
        Some(match text {
            b"tags" => Self::Tags,
            b"created" => Self::Created,
            b"size" => Self::Size,
            b"platform" => Self::Platform,
            b"command" => Self::Command,
            b"env" => Self::EnvNames,
            b"driver" => Self::Driver,
            b"mountpoint" => Self::Mountpoint,
            b"scope" => Self::Scope,
            b"internal" => Self::Internal,
            b"subnet" => Self::Subnet,
            b"gateway" => Self::Gateway,
            _ => return None,
        })
    }
}

pub type ResourceDetails = Vec<(ResourceDetail, String)>;

pub fn resource_allows(kind: ResourceKind, resource: &Resource, verb: ResourceVerb) -> bool {
    match (kind, verb) {
        (ResourceKind::Projects, verb) => !matches!(verb, ResourceVerb::Remove | ResourceVerb::Pull),
        (ResourceKind::Images, ResourceVerb::Pull) => !resource.name.starts_with(NONE),
        (ResourceKind::Networks, ResourceVerb::Remove) => {
            resource.used_by.is_empty() && !BUILTIN_NETWORKS.contains(&resource.name.as_str())
        }
        (_, ResourceVerb::Remove) => resource.used_by.is_empty(),
        _ => false,
    }
}

fn listing(kind: ResourceKind) -> (&'static str, Option<&'static str>) {
    match kind {
        ResourceKind::Images => (
            r#"image ls --no-trunc --format '{{.ID}}\t{{.Repository}}\t{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}'"#,
            Some(r#"{{.Image}}{{"\t"}}{{.Name}}"#),
        ),
        ResourceKind::Volumes => (
            r#"volume ls --format '{{.Name}}\t{{.Driver}}'"#,
            Some(
                r#"{{$n := .Name}}{{range .Mounts}}{{if eq .Type "volume"}}{{.Name}}{{"\t"}}{{$n}}{{println}}{{end}}{{end}}"#,
            ),
        ),
        ResourceKind::Networks => (
            r#"network ls --format '{{.Name}}\t{{.Driver}}\t{{.Scope}}'"#,
            Some(
                r#"{{$n := .Name}}{{range $net, $_ := .NetworkSettings.Networks}}{{$net}}{{"\t"}}{{$n}}{{println}}{{end}}"#,
            ),
        ),
        ResourceKind::Projects => (
            r#"ps -a --format '{{.Label "com.docker.compose.project"}}\t{{.Label "com.docker.compose.service"}}\t{{.State}}\t{{.Names}}'"#,
            None,
        ),
    }
}

pub fn resources_command(token: &Token, kind: ResourceKind) -> String {
    let access = access_script(SudoFallback::Allowed);
    let (list, usage) = listing(kind);
    let mut body =
        format!("m resources\n{{ $D {list} </dev/null 2>/dev/null || echo '!failed'; }} | head -n {MAX_LINES}\n");
    if let Some(format) = usage {
        body.push_str(&format!(
            "m used\nids=$($D ps -aq --no-trunc </dev/null 2>/dev/null)\n[ -n \"$ids\" ] && $D inspect --type container --format '{format}' $ids </dev/null 2>/dev/null | head -n {MAX_LINES}\n"
        ));
    }
    body.push_str("m end\n");
    with_token(&format!("{PRELUDE}{access}{body}"), token)
}

fn fields(line: &[u8]) -> Vec<String> {
    line.split(|byte| *byte == b'\t').map(text).collect()
}

fn users(used: &[(String, String)], keys: &[&str]) -> Vec<String> {
    let mut names: Vec<String> =
        used.iter().filter(|(key, _)| keys.contains(&key.as_str())).map(|(_, name)| name.clone()).collect();
    names.sort();
    names.dedup();
    names.truncate(MAX_USERS);
    names
}

fn image(fields: &[String], used: &[(String, String)]) -> Option<Resource> {
    let [id, repository, tag, size, created] = fields else {
        return None;
    };
    let (reference, name) = if repository != NONE && tag != NONE {
        let tagged = format!("{repository}:{tag}");
        (tagged.clone(), tagged)
    } else {
        (id.clone(), format!("{NONE} {}", id.chars().take(SHORT_ID).collect::<String>()))
    };
    Some(Resource {
        reference: ResourceRef::new(&reference)?,
        name,
        columns: vec![size.clone(), created.clone()],
        used_by: users(used, &[id]),
    })
}

fn volume_or_network(fields: &[String], used: &[(String, String)]) -> Option<Resource> {
    let (name, columns) = fields.split_first()?;
    Some(Resource {
        reference: ResourceRef::new(name)?,
        name: name.clone(),
        columns: columns.to_vec(),
        used_by: users(used, &[name]),
    })
}

fn projects(lines: &[&[u8]]) -> Vec<Resource> {
    let mut found: Vec<(String, Vec<String>, Vec<String>, usize)> = Vec::new();
    for line in filled(lines) {
        let [project, service, state, container] = <[String; 4]>::try_from(fields(line)).unwrap_or_default();
        if ContainerRef::new(&project).is_none() {
            continue;
        }
        let index = found.iter().position(|entry| entry.0 == project).unwrap_or_else(|| {
            found.push((project.clone(), Vec::new(), Vec::new(), 0));
            found.len() - 1
        });
        let entry = &mut found[index];
        if !service.is_empty() && !entry.1.contains(&service) {
            entry.1.push(service);
        }
        entry.2.push(container);
        entry.3 += usize::from(state == "running");
    }
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
        .into_iter()
        .take(MAX_RESOURCES)
        .filter_map(|(name, mut services, mut containers, running)| {
            services.sort();
            containers.sort();
            let count = format!("{running}/{}", containers.len());
            containers.truncate(MAX_USERS);
            Some(Resource {
                reference: ResourceRef::new(&name)?,
                name,
                columns: vec![count, services.join(", ")],
                used_by: containers,
            })
        })
        .collect()
}

pub fn parse_resources(
    output: &[u8], token: &Token, kind: ResourceKind,
) -> Result<Box<ResourceList>, ParsedContainers> {
    let split = split::split(output, token);
    let privilege = access(&split)?;
    let lines = split.lines(Name::Resources).ok_or(ParsedContainers::Garbled)?;
    if lines.contains(&b"!failed".as_slice()) {
        return Err(ParsedContainers::Garbled);
    }
    let used: Vec<(String, String)> = filled(split.lines(Name::Used).unwrap_or_default())
        .filter_map(|line| {
            let (key, name) = std::str::from_utf8(line).ok()?.split_once('\t')?;
            let name = sections::text(name.trim_start_matches('/').as_bytes(), MAX_REFERENCE_CHARS)?;
            Some((key.to_string(), name))
        })
        .collect();
    let rows = match kind {
        ResourceKind::Projects => projects(lines),
        ResourceKind::Images => {
            filled(lines).filter_map(|line| image(&fields(line), &used)).take(MAX_RESOURCES).collect()
        }
        ResourceKind::Volumes | ResourceKind::Networks => {
            filled(lines).filter_map(|line| volume_or_network(&fields(line), &used)).take(MAX_RESOURCES).collect()
        }
    };
    Ok(Box::new(ResourceList { kind, rows, privilege }))
}

pub fn resource_inspect_command(
    token: &Token, kind: ResourceKind, reference: &ResourceRef, privilege: Privilege,
) -> Option<String> {
    let (noun, format) = match kind {
        ResourceKind::Images => (
            "image",
            concat!(
                r#"{{range .RepoTags}}tags{{"\t"}}{{json .}}{{println}}{{end}}"#,
                r#"created{{"\t"}}{{json .Created}}{{println}}"#,
                r#"size{{"\t"}}{{.Size}}{{println}}"#,
                r#"platform{{"\t"}}{{.Os}}/{{.Architecture}}{{println}}"#,
                r#"{{with .Config}}{{range .Entrypoint}}command{{"\t"}}{{json .}}{{println}}{{end}}"#,
                r#"{{range .Cmd}}command{{"\t"}}{{json .}}{{println}}{{end}}"#,
                r#"{{range .Env}}env{{"\t"}}{{json (index (split . "=") 0)}}{{println}}{{end}}{{end}}"#,
            ),
        ),
        ResourceKind::Volumes => (
            "volume",
            concat!(
                r#"driver{{"\t"}}{{json .Driver}}{{println}}"#,
                r#"mountpoint{{"\t"}}{{json .Mountpoint}}{{println}}"#,
                r#"created{{"\t"}}{{json .CreatedAt}}{{println}}"#,
                r#"scope{{"\t"}}{{json .Scope}}{{println}}"#,
            ),
        ),
        ResourceKind::Networks => (
            "network",
            concat!(
                r#"driver{{"\t"}}{{json .Driver}}{{println}}"#,
                r#"scope{{"\t"}}{{json .Scope}}{{println}}"#,
                r#"internal{{"\t"}}{{.Internal}}{{println}}"#,
                r#"{{range .IPAM.Config}}subnet{{"\t"}}{{.Subnet}}{{println}}gateway{{"\t"}}{{.Gateway}}{{println}}{{end}}"#,
            ),
        ),
        ResourceKind::Projects => return None,
    };
    let read = format!(
        "m inspect\n{}docker {noun} inspect --format '{format}' {} </dev/null 2>&1 | head -n {MAX_LINES}\nm end\n",
        privilege.prefix(),
        reference.as_str()
    );
    Some(with_token(&format!("{PRELUDE}{read}"), token))
}

pub fn parse_resource_inspect(output: &[u8], token: &Token) -> Result<ResourceDetails, Option<DockerProblem>> {
    let split = split::split(output, token);
    let lines = split.lines(Name::Inspect).ok_or(None)?;
    let mut details: ResourceDetails = Vec::new();
    for line in filled(lines) {
        let mut parts = line.splitn(2, |byte| *byte == b'\t');
        let Some(key) = ResourceDetail::from_text(parts.next().unwrap_or_default()) else {
            continue;
        };
        let mut value = unquoted(parts.next().unwrap_or_default());
        if key == ResourceDetail::EnvNames {
            value = value.split('=').next().unwrap_or_default().to_string();
        }
        if value.is_empty() || value == "invalid Prefix" || value == "invalid IP" {
            continue;
        }
        match details.iter_mut().find(|(known, _)| *known == key) {
            Some((_, joined)) if joined.len() < MAX_LINES => {
                let space = if key == ResourceDetail::Command { " " } else { ", " };
                joined.push_str(space);
                joined.push_str(&value);
            }
            Some(_) => {}
            None => details.push((key, value)),
        }
    }
    if details.is_empty() {
        let said: Vec<String> = filled(lines).map(text).collect();
        return Err(docker_problem(&said.join("\n")));
    }
    Ok(details)
}

pub fn resource_command(
    kind: ResourceKind, reference: &ResourceRef, verb: ResourceVerb, privilege: Privilege,
) -> Option<String> {
    let (prefix, target) = (privilege.prefix(), reference.as_str());
    let noun = match (kind, verb) {
        (ResourceKind::Images, ResourceVerb::Pull) => return Some(format!("{prefix}docker pull {target} </dev/null")),
        (ResourceKind::Images, ResourceVerb::Remove) => "image",
        (ResourceKind::Volumes, ResourceVerb::Remove) => "volume",
        (ResourceKind::Networks, ResourceVerb::Remove) => "network",
        (ResourceKind::Projects, verb) => {
            let word = match verb {
                ResourceVerb::Start => "start",
                ResourceVerb::Stop => "stop",
                ResourceVerb::Restart => "restart",
                ResourceVerb::Down => "down",
                ResourceVerb::Up => return Some(up_command(&ContainerRef::new(target)?, privilege)),
                ResourceVerb::Remove | ResourceVerb::Pull => return None,
            };
            ContainerRef::new(target)?;
            return Some(format!("cd / && {prefix}docker compose -p {target} {word} </dev/null"));
        }
        _ => return None,
    };
    Some(format!("{prefix}docker {noun} rm {target} </dev/null"))
}

fn up_command(project: &ContainerRef, privilege: Privilege) -> String {
    let (prefix, name) = (privilege.prefix(), project.as_str());
    format!(
        r#"i=$({prefix}docker ps -aq --filter label=com.docker.compose.project={name} </dev/null | head -n 1)
[ -n "$i" ] || {{ echo "Error: the project has no containers" >&2; exit 1; }}
l() {{ {prefix}docker inspect --format "{{{{index .Config.Labels \"com.docker.compose.project.$1\"}}}}" "$i" </dev/null; }}
d=$(l working_dir)
f=$(l config_files)
[ -n "$f" ] || {{ echo "Error: the project does not say which Compose files made it" >&2; exit 1; }}
cd "$d" || exit 1
set -f
IFS=,
set --
for x in $f; do set -- "$@" -f "$x"; done
{prefix}docker compose -p {name} --project-directory "$d" "$@" up -d </dev/null"#
    )
}

pub fn compose_file(path: &str) -> Option<DockerTask> {
    let path = path.trim();
    let valid = path.starts_with('/') && path.len() <= MAX_REFERENCE_CHARS && !path.chars().any(char::is_control);
    valid.then(|| DockerTask::UpFile(path.to_string()))
}

pub fn docker_task_command(task: &DockerTask, privilege: Privilege) -> Option<String> {
    let prefix = privilege.prefix();
    Some(match task {
        DockerTask::Prune(kind) => {
            let noun = match kind {
                ResourceKind::Images => "image",
                ResourceKind::Volumes => "volume",
                ResourceKind::Networks => "network",
                ResourceKind::Projects => return None,
            };
            format!("{prefix}docker {noun} prune -f </dev/null")
        }
        DockerTask::Pull(image) => format!("{prefix}docker pull {} </dev/null", image.as_str()),
        DockerTask::UpFile(path) => {
            compose_file(path)?;
            format!("cd / && {prefix}docker compose -f {} up -d </dev/null", quoted(path))
        }
    })
}

#[cfg(test)]
mod tests;
