use super::super::lex::{self, Segment, Word};
use super::super::{MAX_COMMAND_BYTES, MAX_SEGMENT_WORDS, is_assignment};

// Commands that only report the state of the machine. Ones that show the contents of files or logs
// (cat, tail, grep on files, journalctl) are left out, so reading those still asks.
const REPORTS: [&str; 17] = [
    "ls", "df", "du", "free", "uptime", "hostname", "whoami", "id", "uname", "date", "pwd", "ps", "lsblk", "stat",
    "ss", "netstat", "lscpu",
];
const FILTERS: [&str; 6] = ["head", "tail", "wc", "sort", "uniq", "grep"];
const CHANGING_WORDS: [&str; 8] = ["add", "del", "delete", "flush", "set", "change", "replace", "append"];

pub fn is_read_only(command: &str) -> bool {
    if command.len() > MAX_COMMAND_BYTES {
        return false;
    }
    let Some(segments) = lex::segments(command) else {
        return false;
    };
    !segments.is_empty() && segments.iter().all(read_only_segment)
}

fn read_only_segment(segment: &Segment) -> bool {
    let words = &segment.words;
    let plain = !segment.reads
        && segment.writes.is_empty()
        && words.len() <= MAX_SEGMENT_WORDS
        && words.iter().all(|word| !word.expands)
        && words.first().is_some_and(|first| !is_assignment(first));
    let Some(name) = words.first().map(|first| first.text.as_str()).filter(|_| plain) else {
        return false;
    };
    let arguments = &words[1..];
    match name {
        _ if REPORTS.contains(&name) => {
            !arguments.iter().any(|word| word.text == "-o" || word.text.starts_with("--output"))
        }
        "ip" => ip_shows(arguments),
        "systemctl" => arguments.first().is_some_and(|word| {
            matches!(
                word.text.as_str(),
                "status" | "is-active" | "is-enabled" | "is-failed" | "list-units" | "list-unit-files" | "show"
            )
        }),
        "docker" => arguments.first().is_some_and(|word| matches!(word.text.as_str(), "ps" | "images" | "version")),
        _ if FILTERS.contains(&name) && segment.piped => filters_only(name, arguments),
        _ => false,
    }
}

fn ip_shows(arguments: &[Word]) -> bool {
    let object = arguments.iter().find(|word| !word.text.starts_with('-'));
    object.is_some_and(|word| matches!(word.text.as_str(), "addr" | "address" | "a" | "link" | "l" | "route" | "r"))
        && !arguments.iter().any(|word| CHANGING_WORDS.contains(&word.text.as_str()))
}

// A filter after a pipe reads the pipe, not a file: only switches, counts and (for grep) one pattern.
fn filters_only(name: &str, arguments: &[Word]) -> bool {
    let follows = |word: &Word| word.text == "-f" || word.text == "-F" || word.text.starts_with("--follow");
    let writes = |word: &Word| word.text == "-o" || word.text.starts_with("--output") || word.text.starts_with("-f");
    let positional = arguments
        .iter()
        .filter(|word| !word.text.starts_with('-') && !word.text.chars().all(|c| c.is_ascii_digit()))
        .count();
    let wanted = usize::from(name == "grep");
    !arguments.iter().any(|word| follows(word) || (name == "sort" && writes(word))) && positional == wanted
}
