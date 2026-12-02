use crate::{ErrorKind, ProviderError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

const MAX_LINE_BYTES: usize = 1024 * 1024;
const MAX_EVENT_DATA_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct SseParser {
    line: Vec<u8>,
    skip_next_lf: bool,
    event: Option<String>,
    pending_data: Option<String>,
    past_first_line: bool,
}

fn protocol_error(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_mid_event(&self) -> bool {
        !self.line.is_empty() || self.pending_data.is_some() || self.event.is_some()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError> {
        let mut events = Vec::new();
        for &byte in bytes {
            if std::mem::take(&mut self.skip_next_lf) && byte == b'\n' {
                continue;
            }
            if byte == b'\n' || byte == b'\r' {
                self.skip_next_lf = byte == b'\r';
                let line = std::mem::take(&mut self.line);
                events.extend(self.finish_line(&line)?);
            } else if self.line.len() >= MAX_LINE_BYTES {
                self.line.clear();
                return Err(protocol_error("an event stream line exceeded 1 MiB"));
            } else {
                self.line.push(byte);
            }
        }
        Ok(events)
    }

    fn finish_line(&mut self, line: &[u8]) -> Result<Option<SseEvent>, ProviderError> {
        let line = std::str::from_utf8(line).map_err(|_| protocol_error("an event stream line was not valid UTF-8"))?;
        let line = if std::mem::replace(&mut self.past_first_line, true) {
            line
        } else {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        };
        if line.is_empty() {
            let event = self.event.take();
            return Ok(self.pending_data.take().map(|data| SseEvent { event, data }));
        }
        if line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => {
                let data = match self.pending_data.as_mut() {
                    Some(data) => {
                        data.push('\n');
                        data
                    }
                    None => self.pending_data.insert(String::new()),
                };
                data.push_str(value);
                if data.len() > MAX_EVENT_DATA_BYTES {
                    self.event = None;
                    self.pending_data = None;
                    return Err(protocol_error("an event stream event was too large"));
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
