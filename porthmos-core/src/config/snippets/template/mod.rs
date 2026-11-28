use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingVariable(pub String);

pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

fn is_name(text: &str) -> bool {
    let mut characters = text.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

enum Piece<'a> {
    Text(&'a str),
    Variable(&'a str),
}

fn pieces(command: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut rest = command;
    let mut start = 0;
    while let Some(open) = rest[start..].find("{{") {
        let open = start + open;
        let inner = open + 2;
        let Some(close) = rest[inner..].find("}}") else {
            break;
        };
        let name = &rest[inner..inner + close];
        if is_name(name) {
            if open > 0 {
                found.push(Piece::Text(&rest[..open]));
            }
            found.push(Piece::Variable(name));
            rest = &rest[inner + close + 2..];
            start = 0;
        } else {
            start = open + 1;
        }
    }
    if !rest.is_empty() {
        found.push(Piece::Text(rest));
    }
    found
}

pub fn variables(command: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for piece in pieces(command) {
        if let Piece::Variable(name) = piece
            && !names.iter().any(|known| known == name)
        {
            names.push(name.to_string());
        }
    }
    names
}

pub fn resolve(command: &str, values: &BTreeMap<String, String>) -> Result<String, MissingVariable> {
    let mut text = String::with_capacity(command.len());
    for piece in pieces(command) {
        match piece {
            Piece::Text(plain) => text.push_str(plain),
            Piece::Variable(name) => {
                let value = values.get(name).ok_or_else(|| MissingVariable(name.to_string()))?;
                text.push_str(&shell_quote(value));
            }
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
