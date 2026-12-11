use super::label;

#[test]
fn plain_provider_model_and_tool_names_pass_through() {
    for name in ["anthropic", "claude-sonnet-5-5", "llama3.1:8b", "org/model", "read_file"] {
        assert_eq!(label(name), name);
    }
}

#[test]
fn names_with_control_space_invisible_or_overlong_text_are_hidden() {
    let overlong = "m".repeat(65);
    for name in ["", "two words", "line\nbreak", "tab\tname", "zero\u{200b}width", "δοκιμή", overlong.as_str()] {
        assert_eq!(label(name), "(hidden)", "{name:?}");
    }
}

#[test]
fn a_name_that_looks_like_a_secret_is_hidden() {
    let key = ["gh", "p_", "Qx7Lm2Np9Rt4Vw8Yz1Bc5Df3Gh6Jk0aBcDeF"].concat();
    assert_eq!(label(&key), "(hidden)");
}
