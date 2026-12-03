use porthmos_core::{ModelInfo, ProviderKind};

use super::{
    ChatGptState, KeyState, ModelChoice, chatgpt_state_text, chosen_choice, key_state_text, model_choices,
    model_placeholder, provider_choice_label, provider_row_text, provider_state_text,
};

#[test]
fn each_provider_row_shows_its_name_state_and_whether_it_is_in_use() {
    let claude = ProviderKind::Anthropic;
    let ready = provider_state_text(claude, KeyState::Saved, &ChatGptState::Checking);
    assert_eq!(ready, "Key saved");
    assert_eq!(provider_row_text(claude, &ready, true), "Claude (Anthropic API) \u{b7} Key saved \u{b7} In use");
    assert_eq!(provider_row_text(claude, &ready, false), "Claude (Anthropic API) \u{b7} Key saved");
    let missing = provider_state_text(ProviderKind::OpenAi, KeyState::Missing, &ChatGptState::Checking);
    assert_eq!(missing, "No key");
    let signed_out = provider_state_text(ProviderKind::ChatGpt, KeyState::Missing, &ChatGptState::SignedOut);
    assert_eq!(signed_out, "Not signed in");
    let failed = ChatGptState::Failed("a very long reason".to_string());
    assert_eq!(provider_state_text(ProviderKind::ChatGpt, KeyState::Missing, &failed), "Not signed in");
}

#[test]
fn choices_use_the_display_name_and_clean_what_a_server_sent() {
    let models = [
        ModelInfo { id: "claude-x".to_string(), display_name: Some("Claude X".to_string()), ..ModelInfo::default() },
        ModelInfo { id: "plain\u{202e}id".to_string(), ..ModelInfo::default() },
    ];

    let choices = model_choices(&models);

    assert_eq!(choices[0], ModelChoice { id: "claude-x".to_string(), label: "Claude X".to_string() });
    assert_eq!(choices[1].id, "plain\u{202e}id");
    assert!(!choices[1].to_string().contains('\u{202e}'), "{}", choices[1]);
}

#[test]
fn every_key_state_and_model_placeholder_has_its_own_words() {
    let words = [KeyState::Checking, KeyState::Missing, KeyState::Saved, KeyState::SessionOnly].map(key_state_text);
    let mut unique = words.to_vec();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), words.len(), "{words:?}");
    assert_eq!(model_placeholder(ProviderKind::Anthropic), porthmos_core::default_agent_model(ProviderKind::Anthropic));
    assert_eq!(model_placeholder(ProviderKind::OpenAi), "A model name is required");
    assert_eq!(provider_choice_label(ProviderKind::Anthropic), "Claude (Anthropic API)");
    assert_eq!(provider_choice_label(ProviderKind::OpenAi), "OpenAI (API)");
    assert_eq!(provider_choice_label(ProviderKind::ChatGpt), "OpenAI (ChatGPT account)");
    assert_eq!(model_placeholder(ProviderKind::ChatGpt), "auto");
    let states = [
        ChatGptState::Checking,
        ChatGptState::SignedOut,
        ChatGptState::Waiting,
        ChatGptState::SignedIn,
        ChatGptState::SignedInSessionOnly,
        ChatGptState::Failed("refused".to_string()),
    ];
    let mut words: Vec<String> = states.iter().map(chatgpt_state_text).collect();
    words.sort();
    words.dedup();
    assert_eq!(words.len(), states.len(), "{words:?}");
}

#[test]
fn the_model_in_use_is_marked_even_when_it_is_the_default() {
    let models = [ModelInfo { id: "claude-sonnet-5-5".to_string(), ..ModelInfo::default() }];
    let choices = model_choices(&models);

    assert_eq!(chosen_choice(&choices, true, "claude-sonnet-5-5"), Some(choices[0].clone()));
    assert_eq!(chosen_choice(&choices, false, "claude-sonnet-5-5"), None);
    assert_eq!(chosen_choice(&choices, true, "other"), None);
}
