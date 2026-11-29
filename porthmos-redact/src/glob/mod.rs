const SEPARATOR: char = '/';

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token {
    Literal(char),
    AnyOne,
    Star,
    DoubleStar,
}

#[derive(Clone)]
pub(crate) struct Glob {
    tokens: Vec<Token>,
    file_name_only: bool,
}

pub(crate) fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

fn tokenize(pattern: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    for character in pattern.chars() {
        match (character, tokens.last().copied()) {
            ('*', Some(Token::Star)) => {
                tokens.pop();
                tokens.push(Token::DoubleStar);
            }
            ('*', Some(Token::DoubleStar)) => {}
            ('*', _) => tokens.push(Token::Star),
            ('?', _) => tokens.push(Token::AnyOne),
            (other, _) => tokens.push(Token::Literal(other)),
        }
    }
    tokens
}

impl Glob {
    pub(crate) fn new(pattern: &str) -> Glob {
        let normalized = normalize(pattern);
        Glob { file_name_only: !normalized.contains(SEPARATOR), tokens: tokenize(&normalized) }
    }

    pub(crate) fn matches_normalized(&self, path: &str) -> bool {
        let subject = if self.file_name_only { path.rsplit(SEPARATOR).next().unwrap_or(path) } else { path };
        let characters: Vec<char> = subject.chars().collect();
        let mut reachable = vec![false; characters.len() + 1];
        reachable[0] = true;
        for token in &self.tokens {
            let mut next = vec![false; characters.len() + 1];
            match token {
                Token::Literal(wanted) => {
                    for index in 0..characters.len() {
                        next[index + 1] = reachable[index] && characters[index] == *wanted;
                    }
                }
                Token::AnyOne => {
                    for index in 0..characters.len() {
                        next[index + 1] = reachable[index] && characters[index] != SEPARATOR;
                    }
                }
                Token::Star | Token::DoubleStar => {
                    let crosses = *token == Token::DoubleStar;
                    for index in 0..=characters.len() {
                        let extended = index > 0 && next[index - 1] && (crosses || characters[index - 1] != SEPARATOR);
                        next[index] = reachable[index] || extended;
                    }
                }
            }
            reachable = next;
        }
        reachable[characters.len()]
    }
}

#[cfg(test)]
mod tests;
