mod read_only;

use super::lex::{self, Segment, Word};
use super::{
    KEYWORDS, MAX_COMMAND_BYTES, MAX_SEGMENT_WORDS, PREFIXES, SHELLS, base_name, command_position, is_assignment,
};
pub use read_only::is_read_only;

const HARMLESS_TARGET: &str = "/dev/null";
const MAX_NESTED_SHELLS: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandRules {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ruling {
    Denied,
    Allowed,
    Unlisted,
}

impl CommandRules {
    pub fn allowing(command: &str) -> Option<Vec<String>> {
        let segments = lex::segments(command)?;
        let mut patterns: Vec<String> = Vec::new();
        for segment in &segments {
            let pattern = joined(segment.words.iter().map(|word| word.text.as_str()));
            if pattern.is_empty() || pattern.contains('*') {
                return None;
            }
            if !patterns.contains(&pattern) {
                patterns.push(pattern);
            }
        }
        let trial = Self { allow: patterns.clone(), deny: Vec::new() };
        (trial.judge(command) == Ruling::Allowed).then_some(patterns)
    }

    pub fn judge(&self, command: &str) -> Ruling {
        if command.len() > MAX_COMMAND_BYTES {
            return Ruling::Unlisted;
        }
        if self.denies(command, 0) {
            return Ruling::Denied;
        }
        if self.allows(command) { Ruling::Allowed } else { Ruling::Unlisted }
    }

    fn denies(&self, command: &str, depth: usize) -> bool {
        if self.deny.is_empty() || depth > MAX_NESTED_SHELLS {
            return false;
        }
        if listed(&self.deny, command.trim()) {
            return true;
        }
        let Some(segments) = lex::segments(command) else {
            return false;
        };
        segments.iter().any(|segment| self.denies_segment(segment, depth))
    }

    fn denies_segment(&self, segment: &Segment, depth: usize) -> bool {
        if segment.words.len() > MAX_SEGMENT_WORDS {
            return false;
        }
        let start =
            segment.words.iter().position(|word| !is_assignment(word) && !KEYWORDS.contains(&word.text.as_str()));
        let mut words = start.map_or(&[][..], |start| &segment.words[start..]);
        while let Some(first) = words.first() {
            let name = base_name(first);
            if self.denies_words(name, words) {
                return true;
            }
            let arguments = &words[1..];
            if SHELLS.contains(&name) {
                let script = arguments.iter().position(|word| word.text.starts_with('-') && word.text.ends_with('c'));
                return script
                    .and_then(|at| arguments.get(at + 1))
                    .is_some_and(|script| self.denies(&script.text, depth + 1));
            }
            let Some(wrapper) = PREFIXES.iter().find(|wrapper| wrapper.name == name) else {
                return false;
            };
            match command_position(wrapper, arguments) {
                Some(at) => words = &arguments[at..],
                None => {
                    return (0..arguments.len())
                        .any(|at| self.denies_words(base_name(&arguments[at]), &arguments[at..]));
                }
            }
        }
        false
    }

    fn denies_words(&self, name: &str, words: &[Word]) -> bool {
        let rest = words[1..].iter().map(|word| word.text.as_str());
        let written = joined(words.iter().map(|word| word.text.as_str()));
        listed(&self.deny, &written) || listed(&self.deny, &joined(std::iter::once(name).chain(rest)))
    }

    fn allows(&self, command: &str) -> bool {
        if self.allow.is_empty() {
            return false;
        }
        let Some(segments) = lex::segments(command) else {
            return false;
        };
        !segments.is_empty()
            && segments.iter().all(|segment| {
                !segment.reads
                    && segment.writes.iter().all(|target| target == HARMLESS_TARGET)
                    && segment.words.len() <= MAX_SEGMENT_WORDS
                    && segment.words.iter().all(|word| !word.expands)
                    && listed(&self.allow, &joined(segment.words.iter().map(|word| word.text.as_str())))
            })
    }
}

fn joined<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.collect::<Vec<_>>().join(" ")
}

fn listed(patterns: &[String], text: &str) -> bool {
    patterns.iter().any(|pattern| {
        let pattern = joined(pattern.split_whitespace());
        let bare = pattern.strip_suffix(" *");
        !pattern.is_empty() && (bare == Some(text) || matches(pattern.as_bytes(), text.as_bytes()))
    })
}

fn matches(pattern: &[u8], text: &[u8]) -> bool {
    let (mut at, mut in_text) = (0, 0);
    let mut star = None;
    while in_text < text.len() {
        if pattern.get(at) == Some(&b'*') {
            star = Some((at, in_text));
            at += 1;
        } else if pattern.get(at) == Some(&text[in_text]) {
            at += 1;
            in_text += 1;
        } else if let Some((star_at, taken)) = star {
            at = star_at + 1;
            in_text = taken + 1;
            star = Some((star_at, taken + 1));
        } else {
            return false;
        }
    }
    pattern[at..].iter().all(|byte| *byte == b'*')
}

#[cfg(test)]
mod tests;
