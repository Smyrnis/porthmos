use std::iter::Peekable;
use std::str::Chars;

#[derive(Default)]
pub(super) struct Word {
    pub(super) text: String,
    pub(super) expands: bool,
    quoted: bool,
}

#[derive(Default)]
pub(super) struct Segment {
    pub(super) words: Vec<Word>,
    pub(super) writes: Vec<String>,
    pub(super) reads: bool,
    pub(super) piped: bool,
}

#[derive(Clone, Copy)]
enum Target {
    Word,
    Write,
    Read,
    Duplicate,
}

struct Lexer {
    done: Vec<Segment>,
    segment: Segment,
    word: Option<Word>,
    target: Target,
}

impl Lexer {
    fn push(&mut self, character: char) {
        self.word.get_or_insert_default().text.push(character);
    }

    fn expanding(&mut self, character: char) {
        let word = self.word.get_or_insert_default();
        word.text.push(character);
        word.expands = true;
    }

    fn open_quoted(&mut self) {
        self.word.get_or_insert_default().quoted = true;
    }

    fn end_word(&mut self) {
        let Some(mut word) = self.word.take() else {
            return;
        };
        if word.text == "{" && !word.quoted {
            self.finish_segment(false);
            return;
        }
        match std::mem::replace(&mut self.target, Target::Word) {
            Target::Word => {
                word.expands |= braces_expand(&word.text);
                self.segment.words.push(word);
            }
            Target::Write => self.segment.writes.push(word.text),
            Target::Read => self.segment.reads = true,
            Target::Duplicate => {
                let descriptor = word.text == "-" || word.text.bytes().all(|byte| byte.is_ascii_digit());
                if !descriptor {
                    self.segment.writes.push(word.text);
                }
            }
        }
    }

    fn end_segment(&mut self, piped: bool) {
        self.end_word();
        self.finish_segment(piped);
    }

    fn finish_segment(&mut self, piped: bool) {
        let next = Segment { piped, ..Segment::default() };
        let ended = std::mem::replace(&mut self.segment, next);
        if ended.words.is_empty() && ended.writes.is_empty() && !ended.reads {
            self.segment.piped |= ended.piped;
        } else {
            self.done.push(ended);
        }
    }

    fn redirect(&mut self, target: Target) {
        if self.word.as_ref().is_some_and(|word| word.text.chars().all(|character| character.is_ascii_digit())) {
            self.word = None;
        }
        self.end_word();
        self.target = target;
    }
}

fn braces_expand(text: &str) -> bool {
    text.find('{').is_some_and(|open| {
        let inside = &text[open..];
        inside.contains('}') && (inside.contains(',') || inside.contains(".."))
    })
}

fn single_quoted(characters: &mut Peekable<Chars>, lexer: &mut Lexer) -> Option<()> {
    lexer.open_quoted();
    loop {
        match characters.next()? {
            '\'' => return Some(()),
            character => lexer.push(character),
        }
    }
}

fn double_quoted(characters: &mut Peekable<Chars>, lexer: &mut Lexer) -> Option<()> {
    lexer.open_quoted();
    loop {
        match characters.next()? {
            '"' => return Some(()),
            '`' => return None,
            '$' if characters.peek() == Some(&'(') => return None,
            '$' => lexer.expanding('$'),
            '\\' => match characters.next()? {
                '\n' => {}
                character @ ('$' | '`' | '"' | '\\') => lexer.push(character),
                character => {
                    lexer.push('\\');
                    lexer.push(character);
                }
            },
            character => lexer.push(character),
        }
    }
}

pub(super) fn segments(command: &str) -> Option<Vec<Segment>> {
    let mut lexer = Lexer { done: Vec::new(), segment: Segment::default(), word: None, target: Target::Word };
    let mut characters = command.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            ' ' | '\t' | '\r' => lexer.end_word(),
            '\n' | ';' | '(' | ')' => lexer.end_segment(false),
            '|' => {
                let or = characters.next_if_eq(&'|').is_some();
                characters.next_if_eq(&'&');
                lexer.end_segment(!or);
            }
            '&' if characters.peek() == Some(&'>') => {
                characters.next();
                characters.next_if_eq(&'>');
                lexer.redirect(Target::Write);
            }
            '&' => {
                characters.next_if_eq(&'&');
                lexer.end_segment(false);
            }
            '>' => {
                if characters.peek() == Some(&'(') {
                    return None;
                }
                let duplicates = characters.next_if(|next| matches!(next, '>' | '&' | '|')) == Some('&');
                lexer.redirect(if duplicates { Target::Duplicate } else { Target::Write });
            }
            '<' => {
                if matches!(characters.peek(), Some('(' | '<')) {
                    return None;
                }
                let both = characters.next_if_eq(&'>').is_some();
                characters.next_if_eq(&'&');
                lexer.redirect(if both { Target::Write } else { Target::Read });
            }
            '\\' => match characters.next()? {
                '\n' => {}
                escaped => {
                    lexer.open_quoted();
                    lexer.push(escaped);
                }
            },
            '\'' => single_quoted(&mut characters, &mut lexer)?,
            '"' => double_quoted(&mut characters, &mut lexer)?,
            '`' => return None,
            '$' if matches!(characters.peek(), Some('(' | '\'')) => return None,
            '#' if lexer.word.is_none() => while characters.next_if(|next| *next != '\n').is_some() {},
            '$' | '*' | '?' | '[' => lexer.expanding(character),
            other => lexer.push(other),
        }
    }
    lexer.end_segment(false);
    Some(lexer.done)
}
