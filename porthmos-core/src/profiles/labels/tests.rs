use super::*;

#[test]
fn a_group_is_trimmed_per_segment_and_empty_segments_are_dropped() {
    assert_eq!(normalize_group(" Clients / Acme/ "), Some("Clients/Acme".to_string()));
    assert_eq!(normalize_group("a//b"), Some("a/b".to_string()));
}

#[test]
fn a_group_of_only_slashes_or_spaces_is_none() {
    assert_eq!(normalize_group(" / "), None);
    assert_eq!(normalize_group(""), None);
}

#[test]
fn tags_are_trimmed_unhashed_and_deduplicated_by_case_keeping_order() {
    assert_eq!(normalize_tags([" prod", "#db", "", "Prod", "web "]), vec!["prod", "db", "web"]);
}

#[test]
fn parse_tags_splits_on_commas() {
    assert_eq!(parse_tags("prod, db,,#web"), vec!["prod", "db", "web"]);
}

#[test]
fn labels_are_empty_without_group_and_tags() {
    assert!(Labels::default().is_empty());
    assert!(
        !Labels {
            environment: None,
            local_model_only: false,
            group: Some("a".into()),
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        }
        .is_empty()
    );
}

#[test]
fn labels_with_only_a_marker_are_not_empty() {
    assert!(
        !Labels {
            environment: None,
            local_model_only: false,
            group: None,
            tags: Vec::new(),
            in_keyring: vec!["password".into()],
            color: None,
            policy: Default::default(),
        }
        .is_empty()
    );
}

#[test]
fn label_markers_are_omitted_when_empty() {
    let written = toml::to_string(&Labels {
        environment: None,
        local_model_only: false,
        group: Some("A".into()),
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    })
    .unwrap();
    assert!(!written.contains("in_keyring"), "{written}");
}

#[test]
fn labels_with_only_the_flag_are_not_empty() {
    assert!(!Labels { local_model_only: true, ..Labels::default() }.is_empty());
}

#[test]
fn the_flag_is_omitted_when_false_and_written_when_true() {
    let off = toml::to_string(&Labels { group: Some("A".into()), ..Labels::default() }).unwrap();
    assert!(!off.contains("local_model_only"), "{off}");
    let on = toml::to_string(&Labels { local_model_only: true, ..Labels::default() }).unwrap();
    assert!(on.contains("local_model_only = true"), "{on}");
    assert!(toml::from_str::<Labels>(&on).unwrap().local_model_only);
}

#[test]
fn a_non_bool_value_reads_as_true() {
    for written in ["\"no\"", "0", "[]", "{ a = 1 }"] {
        let back: Labels = toml::from_str(&format!("local_model_only = {written}\n")).unwrap();
        assert!(back.local_model_only, "{written}");
    }
    assert!(!toml::from_str::<Labels>("local_model_only = false\n").unwrap().local_model_only);
    assert!(!toml::from_str::<Labels>("group = \"A\"\n").unwrap().local_model_only);
}

#[test]
fn a_colour_alone_is_a_label_worth_keeping_and_is_read_leniently() {
    let labels = Labels { color: Some("blue".to_string()), ..Labels::default() };

    assert!(!labels.is_empty());
    assert_eq!(crate::profiles::ServerColor::parse(" Blue "), Some(crate::profiles::ServerColor::Blue));
    assert_eq!(crate::profiles::ServerColor::parse("chartreuse"), None);
    assert_eq!(toml::from_str::<Labels>("color = 5").unwrap().color, None);
}
