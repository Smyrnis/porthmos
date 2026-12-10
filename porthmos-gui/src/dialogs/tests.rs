use porthmos_core::Question;

use super::{Dialog, Typed};

fn trust_host() -> Question {
    Question::TrustHostKey {
        name: "alpha".to_string(),
        host: "alpha.example".to_string(),
        port: 22,
        key_type: "ssh-ed25519".to_string(),
        fingerprint: "SHA256:abc".to_string(),
    }
}

#[test]
fn a_password_question_becomes_a_password_dialog_for_that_request() {
    let dialog = Dialog::from_question(
        7,
        Question::Password { username: "me".to_string(), name: "alpha".to_string(), secret: "Password", retry: false },
        None,
    );

    assert_eq!(dialog.request_id(), 7);
    match dialog {
        Dialog::Password { prompt, text, .. } => {
            assert!(prompt.contains("me") && prompt.contains("alpha"), "{prompt}");
            assert_eq!(text.as_str(), "");
        }
        other => panic!("expected a password dialog, got {other:?}"),
    }
}

#[test]
fn a_host_key_question_shows_the_host_and_the_fingerprint() {
    match Dialog::from_question(1, trust_host(), None) {
        Dialog::Confirm { title, body, fingerprint, .. } => {
            assert!(title.contains("alpha"), "{title}");
            assert!(body.contains("alpha.example:22"), "{body}");
            assert_eq!(fingerprint, "ssh-ed25519\nSHA256:abc");
        }
        other => panic!("expected a confirmation, got {other:?}"),
    }
}

#[test]
fn a_certificate_question_shows_the_subject_and_the_expiry() {
    let question = Question::TrustCertificate {
        name: "dav".to_string(),
        host: "dav.example".to_string(),
        port: 443,
        fingerprint: "AA:BB".to_string(),
        subject: "CN=dav.example".to_string(),
        expires: "2030-01-01".to_string(),
    };

    match Dialog::from_question(2, question, None) {
        Dialog::Confirm { body, fingerprint, .. } => {
            assert!(body.contains("CN=dav.example") && body.contains("2030-01-01"), "{body}");
            assert_eq!(fingerprint, "AA:BB");
        }
        other => panic!("expected a confirmation, got {other:?}"),
    }
}

#[test]
fn typed_secrets_never_appear_in_debug_output() {
    let typed = Typed::new("hunter2".to_string());
    let dialog = Dialog::Password {
        request_id: 1,
        title: "Password".to_string(),
        prompt: "p".to_string(),
        text: typed.clone(),
        save: None,
    };

    assert!(!format!("{typed:?}").contains("hunter2"));
    assert!(!format!("{dialog:?}").contains("hunter2"));
}

#[test]
fn a_secret_that_is_not_a_password_is_named_in_the_dialog() {
    let question = Question::Password {
        username: "AK".to_string(),
        name: "s3".to_string(),
        secret: "Secret access key",
        retry: false,
    };

    match Dialog::from_question(3, question, None) {
        Dialog::Password { title, prompt, .. } => {
            assert_eq!(title, "Secret access key");
            assert_eq!(prompt, "Secret access key for AK on s3");
        }
        other => panic!("expected a password dialog, got {other:?}"),
    }
}

#[test]
fn an_ordinary_password_keeps_the_password_wording() {
    match Dialog::from_question(3, password_question(), None) {
        Dialog::Password { title, prompt, .. } => {
            assert_eq!(title, "Password");
            assert_eq!(prompt, "Password for me on alpha");
        }
        other => panic!("expected a password dialog, got {other:?}"),
    }
}

fn password_question() -> Question {
    Question::Password { username: "me".to_string(), name: "alpha".to_string(), secret: "Password", retry: false }
}

#[test]
fn a_password_dialog_carries_the_save_choice_it_was_given() {
    match Dialog::from_question(1, password_question(), Some(true)) {
        Dialog::Password { save, .. } => assert_eq!(save, Some(true)),
        other => panic!("{other:?}"),
    }
    match Dialog::from_question(1, password_question(), None) {
        Dialog::Password { save, .. } => assert_eq!(save, None),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_trust_dialog_has_no_save_choice() {
    assert!(matches!(Dialog::from_question(1, trust_host(), Some(true)), Dialog::Confirm { .. }));
}

#[test]
fn the_password_dialog_debug_never_prints_the_typed_text() {
    let mut dialog = Dialog::from_question(1, password_question(), Some(false));
    if let Dialog::Password { text, .. } = &mut dialog {
        *text = Typed::new("hunter2-marker".to_string());
    }

    assert!(!format!("{dialog:?}").contains("hunter2-marker"));
}

#[test]
fn a_trust_dialog_is_risky_exactly_when_core_says_the_question_is() {
    let certificate = Question::TrustCertificate {
        name: "alpha".to_string(),
        host: "alpha.example".to_string(),
        port: 443,
        fingerprint: "AA:BB".to_string(),
        subject: "alpha.example".to_string(),
        expires: "2030-01-01".to_string(),
    };

    for question in [trust_host(), certificate] {
        let risky = question.is_risky_to_confirm();
        match Dialog::from_question(1, question, None) {
            Dialog::Confirm { risky: dialog_risky, .. } => assert_eq!((risky, dialog_risky), (true, true)),
            other => panic!("expected a confirmation, got {other:?}"),
        }
    }
}

#[test]
fn asking_again_says_the_last_password_was_not_accepted() {
    let prompt = |retry| {
        let question =
            Question::Password { username: "me".to_string(), name: "alpha".to_string(), secret: "Password", retry };
        match Dialog::from_question(1, question, None) {
            Dialog::Password { prompt, .. } => prompt,
            other => panic!("{other:?}"),
        }
    };
    let rejected = porthmos_core::i18n::text("gui.password.rejected");

    assert!(!prompt(false).contains(&rejected));
    assert_eq!(prompt(true), format!("{rejected}\n{}", prompt(false)));
}
