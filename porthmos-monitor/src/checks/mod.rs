use std::net::IpAddr;

use crate::parse::sections;

const MAX_HOST_BYTES: usize = 253;
const MAX_ADDRESSES: usize = 20;
const REASON_LIMIT: usize = 200;
const TRAILER: &str = "@porthmos ";
const TIMEOUT_STATUSES: [u32; 2] = [124, 143];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CheckKind {
    #[default]
    Port,
    Ping,
    Lookup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    kind: CheckKind,
    host: String,
    port: u16,
}

impl Check {
    pub fn new(kind: CheckKind, host: &str, port: &str) -> Option<Self> {
        let host = host.trim();
        let allowed = |character: char| character.is_ascii_alphanumeric() || ".-_:".contains(character);
        if host.is_empty() || host.len() > MAX_HOST_BYTES || host.starts_with('-') || !host.chars().all(allowed) {
            return None;
        }
        let port = if kind == CheckKind::Port { port.trim().parse::<u16>().ok().filter(|port| *port > 0)? } else { 0 };
        Some(Self { kind, host: host.to_string(), port })
    }

    pub fn kind(&self) -> CheckKind {
        self.kind
    }

    pub fn target(&self) -> String {
        match self.kind {
            CheckKind::Port if self.host.contains(':') => format!("[{}]:{}", self.host, self.port),
            CheckKind::Port => format!("{}:{}", self.host, self.port),
            CheckKind::Ping | CheckKind::Lookup => self.host.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    Open { millis: Option<u64> },
    Refused,
    TimedOut,
    Unreachable,
    NotResolved,
    Replies { sent: u32, received: u32, average: Option<String> },
    NoReply { sent: u32 },
    Addresses(Vec<String>),
    NoTool,
    Failed(String),
}

pub fn check_script(check: &Check) -> String {
    let Check { kind, host, port } = check;
    let body = match kind {
        CheckKind::Port => format!(
            r#"if command -v bash >/dev/null 2>&1 && command -v timeout >/dev/null 2>&1; then
  tool=bash; start=$(date +%s%N); out=$(timeout 5 bash -c 'exec 3<>"/dev/tcp/$0/$1"' '{host}' {port} 2>&1); status=$?; end=$(date +%s%N)
elif command -v nc >/dev/null 2>&1; then
  tool=nc; start=$(date +%s%N); out=$(nc -z -v -w 5 '{host}' {port} 2>&1); status=$?; end=$(date +%s%N)
fi"#
        ),
        CheckKind::Ping => format!(
            r#"if command -v ping >/dev/null 2>&1; then
  tool=ping; out=$(ping -c 4 -W 2 '{host}' 2>&1); status=$?
fi"#
        ),
        CheckKind::Lookup => format!(
            r#"if command -v getent >/dev/null 2>&1; then
  tool=getent; out=$(getent ahosts '{host}' 2>/dev/null || getent hosts '{host}' 2>&1); status=$?
fi"#
        ),
    };
    format!(
        "LC_ALL=C; export LC_ALL\ntool=none; status=127; out=; start=-; end=-\n{body}\nprintf '%s\\n' \"$out\" | head -n 100\nprintf '{TRAILER}%s %s %s %s\\n' \"$tool\" \"$status\" \"$start\" \"$end\"\n"
    )
}

struct Ran<'a> {
    status: u32,
    millis: Option<u64>,
    output: &'a str,
}

fn split(text: &str) -> Option<Option<Ran<'_>>> {
    let at = text.rfind(TRAILER)?;
    let mut words = text[at + TRAILER.len()..].split_whitespace();
    if words.next()? == "none" {
        return Some(None);
    }
    let status = words.next()?.parse().ok()?;
    let mut nanos = || words.next().and_then(|word| word.parse::<u128>().ok());
    let millis = match (nanos(), nanos()) {
        (Some(start), Some(end)) => end.checked_sub(start).and_then(|spent| u64::try_from(spent / 1_000_000).ok()),
        _ => None,
    };
    Some(Some(Ran { status, millis, output: &text[..at] }))
}

fn explained(output: &str) -> CheckOutcome {
    let lower = output.to_ascii_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if says(&["refused"]) {
        CheckOutcome::Refused
    } else if says(&["not known", "bad address", "name resolution", "no address associated", "getaddrinfo"]) {
        CheckOutcome::NotResolved
    } else if says(&["unreachable", "no route"]) {
        CheckOutcome::Unreachable
    } else if says(&["timed out"]) {
        CheckOutcome::TimedOut
    } else {
        let line = output.lines().find_map(|line| sections::text(line.as_bytes(), REASON_LIMIT));
        CheckOutcome::Failed(line.unwrap_or_default())
    }
}

fn number_before(line: &str, marker: &str) -> Option<u32> {
    line[..line.find(marker)?].split_whitespace().next_back()?.parse().ok()
}

fn pinged(output: &str) -> Option<CheckOutcome> {
    let summary = output.lines().find(|line| line.contains(" packets transmitted"))?;
    let sent = number_before(summary, " packets transmitted")?;
    let received = number_before(summary, " received").or_else(|| number_before(summary, " packets received"))?;
    if received == 0 {
        return Some(CheckOutcome::NoReply { sent });
    }
    let average = output
        .lines()
        .find(|line| line.contains("min/avg/max"))
        .and_then(|line| line.split_once('=')?.1.split('/').nth(1))
        .and_then(|value| value.trim().parse::<f32>().ok())
        .map(|value| format!("{value:.1}"));
    Some(CheckOutcome::Replies { sent, received, average })
}

fn addresses(output: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for address in output.lines().filter_map(|line| line.split_whitespace().next()?.parse::<IpAddr>().ok()) {
        let address = address.to_string();
        if found.len() < MAX_ADDRESSES && !found.contains(&address) {
            found.push(address);
        }
    }
    found
}

pub fn parse_check(check: &Check, output: &[u8]) -> Option<CheckOutcome> {
    let text = String::from_utf8_lossy(output);
    let Some(ran) = split(&text)? else {
        return Some(CheckOutcome::NoTool);
    };
    Some(match check.kind {
        CheckKind::Port if ran.status == 0 => CheckOutcome::Open { millis: ran.millis },
        CheckKind::Port if TIMEOUT_STATUSES.contains(&ran.status) => CheckOutcome::TimedOut,
        CheckKind::Port => explained(ran.output),
        CheckKind::Ping => pinged(ran.output).unwrap_or_else(|| explained(ran.output)),
        CheckKind::Lookup => match addresses(ran.output) {
            found if !found.is_empty() => CheckOutcome::Addresses(found),
            _ if ran.status == 2 => CheckOutcome::NotResolved,
            _ => explained(ran.output),
        },
    })
}

#[cfg(test)]
mod tests;
