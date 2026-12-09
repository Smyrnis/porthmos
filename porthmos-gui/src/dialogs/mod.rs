use porthmos_core::i18n;
use porthmos_core::{Question, RequestId};

#[derive(Clone, Default)]
pub struct Typed(String);

impl Typed {
    pub fn new(text: String) -> Typed {
        Typed(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Typed(<redacted>)")
    }
}

#[derive(Debug, Clone)]
pub enum Dialog {
    Confirm { request_id: RequestId, title: String, body: String, fingerprint: String, risky: bool },
    Password { request_id: RequestId, title: String, prompt: String, text: Typed, save: Option<bool> },
}

impl Dialog {
    pub fn from_question(request_id: RequestId, question: Question, save: Option<bool>) -> Dialog {
        let risky = question.is_risky_to_confirm();
        match question {
            Question::Password { username, name, secret, retry } => Dialog::Password {
                request_id,
                title: secret.to_string(),
                prompt: asking_again(format!("{secret} for {username} on {name}"), retry),
                text: Typed::default(),
                save,
            },
            Question::TrustHostKey { name, host, port, key_type, fingerprint } => Dialog::Confirm {
                request_id,
                risky,
                title: i18n::text_with("gui.trust.title", &[("name", &name)]),
                body: i18n::text_with("gui.trust.host", &[("host", &host), ("port", &port.to_string())]),
                fingerprint: format!("{key_type}\n{fingerprint}"),
            },
            Question::TrustCertificate { name, host, port, fingerprint, subject, expires } => Dialog::Confirm {
                request_id,
                risky,
                title: i18n::text_with("gui.trust.title", &[("name", &name)]),
                body: i18n::text_with(
                    "gui.trust.certificate",
                    &[("host", &host), ("port", &port.to_string()), ("subject", &subject), ("expires", &expires)],
                ),
                fingerprint,
            },
        }
    }

    pub fn request_id(&self) -> RequestId {
        match self {
            Dialog::Confirm { request_id, .. } | Dialog::Password { request_id, .. } => *request_id,
        }
    }
}

pub fn asking_again(prompt: String, retry: bool) -> String {
    if retry { format!("{}\n{prompt}", i18n::text("gui.password.rejected")) } else { prompt }
}

#[cfg(test)]
mod tests;
