const CUT_NOTE: &str = "\n[result cut here; narrow the request]";

pub fn cap_result(text: &str, truncated: bool, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text.to_owned(), truncated);
    }
    let kept = text.floor_char_boundary(limit.saturating_sub(CUT_NOTE.len()));
    let mut capped = format!("{}{CUT_NOTE}", &text[..kept]);
    capped.truncate(limit);
    (capped, true)
}

#[cfg(test)]
mod tests;
