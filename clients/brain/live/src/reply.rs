//! What a reply asks for, line by line while the model writes it.

use std::mem::replace;

use serde_json::{Value, json};

use crate::tools::Call;

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// The tool, and what to do with it, or why the line cannot be read.
    Tool(String, Result<Call, String>),
    /// The calls finish the request. Then some words for the user, or none.
    Done(String),
    /// Nothing that was said was for the model.
    Silent,
    /// It has to see the screen first.
    Look,
    /// Words for the user.
    Said(String),
}

/// Cuts a stream of text into lines. The last one needs an end too.
#[derive(Debug, Default)]
pub struct Lines {
    unfinished: String,
}

impl Lines {
    /// The lines this piece completes.
    pub fn feed(&mut self, piece: &str) -> Vec<Line> {
        self.unfinished.push_str(piece);
        let Some(end) = self.unfinished.rfind('\n') else {
            return vec![];
        };
        let rest = self.unfinished.split_off(end + 1);
        let whole = replace(&mut self.unfinished, rest);
        whole.lines().filter_map(read).collect()
    }
}

/// `None` for a line without anything in it, such as the fence of a code
/// block.
fn read(line: &str) -> Option<Line> {
    let line = line.trim();
    let bare = line.trim_matches(['`', '*', ' ']);
    if bare.is_empty() {
        return None;
    }
    if let Some(call) = after(bare, "TOOL") {
        let end = call.find(|c: char| c == '{' || c.is_whitespace());
        let (tool, args) = call.split_at(end.unwrap_or(call.len()));
        return Some(Line::Tool(tool.to_owned(), read_call(tool, args.trim())));
    }
    if let Some(words) = after(bare, "DONE") {
        return Some(Line::Done(
            words.trim_start_matches([' ', ':', '.', ',', '-']).to_owned(),
        ));
    }
    Some(match bare.trim_matches('.').to_ascii_uppercase().as_str() {
        "SILENT" => Line::Silent,
        "LOOK" => Line::Look,
        _ => Line::Said(line.to_owned()),
    })
}

/// What follows a word that starts the line.
fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(word)?;
    (!rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')).then(|| rest.trim())
}

fn read_call(tool: &str, args: &str) -> Result<Call, String> {
    let args: Value = match args {
        "" => json!({}),
        args => serde_json::from_str(args).map_err(|e| format!("the arguments are not one line of JSON: {e}"))?,
    };
    Call::read(tool, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Op;

    fn act(lines: &[&str]) -> Line {
        let lines = lines.iter().map(|line| line.to_string()).collect();
        Line::Tool("act".into(), Ok(Call::Act { lines }))
    }

    fn said(words: &str) -> Line {
        Line::Said(words.into())
    }

    fn all(reply: &str) -> Vec<Line> {
        Lines::default().feed(&format!("{reply}\n"))
    }

    #[test]
    fn a_line_is_known_as_soon_as_it_ends() {
        let mut lines = Lines::default();
        assert_eq!(lines.feed("TOOL act {\"lines\": [\"click 1"), []);
        assert_eq!(
            lines.feed(" 2\"]}\nDONE Al"),
            [act(&["click 1 2"])],
            "it runs while the rest is still being written"
        );
        assert_eq!(lines.feed("l set.\n\nNow"), [Line::Done("All set.".into())]);
        assert_eq!(lines.feed("\n"), [said("Now")]);
    }

    #[test]
    fn reads_every_kind_of_line() {
        for (reply, read) in [
            ("SILENT", vec![Line::Silent]),
            ("`silent.`", vec![Line::Silent]),
            ("**LOOK**\n", vec![Line::Look]),
            ("DONE", vec![Line::Done("".into())]),
            ("DONE. All set.", vec![Line::Done("All set.".into())]),
            (
                "It is three.\r\n\r\nIn the afternoon.",
                vec![said("It is three."), said("In the afternoon.")],
            ),
            ("Look at the button", vec![said("Look at the button")]),
            ("DONEGAL is a county", vec![said("DONEGAL is a county")]),
            (
                "```\nTOOL act{\"lines\": \"press enter\"}\n```",
                vec![act(&["press enter"])],
            ),
            (
                "TOOL task {\"op\": \"status\"}",
                vec![Line::Tool(
                    "task".into(),
                    Ok(Call::Task {
                        op: Op::Status,
                        text: "".into(),
                    }),
                )],
            ),
            ("", vec![]),
        ] {
            assert_eq!(all(reply), read, "{reply}");
        }
    }

    #[test]
    fn a_call_that_cannot_be_read_says_why() {
        for (line, tool, why) in [
            ("TOOL act {\"lines\": [\"click 1 2\"", "act", "not one line of JSON"),
            ("TOOL act", "act", "missing field `lines`"),
            ("TOOL shell {\"command\": \"ls\"}", "shell", "unknown variant `shell`"),
        ] {
            let [Line::Tool(name, Err(problem))] = &all(line)[..] else {
                panic!("{line}");
            };
            assert_eq!(name, tool);
            assert!(problem.contains(why), "{problem}");
        }
    }
}
