use std::collections::VecDeque;
use std::pin::Pin;

use futures_util::{Stream, StreamExt};

use crate::{ErrorKind, ProviderError, SseEvent, TurnEvent};

pub(crate) trait EventMapper: Send {
    const ENDED_EARLY: &'static str;

    fn map(&mut self, event: &SseEvent) -> Result<Vec<TurnEvent>, ProviderError>;

    fn stopped(&self) -> bool;
}

struct Mapping<S, M> {
    sse: Pin<Box<S>>,
    mapper: M,
    pending: VecDeque<Result<TurnEvent, ProviderError>>,
    finished: bool,
}

async fn next_turn_event<S, M>(mut state: Mapping<S, M>) -> Option<(Result<TurnEvent, ProviderError>, Mapping<S, M>)>
where
    S: Stream<Item = Result<SseEvent, ProviderError>>,
    M: EventMapper,
{
    loop {
        if let Some(item) = state.pending.pop_front() {
            return Some((item, state));
        }
        if state.finished {
            return None;
        }
        match state.sse.next().await {
            Some(Ok(event)) => match state.mapper.map(&event) {
                Ok(mapped) => {
                    state.pending.extend(mapped.into_iter().map(Ok));
                    state.finished = state.mapper.stopped();
                }
                Err(error) => {
                    state.pending.push_back(Err(error));
                    state.finished = true;
                }
            },
            Some(Err(error)) => {
                state.pending.push_back(Err(error));
                state.finished = true;
            }
            None => {
                state.pending.push_back(Err(ProviderError::new(ErrorKind::Protocol, None, M::ENDED_EARLY)));
                state.finished = true;
            }
        }
    }
}

pub(crate) fn turn_events<S, M>(sse: S, mapper: M) -> impl Stream<Item = Result<TurnEvent, ProviderError>> + Send
where
    S: Stream<Item = Result<SseEvent, ProviderError>> + Send,
    M: EventMapper,
{
    let state = Mapping { sse: Box::pin(sse), mapper, pending: VecDeque::new(), finished: false };
    futures_util::stream::unfold(state, next_turn_event)
}
