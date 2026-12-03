use porthmos_provider::ProviderKind;
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

use super::{Body, Cards, Question};
use crate::engine::CardText;

fn push(cards: &mut Cards, id: u64) -> (bool, Receiver<bool>) {
    let (reply, answer) = oneshot::channel();
    let question = Question {
        connection: "web-1".to_string(),
        tool: format!("tool{id}"),
        body: Body::Run { command: CardText::new("uptime") },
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

    assert!(!cards.answer(2, true));
    assert!(!cards.answer(9, true));
    assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
    assert!(cards.answer(1, false));
    assert!(!cards.answer(1, true));

    assert_eq!(first.try_recv(), Ok(false));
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
    assert!(!cards.answer(1, true) && !cards.answer(2, true));
    assert_eq!(first.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(late.try_recv(), Err(TryRecvError::Closed));
}
