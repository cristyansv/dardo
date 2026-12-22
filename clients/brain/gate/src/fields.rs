//! What kind of element a line acts on, from what its app says about it.

use std::sync::LazyLock;

use freefall_lines::Command;
use freefall_lines::commands::element_names;
use freefall_pycompat::text::{is_format_char, lower, strip};
use regex::Regex;
use serde_json::Value;

use crate::keys::has_line_break;
use crate::linear::{AFTER, BEFORE, IGNORE_CASE, compile};
use crate::words::sensitive;

/// Text inputs as the clients report them: macOS roles, and "field" and
/// "combobox" from Windows and Linux. A click or a press leaves keyboard focus
/// in one of these. A "document" is none of them, though Return may send
/// there too (`return_may_send`).
const TEXT_INPUT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
];

/// Return in one of these can be harmless: a search or an address bar.
const SINGLE_LINE_ROLES: &[&str] = &["AXTextField", "AXSearchField", "AXComboBox", "field", "combobox"];
/// Return in one of these can start a new line.
const MULTILINE_ROLES: &[&str] = &["AXTextArea", "document"];

/// Browser address bars, by their exact identifier or exact accessible name,
/// never by a word in a label ("Email address" and "Search notes" are form
/// fields): Safari's and Firefox's identifiers, the Chromium browsers' name,
/// and Firefox's placeholder.
const ADDRESS_BAR_IDS: &[&str] = &["web_browser_address_and_search_field", "urlbar-input"];
const ADDRESS_BAR_NAMES: &[&str] = &["address and search bar", "search or enter address"];

/// Document apps (macOS bundle ids), where Return in any text area starts a
/// new line unless what is around it reads like a chat or a terminal. Exact
/// ids, never a prefix: a vendor also ships chat apps. Browsers, mail, chat
/// and terminal apps are never here. Windows and Linux report no app the gate
/// can trust, so nothing there is exempt.
const DOCUMENT_APPS: &[&str] = &[
    "com.apple.notes",
    "com.apple.textedit",
    "com.apple.iwork.pages",
    "com.microsoft.word",
    "md.obsidian",
    "net.shinyfrog.bear",
];
/// Code editors also hold AI chat boxes and terminals, all text areas too.
/// Only the editor itself, named as one (`EDITOR_AREA`), is exempt.
const CODE_EDITOR_APPS: &[&str] = &[
    "com.apple.dt.xcode",
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92", // Cursor
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.pycharm",
    "com.jetbrains.pycharm.ce",
    "com.jetbrains.webstorm",
    "com.jetbrains.goland",
    "com.jetbrains.clion",
    "com.jetbrains.rider",
    "com.jetbrains.rubymine",
    "com.jetbrains.phpstorm",
    "com.jetbrains.datagrip",
    "com.jetbrains.rustrover",
    "com.sublimetext.3",
    "com.sublimetext.4",
];

/// How a code editor's text area names itself: Xcode's "Source Editor", VS
/// Code's and Cursor's "Editor content; ...", JetBrains' "Editor for <file>".
static EDITOR_AREA: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = format!(r"\A(?:source editor|editor content|editor for){AFTER}");
    compile(&pattern, IGNORE_CASE)
});
/// A chat or prompt box, where Return sends, or a terminal, where it runs the
/// line.
static CHAT_OR_TERMINAL: LazyLock<Regex> = LazyLock::new(|| {
    let chat = "chat|message|reply|comment|ask|prompt|agent|composer|copilot|assistant|send|question|post|write|input";
    let terminal = "terminal|console|shell|bash|zsh|fish|powershell|pwsh|cmd|ssh|tty";
    compile(&format!("{BEFORE}(?:{chat}|(?:{terminal}){AFTER})"), IGNORE_CASE)
});

pub fn is_text_input(el: &Value) -> bool {
    TEXT_INPUT_ROLES.contains(&role(el))
}

fn role(el: &Value) -> &str {
    el.get("role").and_then(Value::as_str).unwrap_or("")
}

/// The line puts the caret into these fields, or writes one plain line there.
/// That sends, pays and deletes nothing, whatever a field is called ("Write a
/// reply"), and only one that asks for something personal has to be judged.
pub(crate) fn only_writes(cmd: &Command, elements: &[Value]) -> bool {
    let writes = match cmd.verb.as_str() {
        "click" | "double" | "el_press" | "el_focus" => true,
        "type" | "el_type" => is_plain_line(cmd.text()),
        _ => false,
    };
    let personal = |el: &Value| is_secure(el) || element_names(el).into_iter().any(sensitive);
    writes && !elements.is_empty() && elements.iter().all(|el| is_text_input(el) && !personal(el))
}

/// It hides what is written.
pub(crate) fn is_secure(el: &Value) -> bool {
    let subrole = el.get("subrole");
    subrole.is_some_and(|s| s.to_string().to_ascii_lowercase().contains("secure"))
}

/// No line break, no control character (Tab, Escape ...) and no format
/// character (zero-width, bidirectional).
pub(crate) fn is_plain_line(text: &str) -> bool {
    !has_line_break(text) && !text.chars().any(|c| c.is_control() || is_format_char(c))
}

/// A text input whose Return can send or submit: every one but a single-line
/// search or address field and, in an editor app, the document itself. `app`
/// is the bundle id of the app the line goes to, when that is known and Return
/// goes down alone or with Shift.
pub(crate) fn return_may_send(el: &Value, app: Option<&str>) -> bool {
    let role = role(el);
    if SINGLE_LINE_ROLES.contains(&role) {
        return role != "AXSearchField" && !is_address_bar(el);
    }
    MULTILINE_ROLES.contains(&role) && !app.is_some_and(|app| is_document(el, &lower(app)))
}

/// Return there searches or loads, it does not send.
fn is_address_bar(el: &Value) -> bool {
    let id = el.get("id").and_then(Value::as_str).unwrap_or("");
    ADDRESS_BAR_IDS.contains(&lower(strip(id)).as_str())
        || element_names(el)
            .into_iter()
            .any(|name| ADDRESS_BAR_NAMES.contains(&lower(name).as_str()))
}

/// A text area where Return starts a new line, in an app known for them. Never
/// one that reads, itself or around it, like a chat, a prompt or a terminal.
fn is_document(el: &Value, app: &str) -> bool {
    let code_editor = CODE_EDITOR_APPS.contains(&app);
    if !code_editor && !DOCUMENT_APPS.contains(&app) {
        return false;
    }
    let names = element_names(el);
    let around = ["ancestor", "dialog", "layer", "context"];
    let around = around.iter().filter_map(|k| el.get(k).and_then(Value::as_str));
    // "terminal_output" is a terminal.
    let sends = |text: &str| CHAT_OR_TERMINAL.is_match(&text.replace('_', " "));
    let is_editor = || !code_editor || names.iter().any(|name| EDITOR_AREA.is_match(name));
    !names.iter().copied().chain(around).any(sends) && is_editor()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::line;

    #[test]
    fn only_plain_words_into_plain_fields_do_nothing_else() {
        let field = json!({"role": "AXTextArea", "title": "Write a reply"});
        let button = json!({"role": "AXButton", "title": "Notes"});
        for (text, elements, only) in [
            ("click 5 5", vec![&field], true),
            ("double 5 5", vec![&field], true),
            ("type \"Delete it\"", vec![&field], true),
            ("type \"two\\nlines\"", vec![&field], false),
            ("press return", vec![&field], false),
            ("drag 1 1 5 5", vec![&field], false),
            ("click 5 5", vec![], false),
            ("click 5 5", vec![&button], false),
            ("click 5 5", vec![&field, &button], false),
        ] {
            let elements: Vec<Value> = elements.into_iter().cloned().collect();
            assert_eq!(only_writes(&line(text), &elements), only, "{text} on {elements:?}");
        }
    }

    #[test]
    fn return_sends_a_field_that_neither_searches_nor_loads() {
        for (el, sends) in [
            (json!({"role": "AXTextField", "title": "Name"}), true),
            (json!({"role": "AXSearchField", "title": "Search"}), false),
            // Windows and Linux have no search role, and a label is no proof.
            (json!({"role": "field", "title": "Search"}), true),
            (json!({"role": "AXTextField", "title": "Address and search bar"}), false),
            (
                json!({"role": "combobox", "placeholder": "Search or enter address"}),
                false,
            ),
            (
                json!({"role": "AXTextField", "id": " WEB_BROWSER_ADDRESS_AND_SEARCH_FIELD"}),
                false,
            ),
            (json!({"role": "AXTextField", "title": "Email address"}), true),
            (json!({"role": "AXTextArea"}), true),
            (json!({"role": "document"}), true),
            (json!({"role": "AXButton", "title": "Send"}), false),
            (json!({"title": "no role"}), false),
        ] {
            assert_eq!(return_may_send(&el, None), sends, "{el}");
        }
    }

    #[test]
    fn return_starts_a_new_line_in_a_document() {
        let (notes, code) = ("com.apple.Notes", "com.microsoft.VSCode");
        for (app, el, sends) in [
            (notes, json!({"role": "AXTextArea", "title": "Note"}), false),
            (notes, json!({"role": "AXTextField", "title": "Title"}), true),
            (notes, json!({"role": "AXTextArea", "title": "Ask anything"}), true),
            (
                notes,
                json!({"role": "AXTextArea", "ancestor": "terminal_output"}),
                true,
            ),
            (notes, json!({"role": "document", "layer": "Comments"}), true),
            // What is around it counts as much as its own name.
            (
                notes,
                json!({"role": "AXTextArea", "title": "Note", "dialog": "New message"}),
                true,
            ),
            (
                code,
                json!({"role": "AXTextArea", "title": "Editor content", "ancestor": "Copilot chat"}),
                true,
            ),
            (
                code,
                json!({"role": "AXTextArea", "title": "Editor content; press Alt+F1"}),
                false,
            ),
            (code, json!({"role": "AXTextArea", "title": "Filter files"}), true),
            (code, json!({"role": "AXTextArea"}), true),
            (
                "com.apple.Notes.beta",
                json!({"role": "AXTextArea", "title": "Note"}),
                true,
            ),
            (
                "com.tinyspeck.slackmacgap",
                json!({"role": "AXTextArea", "title": "Note"}),
                true,
            ),
        ] {
            assert_eq!(return_may_send(&el, Some(app)), sends, "{app} {el}");
        }
    }
}
