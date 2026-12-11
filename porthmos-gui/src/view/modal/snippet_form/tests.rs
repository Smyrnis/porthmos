use super::{accept_title, title};
use crate::snippet_form::SnippetDraft;

#[test]
fn a_new_draft_says_create_and_an_edited_one_says_save() {
    let fresh = SnippetDraft::default();
    let edited = SnippetDraft { original: Some("disk".to_string()), ..SnippetDraft::default() };

    assert_eq!((title(&fresh).as_str(), accept_title(&fresh).as_str()), ("New snippet", "Create"));
    assert_eq!((title(&edited).as_str(), accept_title(&edited).as_str()), ("Edit snippet", "Save"));
}
