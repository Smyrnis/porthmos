use super::*;
use crate::ErrorKind;

const MAX_LINE: usize = 1024 * 1024;

fn event(name: Option<&str>, data: &str) -> SseEvent {
    SseEvent { event: name.map(str::to_string), data: data.to_string() }
}

fn parse_all(bytes: &[u8]) -> Vec<SseEvent> {
    SseParser::new().push(bytes).unwrap()
}

fn parse_in_pieces(bytes: &[u8], piece: usize) -> Vec<SseEvent> {
    let mut parser = SseParser::new();
    let mut events = Vec::new();
    for chunk in bytes.chunks(piece) {
        events.extend(parser.push(chunk).unwrap());
    }
    events
}

const STREAM_LF: &str = "event: message_start\ndata: {\"a\":1}\n\nevent: ping\ndata: {}\n\ndata: bare\n\n";

fn expected_stream() -> Vec<SseEvent> {
    vec![event(Some("message_start"), "{\"a\":1}"), event(Some("ping"), "{}"), event(None, "bare")]
}

#[test]
fn splits_events_on_blank_lines() {
    assert_eq!(parse_all(STREAM_LF.as_bytes()), expected_stream());
}

#[test]
fn handles_lf_crlf_and_cr_line_endings() {
    let crlf = STREAM_LF.replace('\n', "\r\n");
    let cr = STREAM_LF.replace('\n', "\r");
    assert_eq!(parse_all(crlf.as_bytes()), expected_stream());
    assert_eq!(parse_all(cr.as_bytes()), expected_stream());
    assert_eq!(parse_in_pieces(crlf.as_bytes(), 1), expected_stream());
    assert_eq!(parse_in_pieces(cr.as_bytes(), 1), expected_stream());
    assert_eq!(parse_in_pieces(STREAM_LF.as_bytes(), 1), expected_stream());
}

#[test]
fn a_crlf_split_between_pushes_is_one_line_ending() {
    let mut parser = SseParser::new();
    assert!(parser.push(b"data: x\r").unwrap().is_empty());
    assert_eq!(parser.push(b"\n\r").unwrap(), vec![event(None, "x")]);
    assert!(parser.push(b"\ndata: y\n").unwrap().is_empty());
    assert_eq!(parser.push(b"\n").unwrap(), vec![event(None, "y")]);
}

#[test]
fn a_line_split_across_pushes_is_reassembled() {
    let mut parser = SseParser::new();
    assert!(parser.push(b"event: mess").unwrap().is_empty());
    assert!(parser.push(b"age_start\ndata: {\"te").unwrap().is_empty());
    assert!(parser.push(b"xt\":\"hi\"}\n").unwrap().is_empty());
    assert_eq!(parser.push(b"\n").unwrap(), vec![event(Some("message_start"), "{\"text\":\"hi\"}")]);
}

#[test]
fn a_multibyte_character_split_across_pushes_is_intact() {
    for glyph in ["é", "€", "😀"] {
        let stream = format!("data: a{glyph}b\n\n");
        assert_eq!(parse_in_pieces(stream.as_bytes(), 1), vec![event(None, &format!("a{glyph}b"))]);
    }
}

#[test]
fn comment_lines_and_unknown_fields_are_ignored() {
    let stream = ": keep-alive\nid: 7\nretry: 3000\nmystery: field\nevent: ping\n: another\ndata: {}\n\n";
    assert_eq!(parse_all(stream.as_bytes()), vec![event(Some("ping"), "{}")]);
}

#[test]
fn multi_line_data_is_joined_with_newlines() {
    assert_eq!(parse_all(b"data: one\ndata: two\ndata:\ndata: four\n\n"), vec![event(None, "one\ntwo\n\nfour")]);
}

#[test]
fn only_one_leading_space_is_stripped_from_a_value() {
    assert_eq!(parse_all(b"data:  two spaces\n\n"), vec![event(None, " two spaces")]);
    assert_eq!(parse_all(b"data:nospace\n\n"), vec![event(None, "nospace")]);
}

#[test]
fn an_event_name_does_not_leak_into_the_next_event() {
    assert_eq!(parse_all(b"event: first\ndata: 1\n\ndata: 2\n\n"), vec![event(Some("first"), "1"), event(None, "2")]);
}

#[test]
fn a_block_without_data_emits_nothing() {
    assert!(parse_all(b"event: ping\n\n: comment\n\n").is_empty());
}

#[test]
fn an_event_without_a_trailing_blank_line_is_not_emitted_until_it_is_complete() {
    let mut parser = SseParser::new();
    assert!(parser.push(b"event: x\ndata: y\n").unwrap().is_empty());
    assert!(parser.push(b"data: z").unwrap().is_empty());
    assert_eq!(parser.push(b"\n\n").unwrap(), vec![event(Some("x"), "y\nz")]);
}

#[test]
fn a_line_over_1_mib_is_a_protocol_error() {
    let mut parser = SseParser::new();
    let mut line = b"data: ".to_vec();
    line.resize(MAX_LINE + 1, b'a');
    let error = parser.push(&line).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol);
}

#[test]
fn a_line_over_1_mib_built_from_many_small_pushes_is_a_protocol_error() {
    let mut parser = SseParser::new();
    let piece = vec![b'a'; 4096];
    let mut failure = None;
    for _ in 0..(MAX_LINE / piece.len() + 2) {
        if let Err(error) = parser.push(&piece) {
            failure = Some(error);
            break;
        }
    }
    assert_eq!(failure.unwrap().kind, ErrorKind::Protocol);
}

#[test]
fn a_line_of_exactly_1_mib_is_accepted() {
    let mut parser = SseParser::new();
    let mut line = b"data: ".to_vec();
    line.resize(MAX_LINE, b'a');
    line.extend_from_slice(b"\n\n");
    let events = parser.push(&line).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data.len(), MAX_LINE - 6);
}

#[test]
fn invalid_utf8_is_a_protocol_error_not_a_panic() {
    for bytes in [&b"data: \xff\xfe\n\n"[..], b"data: \xe2\x82\n\n", b": \xff\n\n", b"event: \xc3\x28\ndata: x\n\n"] {
        let error = SseParser::new().push(bytes).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Protocol);
        assert!(error.message.chars().count() <= 200);
    }
}

#[test]
fn an_error_message_never_echoes_the_offending_bytes() {
    let error = SseParser::new().push(b"data: \xffSECRETLINE\n\n").unwrap_err();
    assert!(!error.message.contains("SECRETLINE"));
}

const MAX_EVENT: usize = 4 * 1024 * 1024;

fn data_line_of(value_len: usize) -> Vec<u8> {
    let mut line = b"data: ".to_vec();
    line.resize(6 + value_len, b'a');
    line.push(b'\n');
    line
}

const FULL_LINE_VALUE: usize = MAX_LINE - 6;

#[test]
fn an_event_of_many_short_data_lines_is_bounded() {
    let mut parser = SseParser::new();
    let batch = b"data: x\n".repeat(1000);
    let mut pushes = 0;
    let error = loop {
        pushes += 1;
        match parser.push(&batch) {
            Ok(events) => assert!(events.is_empty()),
            Err(error) => break error,
        }
        assert!(pushes < 10_000, "the parser never refused the event");
    };
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert!(error.message.chars().count() <= 200);
    assert!(pushes <= MAX_EVENT / (2 * 1000) + 2);
    assert_eq!(parser.push(b"data: y\n\n").unwrap(), vec![event(None, "y")]);
}

#[test]
fn an_event_just_under_the_cap_is_accepted() {
    let mut parser = SseParser::new();
    for _ in 0..4 {
        assert!(parser.push(&data_line_of(FULL_LINE_VALUE)).unwrap().is_empty());
    }
    let events = parser.push(b"\n").unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data.len(), 4 * FULL_LINE_VALUE + 3);
    assert!(events[0].data.len() <= MAX_EVENT);
}

#[test]
fn an_event_over_the_cap_is_refused_even_when_every_line_is_small_enough() {
    let mut parser = SseParser::new();
    let mut outcome = Ok(Vec::new());
    for _ in 0..5 {
        outcome = parser.push(&data_line_of(FULL_LINE_VALUE));
        if outcome.is_err() {
            break;
        }
    }
    assert_eq!(outcome.unwrap_err().kind, ErrorKind::Protocol);
}

#[test]
fn the_total_resets_after_each_event() {
    let mut parser = SseParser::new();
    for round in 0..5 {
        for _ in 0..3 {
            assert!(parser.push(&data_line_of(FULL_LINE_VALUE)).unwrap().is_empty(), "round {round}");
        }
        let events = parser.push(b"\n").unwrap();
        assert_eq!(events.len(), 1, "round {round}");
    }
}

#[test]
fn a_block_without_data_does_not_carry_a_total_into_the_next_event() {
    let mut parser = SseParser::new();
    for _ in 0..5 {
        assert!(parser.push(b"event: ping\n\n").unwrap().is_empty());
    }
    assert!(parser.push(&data_line_of(FULL_LINE_VALUE)).unwrap().is_empty());
}

#[test]
fn is_mid_event_reflects_pending_state() {
    let mut parser = SseParser::new();
    assert!(!parser.is_mid_event());
    parser.push(b"data: a").unwrap();
    assert!(parser.is_mid_event());
    parser.push(b"\n").unwrap();
    assert!(parser.is_mid_event());
    parser.push(b"\n").unwrap();
    assert!(!parser.is_mid_event());
    parser.push(b"event: x\n").unwrap();
    assert!(parser.is_mid_event());
    parser.push(b"\n").unwrap();
    assert!(!parser.is_mid_event());
    parser.push(b": comment\n").unwrap();
    assert!(!parser.is_mid_event());
    parser.push(b"id: 4\nretry: 5\n").unwrap();
    assert!(!parser.is_mid_event());
}

#[test]
fn a_leading_byte_order_mark_does_not_hide_the_first_event() {
    let stream = format!("\u{feff}{STREAM_LF}");
    assert_eq!(parse_all(stream.as_bytes()), expected_stream());
    assert_eq!(parse_in_pieces(stream.as_bytes(), 1), expected_stream());
}

#[test]
fn only_a_byte_order_mark_at_the_stream_start_is_removed() {
    let mut parser = SseParser::new();
    assert_eq!(parser.push(b"data: a\n\n").unwrap(), vec![event(None, "a")]);
    assert!(parser.push("\u{feff}data: b\n\n".as_bytes()).unwrap().is_empty());
}
