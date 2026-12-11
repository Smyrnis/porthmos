use super::{
    Container, ContainerDetails, ContainerRef, ContainerState, ContainersSnapshot, DockerProblem, MAX_CONTAINERS,
    ParsedContainers, ParsedInspect, docker_problem,
};
use crate::{
    Privilege,
    parse::{
        sections,
        split::{self, Name, Split},
    },
    probe::Token,
    sudo_problem,
};

const TEXT_LIMIT: usize = 512;
const PORTS_LIMIT: usize = 2048;
const LIST_LIMIT: usize = 200;
const COMMAND_LIMIT: usize = 4096;
const ROW_FIELDS: usize = 7;
const FAILED_LISTING: &[u8] = b"!failed";

pub(super) fn filled<'a>(lines: &'a [&'a [u8]]) -> impl Iterator<Item = &'a [u8]> {
    lines.iter().copied().filter(|line| !line.iter().all(u8::is_ascii_whitespace))
}

pub(super) fn text(bytes: &[u8]) -> String {
    sections::text(bytes, TEXT_LIMIT).unwrap_or_default()
}

pub(super) fn unquoted(bytes: &[u8]) -> String {
    let cleaned = sections::text(bytes, COMMAND_LIMIT).unwrap_or_default();
    let inner = cleaned.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(&cleaned);
    let mut plain = String::with_capacity(inner.len());
    let mut characters = inner.chars().peekable();
    while let Some(character) = characters.next() {
        let escaped = (character == '\\').then(|| characters.next_if(|next| matches!(next, '"' | '\\' | '/')));
        plain.push(escaped.flatten().unwrap_or(character));
    }
    plain
}

fn present(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

fn operating_system(split: &Split<'_>) -> Result<(), Option<String>> {
    match split.first_line(Name::Os).and_then(|line| sections::text(line, 64)) {
        Some(os) if os == "Linux" => Ok(()),
        os => Err(os),
    }
}

fn row(line: &[u8]) -> Option<Container> {
    let fields: Vec<&[u8]> = line.split(|byte| *byte == b'\t').collect();
    let [id, name, image, state, status, ports, project] = <[&[u8]; ROW_FIELDS]>::try_from(fields).ok()?;
    Some(Container {
        id: ContainerRef::new(std::str::from_utf8(id).ok()?)?,
        name: sections::text(name, TEXT_LIMIT)?,
        image: text(image),
        state: ContainerState::from_text(&text(state)),
        status: text(status),
        ports: sections::text(ports, PORTS_LIMIT).unwrap_or_default(),
        project: present(unquoted(project)),
    })
}

fn listed(split: &Split<'_>, privilege: Privilege) -> ParsedContainers {
    let Some(lines) = split.lines(Name::Containers) else {
        return ParsedContainers::Garbled;
    };
    if lines.contains(&FAILED_LISTING) {
        return ParsedContainers::Garbled;
    }
    let containers = filled(lines).filter_map(row).take(MAX_CONTAINERS).collect();
    ParsedContainers::Linux(Box::new(ContainersSnapshot { containers, privilege }))
}

pub(super) fn access(split: &Split<'_>) -> Result<Privilege, ParsedContainers> {
    match operating_system(split) {
        Ok(()) => {}
        Err(Some(os)) => return Err(ParsedContainers::Unsupported { os }),
        Err(None) => return Err(ParsedContainers::Garbled),
    }
    let mut access = filled(split.lines(Name::Access).unwrap_or_default());
    Err(match access.next() {
        Some(b"direct") => return Ok(Privilege::Direct),
        Some(b"sudo") => return Ok(Privilege::Sudo),
        Some(b"missing") => ParsedContainers::NoDocker,
        Some(b"down") => ParsedContainers::NotRunning,
        Some(b"refused") => ParsedContainers::NoAccess(None),
        Some(b"sudofailed") => {
            let reason = access.map(text).collect::<Vec<String>>().join("\n");
            match (sudo_problem(&reason), docker_problem(&reason)) {
                (Some(problem), _) => ParsedContainers::NoAccess(Some(problem)),
                (None, Some(DockerProblem::NotRunning)) => ParsedContainers::NotRunning,
                (None, _) => ParsedContainers::NoAccess(None),
            }
        }
        _ => ParsedContainers::Garbled,
    })
}

pub fn parse_containers(output: &[u8], token: &Token) -> ParsedContainers {
    let split = split::split(output, token);
    match access(&split) {
        Ok(privilege) => listed(&split, privilege),
        Err(problem) => problem,
    }
}

fn keep(list: &mut Vec<String>, entry: String) {
    if !entry.is_empty() && list.len() < LIST_LIMIT {
        list.push(entry);
    }
}

pub fn parse_inspect(output: &[u8], token: &Token) -> ParsedInspect {
    let split = split::split(output, token);
    match operating_system(&split) {
        Ok(()) => {}
        Err(Some(_)) => return ParsedInspect::Unsupported,
        Err(None) => return ParsedInspect::Garbled,
    }
    let Some(lines) = split.lines(Name::Inspect) else {
        return ParsedInspect::Garbled;
    };
    let mut details = ContainerDetails {
        image: String::new(),
        created: String::new(),
        state: ContainerState::Other,
        exit_code: None,
        restart_policy: String::new(),
        command: String::new(),
        ports: Vec::new(),
        mounts: Vec::new(),
        networks: Vec::new(),
        project: None,
        service: None,
        env_names: Vec::new(),
    };
    let mut found = false;
    let mut command = Vec::new();
    for line in filled(lines) {
        let mut fields = line.split(|byte| *byte == b'\t');
        let key = fields.next().unwrap_or_default();
        let values: Vec<&[u8]> = fields.collect();
        let first = values.first().copied().unwrap_or_default();
        match key {
            b"image" => {
                found = true;
                details.image = unquoted(first);
            }
            b"created" => details.created = unquoted(first),
            b"state" => details.state = ContainerState::from_text(&unquoted(first)),
            b"exit" => details.exit_code = text(first).parse().ok(),
            b"restart" => details.restart_policy = unquoted(first),
            b"path" | b"arg" => keep(&mut command, unquoted(first)),
            b"port" => {
                let bindings: Vec<String> = values.iter().skip(1).map(|value| text(value)).collect();
                let port = text(first);
                let entry = if bindings.is_empty() { port } else { format!("{port} -> {}", bindings.join(", ")) };
                keep(&mut details.ports, entry);
            }
            b"mount" => {
                if let [kind, source, destination, writable] = values[..] {
                    let mode = if writable == b"false" { " (ro)" } else { "" };
                    let entry = format!("{} {} -> {}{mode}", text(kind), unquoted(source), unquoted(destination));
                    keep(&mut details.mounts, entry);
                }
            }
            b"network" => keep(&mut details.networks, unquoted(first)),
            b"env" => {
                let entry = unquoted(first);
                let name = entry.split('=').next().unwrap_or_default();
                keep(&mut details.env_names, name.to_string());
            }
            b"project" => details.project = present(unquoted(first)),
            b"service" => details.service = present(unquoted(first)),
            _ => {}
        }
    }
    details.command = command.join(" ").chars().take(COMMAND_LIMIT).collect();
    if found {
        return ParsedInspect::Found(Box::new(details));
    }
    let said: Vec<String> = filled(lines).map(text).collect();
    docker_problem(&said.join("\n")).map_or(ParsedInspect::Garbled, ParsedInspect::Problem)
}
