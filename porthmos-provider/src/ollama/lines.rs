use crate::http::Framing;
use crate::{ErrorKind, ProviderError, SseEvent};

const MAX_LINE_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct LineParser {
    line: Vec<u8>,
}

fn protocol(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

impl Framing for LineParser {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError> {
        let mut events = Vec::new();
        for &byte in bytes {
            if byte == b'\n' {
                let line = std::mem::take(&mut self.line);
                let line = std::str::from_utf8(&line).map_err(|_| protocol("a response line was not valid UTF-8"))?;
                if !line.trim().is_empty() {
                    events.push(SseEvent { event: None, data: line.to_string() });
                }
            } else if self.line.len() >= MAX_LINE_BYTES {
                self.line.clear();
                return Err(protocol("a response line exceeded 1 MiB"));
            } else {
                self.line.push(byte);
            }
        }
        Ok(events)
    }

    fn is_mid_event(&self) -> bool {
        !self.line.is_empty()
    }
}
