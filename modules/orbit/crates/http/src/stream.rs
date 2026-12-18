//! Incremental SSE framing per WHATWG HTML, "Interpreting an event stream".
//! The same line splitter handles Ollama's newline-delimited JSON.
use std::collections::VecDeque;
use std::mem;

use reqwest::Response;
use serde_json::{Value, json};

use crate::{LIMIT, Result, network_error};

#[derive(Default)]
pub(super) struct Event {
    pub name: String,
    pub data: String,
    pub id: String,
}

impl Event {
    pub fn emit(&self, emit: &mut dyn FnMut(Value)) {
        emit(json!({"kind":"message","body":self.data,"event":self.name,"eventId":self.id}));
    }
}

#[derive(Default)]
pub(super) struct Reader {
    pub bytes: usize,
    ndjson: bool,
    line: Vec<u8>,
    after_cr: bool,
    started: bool,
    current: Event,
    ready: VecDeque<Event>,
    count: usize,
}

impl Reader {
    pub fn new(ndjson: bool) -> Self {
        Self {
            ndjson,
            ..Self::default()
        }
    }

    pub async fn next(&mut self, response: &mut Response) -> Result<Option<Event>> {
        while self.ready.is_empty() {
            if let Some(chunk) = response.chunk().await.map_err(network_error)? {
                self.push(&chunk)?;
            } else {
                // In SSE only a blank line terminates an event.
                if self.ndjson && !self.line.is_empty() {
                    self.end_line()?;
                }
                break;
            }
        }
        Ok(self.ready.pop_front())
    }

    fn push(&mut self, chunk: &[u8]) -> Result<()> {
        self.bytes += chunk.len();
        if self.bytes > LIMIT {
            return Err("Event stream exceeds 512 KiB".into());
        }
        for &byte in chunk {
            match byte {
                b'\n' if self.after_cr => {}
                b'\r' | b'\n' => self.end_line()?,
                _ => self.line.push(byte),
            }
            self.after_cr = byte == b'\r';
        }
        Ok(())
    }

    fn end_line(&mut self) -> Result<()> {
        let line = std::str::from_utf8(&self.line).map_err(|_| "Invalid UTF-8 event stream")?;
        let line = if mem::replace(&mut self.started, true) {
            line
        } else {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        };
        let event = &mut self.current;
        if self.ndjson && !line.trim().is_empty() {
            event.data.push_str(line);
            event.data.push('\n');
        }
        if self.ndjson || line.is_empty() {
            let name = mem::take(&mut event.name);
            if !event.data.is_empty() {
                self.count += 1;
                if self.count > 2048 {
                    return Err("Too many stream events".into());
                }
                event.data.pop();
                self.ready.push_back(Event {
                    name: if name.is_empty() {
                        "message".into()
                    } else {
                        name
                    },
                    data: mem::take(&mut event.data),
                    id: event.id.clone(),
                });
            }
        } else {
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "data" => {
                    event.data.push_str(value);
                    event.data.push('\n');
                }
                "event" => event.name = value.to_owned(),
                "id" if !value.contains('\0') => {
                    if value.len() > 1024 {
                        return Err("Oversized event ID".into());
                    }
                    event.id = value.to_owned();
                }
                _ => {}
            }
        }
        self.line.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_bom_utf8_crlf_and_persistent_ids() {
        let mut reader = Reader::new(false);
        let text = "\u{feff}id: 42\r\n: comment\revent: status\ndata: Я\r\ndata:  2\r\n\r\nid: a\0b\ndata:\n\ndata: incomplete\n";
        for byte in text.as_bytes() {
            reader.push(&[*byte]).unwrap();
        }
        let first = reader.ready.pop_front().unwrap();
        assert_eq!(
            (first.name.as_str(), first.data.as_str()),
            ("status", "Я\n 2")
        );
        let second = reader.ready.pop_front().unwrap();
        assert_eq!(second.id, "42");
        assert_eq!(second.data, "");
        assert_eq!(second.name, "message");
        assert!(reader.ready.is_empty());
    }
}
