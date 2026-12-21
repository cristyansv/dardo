//! JSON objects out of a server-sent event stream.

use serde_json::Value;

/// Feed it the stream's bytes; it gives back each event's JSON object.
///
/// Some compatible servers leave out the blank line between complete objects
/// and some split one object over several `data:` lines. Both are read.
#[derive(Debug, Default)]
pub struct EventParser {
    /// The start of a line whose end has not arrived.
    partial: Vec<u8>,
    /// The first lines of an object that goes on.
    open: Vec<String>,
    after_cr: bool,
    saw_data: bool,
    done: bool,
}

impl EventParser {
    /// `data: [DONE]` arrived: nothing after it counts.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Whether the stream had any data line. A reply without one is not an
    /// event stream.
    pub fn saw_data(&self) -> bool {
        self.saw_data
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Value> {
        let mut out = vec![];
        for &b in bytes {
            let ends = matches!(b, b'\n' | b'\r');
            if ends && !(b == b'\n' && self.after_cr) {
                let line = std::mem::take(&mut self.partial);
                self.line(&String::from_utf8_lossy(&line), &mut out);
            } else if !ends {
                self.partial.push(b);
            }
            self.after_cr = b == b'\r';
        }
        out
    }

    /// The stream ended, maybe without the last blank line.
    pub fn finish(&mut self) -> Vec<Value> {
        let mut out = self.push(b"\n");
        self.line("", &mut out);
        out
    }

    fn line(&mut self, line: &str, out: &mut Vec<Value>) {
        if self.done {
            return;
        }
        if line.is_empty() {
            let whole = std::mem::take(&mut self.open).join("\n");
            out.extend(serde_json::from_str(&whole).ok().filter(Value::is_object));
            return;
        }
        let Some(data) = line.strip_prefix("data:").map(str::trim).filter(|d| !d.is_empty()) else {
            return;
        };
        self.saw_data = true;
        if data == "[DONE]" {
            self.line("", out);
            self.done = true;
        } else if !self.open.is_empty() {
            self.open.push(data.to_owned());
        } else {
            match serde_json::from_str::<Value>(data) {
                Ok(event) => out.extend(Some(event).filter(Value::is_object)),
                // Cut off: the next line goes on. Any other error is dropped.
                Err(e) if e.is_eof() => self.open.push(data.to_owned()),
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The events' `n`, read in pieces of every size.
    fn read(body: &str) -> Vec<i64> {
        let mut found = None;
        for size in 1..=body.len().max(1) {
            let mut parser = EventParser::default();
            let mut events = vec![];
            for piece in body.as_bytes().chunks(size) {
                events.extend(parser.push(piece));
            }
            events.extend(parser.finish());
            let n: Vec<i64> = events.iter().filter_map(|e| e["n"].as_i64()).collect();
            assert_eq!(found.get_or_insert_with(|| n.clone()), &n, "in pieces of {size}");
        }
        found.unwrap()
    }

    #[test]
    fn an_object_over_several_lines_with_comments_between() {
        let body = "event: message\r\ndata: {\"n\":\r\n: keepalive\r\ndata: 1\r\ndata:}\r\n\r\ndata: [DONE]\r\n\r\n\
                    data: {\"n\": 2}\r\n\r\n";
        assert_eq!(read(body), [1]);
    }

    #[test]
    fn a_blank_line_drops_a_cut_object_and_the_end_keeps_the_last() {
        assert_eq!(read("data: {\"n\":\n\ndata: {\"n\":\ndata: 2}"), [2]);
    }

    #[test]
    fn objects_without_blank_lines_between() {
        assert_eq!(read("data: {\"n\": 1}\ndata: {\"n\": 2}\ndata: [DONE]\n"), [1, 2]);
    }

    #[test]
    fn a_bad_line_does_not_hide_the_next_object() {
        assert_eq!(read("data: not-json\ndata: {\"n\": 1}\n\n"), [1]);
    }

    #[test]
    fn comments_alone_are_not_data() {
        let mut parser = EventParser::default();
        parser.push(b": keepalive\n\n");
        parser.finish();
        assert!(!parser.saw_data());
        parser.push(b"data: [DONE]\n\n");
        assert!(parser.saw_data() && parser.is_done());
    }
}
