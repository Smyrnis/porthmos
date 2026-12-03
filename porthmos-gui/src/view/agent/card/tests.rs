use std::time::Instant;

use iced::advanced::widget::Tree;
use porthmos_core::{ApprovalAsk, ApprovalCard, CardText, ProviderKind};

use super::{body, preview, summary, verbs, view};
use crate::agent::Card;
use crate::theme::{Palette, ThemeSettings};

fn run(command: &str) -> ApprovalCard {
    let ask = ApprovalAsk::Run { command: CardText::new(command) };
    ApprovalCard { id: 1, connection: "web".to_string(), tool: "read_file".to_string(), ask }
}

fn send(text: &str, truncated: bool) -> ApprovalCard {
    let ask = ApprovalAsk::Send { text: CardText::new(text), truncated, provider: ProviderKind::Anthropic.into() };
    ApprovalCard { id: 1, connection: "web".to_string(), tool: "read_file".to_string(), ask }
}

#[test]
fn each_card_says_what_it_approves() {
    let command = format!("cat -- /var/log/{}", "a".repeat(2000));
    let asked = summary(&run(&command), 3);
    assert_eq!(asked, ["web · Production", "1 of 3", "Run read_file on the server?"]);
    assert_eq!(body(&run(&command), false), command);
    assert_eq!(verbs(&run(&command).ask), ("Decline".to_string(), "Run".to_string()));

    let result = send("one\ntwo\n", false);
    assert_eq!(
        summary(&result, 1),
        ["web · Production", "1 of 1", "Send the result of read_file to Claude?", "2 lines · 8 B"]
    );
    assert_eq!(verbs(&result.ask), ("Withhold".to_string(), "Send".to_string()));
    assert_eq!(summary(&send("one", true), 1)[3..], ["1 line · 3 B", "Cut to the size limit"]);
}

#[test]
fn a_short_text_is_all_shown_and_a_long_one_line_text_is_not() {
    for text in ["", "one", "1\n2\n3\n4\n5\n6\n", &"x".repeat(256), &"é".repeat(256), &"界".repeat(128)] {
        assert_eq!(preview(text), (text.to_string(), true), "{text}");
    }

    assert_eq!(preview(&"x".repeat(48 * 1024)), ("x".repeat(256), false));
    assert_eq!(preview(&"é".repeat(257)), ("é".repeat(256), false));
    assert_eq!(preview(&"界".repeat(129)), ("界".repeat(128), false));
    assert_eq!(preview(&"\u{301}".repeat(601)), ("\u{301}".repeat(600), false));
    assert_eq!(preview("1\n2\n3\n4\n5\n6\n7"), ("1\n2\n3\n4\n5\n6\n".to_string(), false));
}

#[test]
fn lines_that_would_wrap_count_as_the_rows_they_take() {
    let line = format!("{}\n", "y".repeat(100));

    assert_eq!(preview(&line.repeat(6)), (line.repeat(2), false));
    assert_eq!(preview(&"\t".repeat(65)), ("\t".repeat(64), false));
}

#[test]
fn control_and_direction_characters_are_drawn_as_marks() {
    let hostile = "cat \u{202e}gpj.exe\u{2066}\u{7}\u{1b}[2J\rrm";

    for card in [run(hostile), send(hostile, false)] {
        for opened in [false, true] {
            assert_eq!(body(&card, opened), "cat ·gpj.exe···[2J·rm");
        }
    }
}

#[test]
fn a_result_is_shown_as_its_first_lines_until_it_is_opened() {
    let text = "1\n2\n3\n4\n5\n6\n7\n8";
    let card = send(text, false);

    assert_eq!(body(&card, false), "1\n2\n3\n4\n5\n6\n");
    assert_eq!(body(&card, true), text);
}

#[test]
fn a_short_window_scrolls_the_card_body_so_its_buttons_stay_on_screen() {
    assert_eq!(super::body_height(700.0), 430.0);
    assert_eq!(super::body_height(600.0), 330.0);
    assert_eq!(super::body_height(320.0), 80.0);
}

#[test]
fn characters_that_would_draw_as_nothing_are_marked_too() {
    let hidden = [
        '\u{ad}',
        '\u{34f}',
        '\u{a0}',
        '\u{180e}',
        '\u{200b}',
        '\u{200d}',
        '\u{2028}',
        '\u{2060}',
        '\u{2800}',
        '\u{3000}',
        '\u{3164}',
        '\u{fe0f}',
        '\u{feff}',
        '\u{fff9}',
        '\u{1d173}',
        '\u{e0041}',
        '\u{e007f}',
        '\u{e0100}',
    ];
    for character in hidden {
        let text = format!("a{character}b");

        for card in [run(&text), send(&text, false)] {
            assert_eq!(body(&card, false), "a·b", "{:x}", u32::from(character));
        }
        assert_eq!(preview(&character.to_string().repeat(257)).0.chars().count(), 256, "{:x}", u32::from(character));
    }
    assert_eq!(body(&send("α β\té", false), false), "α β    é");
}

#[test]
fn a_carriage_return_is_shown_in_a_command_but_is_a_line_end_in_a_result() {
    assert_eq!(body(&run("cat 'a\r\nb'"), false), "cat 'a·\nb'");
    assert_eq!(body(&send("one\r\ntwo\rthree", false), false), "one\ntwo·three");
}

#[test]
fn a_replacing_card_shares_no_widget_state_with_the_one_before() {
    let palette = Palette::new(&ThemeSettings::default());
    let tree = |alternate| {
        let shown = Card { approval: run("uptime"), waiting: 1, opened: false, shown_at: Instant::now(), alternate };
        Tree::new(view(&shown, 700.0, &palette))
    };

    let (first, second) = (tree(false), tree(true));

    assert!(!first.children.is_empty());
    for (before, after) in first.children.iter().zip(&second.children) {
        assert!(before.tag != after.tag);
    }
}
