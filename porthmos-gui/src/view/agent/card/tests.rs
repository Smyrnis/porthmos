use std::time::Instant;

use iced::advanced::widget::Tree;
use porthmos_core::{ApprovalAsk, ApprovalCard, CardText, Caution, ProviderKind};

use super::{body, caution_line, claims, preview, remember_verb, summary, verbs, view};
use crate::agent::Card;
use crate::theme::{ThemeSettings, palette_for};

fn run(command: &str) -> ApprovalCard {
    let ask = ApprovalAsk::Run {
        command: CardText::new(command),
        caution: None,
        rememberable: false,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };
    card("read_file", ask)
}

fn send(text: &str, truncated: bool) -> ApprovalCard {
    let ask = ApprovalAsk::Send { text: CardText::new(text), truncated, provider: ProviderKind::Anthropic.into() };
    card("read_file", ask)
}

fn card(tool: &str, ask: ApprovalAsk) -> ApprovalCard {
    ApprovalCard {
        id: 1,
        connection: "web".to_string(),
        tool: tool.to_string(),
        production: true,
        ask,
        queued: Vec::new(),
    }
}

#[test]
fn each_card_says_what_it_approves() {
    let command = format!("cat -- /var/log/{}", "a".repeat(2000));
    let asked = summary(&run(&command), 3);
    assert_eq!(asked, ["web · Production", "1 of 3", "Run read file on the server?"]);
    assert_eq!(body(&run(&command), false), command);
    assert_eq!(verbs(&run(&command).ask), ("Decline".to_string(), "Run".to_string()));

    let result = send("one\ntwo\n", false);
    assert_eq!(
        summary(&result, 1),
        ["web · Production", "1 of 1", "Send the result of read file to Claude?", "2 lines · 8 B"]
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
    assert_eq!(super::body_height(700.0), 370.0);
    assert_eq!(super::body_height(600.0), 270.0);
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
    let palette = palette_for(&ThemeSettings::default());
    let tree = |alternate| {
        let shown = Card { approval: run("uptime"), waiting: 1, opened: false, shown_at: Instant::now(), alternate };
        Tree::new(view(&shown, "", "", 700.0, &palette))
    };

    let (first, second) = (tree(false), tree(true));

    assert!(!first.children.is_empty());
    for (before, after) in first.children.iter().zip(&second.children) {
        assert!(before.tag != after.tag);
    }
}

fn command_card(caution: Option<Caution>, rememberable: bool) -> ApprovalCard {
    let ask = ApprovalAsk::Run {
        command: CardText::new("reboot"),
        caution,
        rememberable,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };
    card("run_command", ask)
}

#[test]
fn the_card_offers_always_allow_only_when_it_may() {
    assert_eq!(
        remember_verb(&command_card(None, true).ask, "run_command").as_deref(),
        Some("Always allow this command")
    );
    let wildcard = card(
        "run_command",
        ApprovalAsk::Run {
            command: CardText::new("rm /tmp/*.log"),
            caution: None,
            rememberable: true,
            privilege: porthmos_core::RunsAs::Unknown,
            verify: None,
            undo: None,
        },
    );
    assert_eq!(remember_verb(&wildcard.ask, "run_command").as_deref(), Some("Allow this command in this chat"));
    assert_eq!(
        remember_verb(&command_card(None, true).ask, "get_server_info").as_deref(),
        Some("Allow reads in this chat")
    );
    assert_eq!(remember_verb(&command_card(None, false).ask, "run_command"), None);
    assert_eq!(remember_verb(&send("one", false).ask, "run_command"), None);
}

#[test]
fn a_destructive_card_says_why_it_asks() {
    let all = [Caution::Removes, Caution::Disk, Caution::Power, Caution::Lockout, Caution::Wide, Caution::Unreadable];
    let mut reasons: Vec<String> =
        all.map(|caution| summary(&command_card(Some(caution), false), 1)[3].clone()).to_vec();
    assert!(reasons.iter().all(|reason| reason.ends_with("so it always asks") || reason.contains("always asks")));
    assert!(reasons.iter().all(|reason| !reason.starts_with("gui.")), "{reasons:?}");
    reasons.sort();
    reasons.dedup();
    assert_eq!(reasons.len(), all.len());
    assert_eq!(summary(&command_card(None, false), 1).len(), 3);
}

#[test]
fn only_a_production_card_names_production() {
    let elsewhere = ApprovalCard { production: false, ..command_card(None, true) };

    assert_eq!(summary(&elsewhere, 1)[0], "web");
    assert_eq!(summary(&command_card(None, false), 1)[0], "web · Production");
}

#[test]
fn a_command_card_asks_about_the_command_not_the_tool_name() {
    assert_eq!(summary(&command_card(None, true), 1)[2], "Run this command on the server?");
}

#[test]
fn the_card_says_who_runs_the_command_and_labels_the_agents_claims() {
    let ask = ApprovalAsk::Run {
        command: CardText::new("sudo systemctl restart nginx"),
        caution: None,
        rememberable: false,
        privilege: porthmos_core::RunsAs::Elevated,
        verify: Some(CardText::new("systemctl is-active nginx")),
        undo: None,
    };
    let approval = ApprovalCard {
        id: 1,
        connection: "web-1".to_string(),
        tool: "run_command".to_string(),
        production: false,
        ask,
        queued: Vec::new(),
    };

    assert!(summary(&approval, 1).iter().any(|line| line.contains("sudo")));
    assert_eq!(body(&approval, false), "sudo systemctl restart nginx");
    let shown = claims(&approval.ask);
    assert_eq!(shown.len(), 1);
    assert!(shown[0].0.contains("agent says"), "{shown:?}");
    assert_eq!(shown[0].1, "systemctl is-active nginx");
}

#[test]
fn only_a_command_with_a_caution_has_a_warning_line() {
    let ask = |caution| ApprovalAsk::Run {
        command: CardText::new("rm -rf x"),
        caution,
        rememberable: false,
        privilege: porthmos_core::RunsAs::Unknown,
        verify: None,
        undo: None,
    };

    assert_eq!(caution_line(&ask(None)), None);
    assert_eq!(caution_line(&ask(Some(Caution::Removes))), Some(super::why(Caution::Removes)));
    assert_eq!(caution_line(&send("hi", false).ask), None);
}
