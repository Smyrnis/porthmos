use super::{Part, Piece, parse};

fn plain(text: &str) -> Piece {
    Piece::Plain(text.to_string())
}

#[test]
fn headings_bullets_and_numbered_items_are_told_apart_from_text() {
    let parts = parse("## Disk\n- one\n* two\n3. three\nplain");
    assert_eq!(
        parts,
        vec![
            Part::Heading("Disk".into()),
            Part::Bullet(vec![plain("one")]),
            Part::Bullet(vec![plain("two")]),
            Part::Bullet(vec![plain("3. three")]),
            Part::Line(vec![plain("plain")]),
        ]
    );
}

#[test]
fn bold_and_code_are_found_inline_and_an_unclosed_mark_stays_text() {
    assert_eq!(
        parse("use **df -h** or `du` now")[0],
        Part::Line(vec![
            plain("use "),
            Piece::Bold("df -h".into()),
            plain(" or "),
            Piece::Code("du".into()),
            plain(" now")
        ])
    );
    assert_eq!(parse("2 ** 3 and `open")[0], Part::Line(vec![plain("2 ** 3 and `open")]));
}

#[test]
fn a_fence_becomes_one_block_and_keeps_its_lines_and_marks() {
    let parts = parse("before\n```sh\nls **x**\n  df\n```\nafter");
    assert_eq!(parts[1], Part::Block("ls **x**\n  df".into()));
    assert_eq!(parts.len(), 3);
}

#[test]
fn an_unterminated_fence_still_shows_what_was_written() {
    assert_eq!(parse("```\nls")[0], Part::Block("ls".into()));
}

#[test]
fn table_rows_stay_together_as_aligned_text() {
    let parts = parse("| a | b |\n|---|---|\n| 1 | 2 |\nafter");
    assert_eq!(parts[0], Part::Block("| a | b |\n|---|---|\n| 1 | 2 |".into()));
}

#[test]
fn text_with_non_ascii_characters_does_not_break_the_inline_scan() {
    assert_eq!(
        parse("η **δίσκος** γεμάτος")[0],
        Part::Line(vec![plain("η "), Piece::Bold("δίσκος".into()), plain(" γεμάτος")])
    );
}
