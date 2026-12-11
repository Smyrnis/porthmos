use std::time::Duration;

use tokio::time::timeout;

use super::*;

const SHORT: Duration = Duration::from_millis(100);

#[tokio::test]
async fn cancel_token_wakes_all_clones() {
    let (handle, token) = CancelHandle::new();
    let (started, mut parked) = tokio::sync::mpsc::unbounded_channel();
    let waiters: Vec<_> = (0..3)
        .map(|_| {
            let mut clone = token.clone();
            let started = started.clone();
            tokio::spawn(async move {
                let _ = started.send(());
                clone.cancelled().await
            })
        })
        .collect();
    for _ in 0..3 {
        parked.recv().await.unwrap();
    }
    tokio::task::yield_now().await;
    assert!(waiters.iter().all(|waiter| !waiter.is_finished()));
    assert!(!token.is_cancelled());
    handle.cancel();
    for waiter in waiters {
        timeout(Duration::from_secs(2), waiter).await.unwrap().unwrap();
    }
    assert!(token.is_cancelled());
}

#[tokio::test]
async fn cancel_before_waiting_returns_immediately() {
    let (handle, mut token) = CancelHandle::new();
    handle.cancel();
    drop(handle);
    timeout(SHORT, token.cancelled()).await.unwrap();
    assert!(token.is_cancelled());
}

#[tokio::test]
async fn a_dropped_handle_does_not_cancel() {
    let (handle, mut token) = CancelHandle::new();
    drop(handle);
    assert!(!token.is_cancelled());
    assert!(timeout(SHORT, token.cancelled()).await.is_err());
    assert!(!token.is_cancelled());
}

#[tokio::test]
async fn a_timed_out_wait_can_be_repeated_and_still_sees_the_cancel() {
    let (handle, mut token) = CancelHandle::new();
    assert!(timeout(Duration::from_millis(20), token.cancelled()).await.is_err());
    handle.cancel();
    timeout(SHORT, token.cancelled()).await.unwrap();
}
