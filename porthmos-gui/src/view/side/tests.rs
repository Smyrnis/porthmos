use super::*;

#[test]
fn an_empty_side_panel_says_so_without_naming_a_button_it_does_not_have() {
    assert_eq!(empty_text(0), Some("No saved connections yet".to_string()));
    assert_eq!(empty_text(3), None);
}
