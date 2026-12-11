use porthmos_broker::ConsentAnswer;
use porthmos_provider::ProviderKind;
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

use super::{Body, Cards, Question};
use crate::engine::{CardAnswer, CardText};

fn push(cards: &mut Cards, id: u64) -> (bool, Receiver<ConsentAnswer>) {
    let (reply, answer) = oneshot::channel();
    let question = Question {
        connection: "web-1".to_string(),
        tool: format!("tool{id}"),
        production: false,
        body: Body::Run {
            command: CardText::new("uptime"),
            caution: None,
            rememberable: id == 2,
            privilege: crate::RunsAs::Unknown,
            verify: None,
            undo: None,
        },
    };
    (cards.push(id, question, reply), answer)
}

fn head(cards: &Cards) -> Option<u64> {
    cards.head(ProviderKind::Anthropic.into()).map(|card| card.id)
}

#[test]
fn only_the_front_card_can_be_answered_and_only_once() {
    let mut cards = Cards::default();
    let (_, mut first) = push(&mut cards, 1);
    let (_, mut second) = push(&mut cards, 2);

    assert_eq!(cards.answer(2, CardAnswer::Allow), None);
    assert_eq!(cards.answer(9, CardAnswer::Allow), None);
    assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(cards.answer(1, CardAnswer::Remember), None);
    assert_eq!(cards.answer(1, CardAnswer::Decline), Some(None));
    assert_eq!(cards.answer(1, CardAnswer::Allow), None);

    assert_eq!(first.try_recv(), Ok(ConsentAnswer::Declined));
    assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
    assert_eq!((head(&cards), cards.len()), (Some(2), 1));
}

#[test]
fn discarding_answers_nothing_and_takes_no_more_questions() {
    let mut cards = Cards::default();
    let (_, mut first) = push(&mut cards, 1);

    cards.discard();
    let (taken, mut late) = push(&mut cards, 2);

    assert!(!taken);
    assert!(cards.is_empty() && head(&cards).is_none());
    assert_eq!((cards.answer(1, CardAnswer::Allow), cards.answer(2, CardAnswer::Allow)), (None, None));
    assert_eq!(first.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(late.try_recv(), Err(TryRecvError::Closed));
}

#[test]
fn remembering_a_read_remembers_all_reads_and_approves_it_once() {
    let mut cards = Cards::default();
    let (_, mut answer) = push(&mut cards, 2);

    let remembered = cards.answer(2, CardAnswer::Remember).expect("accepted").expect("a key");

    assert_eq!(remembered.as_str(), super::READS_KEY);
    assert_eq!(answer.try_recv(), Ok(ConsentAnswer::Approved));
}

#[test]
fn remembering_a_command_that_changes_something_remembers_that_command_only() {
    let mut cards = Cards::default();
    let (reply, mut answer) = oneshot::channel();
    let question = Question {
        connection: "web-1".to_string(),
        tool: "run_command".to_string(),
        production: false,
        body: Body::Run {
            command: CardText::new("make"),
            caution: None,
            rememberable: true,
            privilege: crate::RunsAs::Unknown,
            verify: None,
            undo: None,
        },
    };
    cards.push(5, question, reply);

    let remembered = cards.answer(5, CardAnswer::Remember).expect("accepted").expect("a command");

    assert_eq!(remembered.as_str(), "make");
    assert_eq!(answer.try_recv(), Ok(ConsentAnswer::Approved));
}

#[test]
fn allowing_reads_answers_the_reads_already_waiting_and_keeps_the_rest() {
    let mut cards = Cards::default();
    let (_, mut first) = push(&mut cards, 2);
    let (_, mut second) = push(&mut cards, 2);
    let (_, mut other) = push(&mut cards, 3);

    cards.answer_remembered(&std::collections::HashSet::from([super::READS_KEY.to_string()]));

    assert_eq!(first.try_recv(), Ok(ConsentAnswer::Remembered));
    assert_eq!(second.try_recv(), Ok(ConsentAnswer::Remembered));
    assert_eq!(other.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(cards.len(), 1);
}
