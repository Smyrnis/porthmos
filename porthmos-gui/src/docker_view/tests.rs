use porthmos_core::{Privilege, Resource, ResourceKind, ResourceList, ResourceRef, ResourceVerb};

use super::*;

fn resource(name: &str, used_by: &[&str]) -> Resource {
    Resource {
        reference: ResourceRef::new(name).unwrap(),
        name: name.to_string(),
        columns: vec!["local".to_string()],
        used_by: used_by.iter().map(|user| user.to_string()).collect(),
    }
}

fn volumes(rows: Vec<Resource>) -> Result<Box<ResourceList>, String> {
    Ok(Box::new(ResourceList { kind: ResourceKind::Volumes, rows, privilege: Privilege::Direct }))
}

fn pane() -> DockerPane {
    let mut pane = DockerPane::default();
    pane.choose(Some(ResourceKind::Volumes));
    pane.begin(1);
    pane.apply(1, ResourceKind::Volumes, volumes(vec![resource("free", &[]), resource("busy", &["db"])]));
    pane
}

#[test]
fn lists_for_another_server_or_kind_are_ignored() {
    let mut pane = pane();

    pane.apply(2, ResourceKind::Volumes, Err("other".into()));
    pane.apply(1, ResourceKind::Images, Err("other".into()));

    assert!(matches!(pane.list(), Some(Ok(_))));
}

#[test]
fn removing_is_blocked_without_a_choice_and_while_in_use() {
    let mut pane = pane();
    assert!(pane.blocked(ResourceVerb::Remove).is_some());

    pane.select(ResourceRef::new("busy").unwrap());
    assert!(pane.blocked(ResourceVerb::Remove).is_some());

    pane.select(ResourceRef::new("free").unwrap());
    assert_eq!(pane.blocked(ResourceVerb::Remove), None);
}

#[test]
fn a_selection_that_disappears_is_dropped() {
    let mut pane = pane();
    pane.select(ResourceRef::new("free").unwrap());

    let again = pane.apply(1, ResourceKind::Volumes, volumes(vec![resource("busy", &["db"])]));

    assert_eq!(again, None);
    assert!(pane.selected.is_none());
}

#[test]
fn every_row_has_a_cell_for_every_heading() {
    for kind in [ResourceKind::Images, ResourceKind::Volumes, ResourceKind::Networks, ResourceKind::Projects] {
        assert_eq!(cells(kind, &resource("x", &["c"])).len(), headings(kind).len());
    }
}
