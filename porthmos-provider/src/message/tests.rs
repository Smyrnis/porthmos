use super::*;

#[test]
fn user_text_is_one_user_text_block() {
    assert_eq!(
        Message::user_text("hello there"),
        Message { role: Role::User, content: vec![Block::Text("hello there".to_string())] }
    );
}
