use super::*;

#[test]
fn the_prune_dialog_names_what_it_removes_without_an_ellipsis() {
    for kind in [ResourceKind::Images, ResourceKind::Volumes, ResourceKind::Networks] {
        let title = prune_title(kind);
        assert!(title.starts_with("Remove unused ") && !title.ends_with('\u{2026}'), "{title}");
    }
}
