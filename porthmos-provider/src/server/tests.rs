use std::time::Duration;

use tokio::time::Instant;

use super::*;
use crate::Address;

#[test]
fn a_lookup_never_waits_as_long_as_a_turn() {
    let endpoint =
        Endpoint { address: Address::parse("http://localhost:1").unwrap(), runs_here: false, context_window: 1 };
    let waits = |hard| {
        let timeouts = Timeouts { hard, ..Timeouts::default() };
        let deadline = Server::new(endpoint.clone(), None, timeouts).unwrap().deadline();
        deadline.saturating_duration_since(Instant::now())
    };

    let long = waits(Duration::from_secs(600));
    assert!(long <= Duration::from_secs(30) && long > Duration::from_secs(29), "{long:?}");
    assert!(waits(Duration::from_secs(5)) <= Duration::from_secs(5));
}
