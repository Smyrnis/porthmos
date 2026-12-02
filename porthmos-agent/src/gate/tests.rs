use super::*;
use crate::CancelHandle;

#[tokio::test]
async fn auto_release_releases() {
    let (_handle, token) = CancelHandle::new();
    let request = ReviewRequest { tool: "read_file", text: "contents", truncated: false };
    assert_eq!(AutoRelease.review(request, token).await, GateDecision::Release);
}
