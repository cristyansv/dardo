//! What kind of element a line acts on, from what its app says about it.

use std::sync::{Arc, LazyLock};

use freefall_lines::{Command, Deed, Element, Verb};
use freefall_text::text::{is_format_char, lower};
use regex::Regex;

use crate::keys::has_line_break;
use crate::linear::{AFTER, BEFORE, IGNORE_CASE, compile};
use crate::words::sensitive;

/// Text inputs as the clients report them: macOS roles, and "field" and
/// "combobox" from Windows and Linux. A click or a press leaves keyboard focus
/// in one of these. A "document" is none of them, though Return may send
/// there too (`return_may_send`), nor is a password field, which the Mac names
/// by a role of its own and the others never list.
const TEXT_INPUT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
];

const PASSWORD_ROLE: &str = "AXSecureTextField";

/// Return in one of these can be harmless: a search or an address bar.
const SINGLE_LINE_ROLES: &[&str] = &[
    "AXTextField",
    PASSWORD_ROLE,
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
];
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

/// Siri has the system's search since macOS 27: the field that finds an app
/// also takes a request ("send Ana a message"), and Return is all it needs.
const SIRI_APP: &str = "com.apple.campo";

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

pub fn is_text_input(element: &Element) -> bool {
    TEXT_INPUT_ROLES.contains(&element.role.as_str())
}

pub(crate) fn is_password(element: &Element) -> bool {
    element.role == PASSWORD_ROLE
}

/// What is typed while this has the keys goes into it.
pub fn takes_text(element: &Element) -> bool {
    is_text_input(element) || is_password(element)
}

/// The line puts the caret into these fields, or writes one plain line, there
/// or where nobody knows. That sends, pays and deletes nothing, whatever a
/// field is called ("Write a reply"), and only one that asks for something
/// personal has to be judged.
pub(crate) fn only_writes(cmd: &Command, elements: &[Arc<Element>]) -> bool {
    let writes = match &cmd.verb {
        Verb::Click { .. } | Verb::Double(_) | Verb::Use(_, Deed::Press | Deed::Focus) => !elements.is_empty(),
        Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => is_plain_line(text),
        _ => false,
    };
    let personal = |element: &Element| element.names().into_iter().any(sensitive);
    writes && elements.iter().all(|el| is_text_input(el) && !personal(el))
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
pub(crate) fn return_may_send(element: &Element, app: Option<&str>) -> bool {
    let role = element.role.as_str();
    if SINGLE_LINE_ROLES.contains(&role) {
        return role != "AXSearchField" && !is_address_bar(element);
    }
    MULTILINE_ROLES.contains(&role) && !app.is_some_and(|app| is_document(element, &lower(app)))
}

/// What a Return does there depends on what was typed. `app`: see
/// `return_may_send`.
pub(crate) fn takes_requests(app: Option<&str>) -> bool {
    app.is_some_and(|app| lower(app) == SIRI_APP)
}

/// Return there searches or loads, it does not send.
fn is_address_bar(element: &Element) -> bool {
    let is_one_of = |names: &[&str], name| names.contains(&lower(name).as_str());
    let mut names = element.names().into_iter();
    is_one_of(ADDRESS_BAR_IDS, &element.id) || names.any(|name| is_one_of(ADDRESS_BAR_NAMES, name))
}

/// A text area where Return starts a new line, in an app known for them. Never
/// one that reads, itself or around it, like a chat, a prompt or a terminal.
fn is_document(element: &Element, app: &str) -> bool {
    let code_editor = CODE_EDITOR_APPS.contains(&app);
    if !code_editor && !DOCUMENT_APPS.contains(&app) {
        return false;
    }
    let names = element.names();
    let around = [&element.ancestor, &element.dialog, &element.layer].map(String::as_str);
    // "terminal_output" is a terminal.
    let sends = |text: &str| CHAT_OR_TERMINAL.is_match(&text.replace('_', " "));
    let is_editor = || !code_editor || names.iter().any(|name| EDITOR_AREA.is_match(name));
    !names.iter().copied().chain(around).any(sends) && is_editor()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line};

    #[test]
    fn only_plain_words_into_plain_fields_do_nothing_else() {
        let field = Arc::new(element("AXTextArea", "Write a reply"));
        let button = Arc::new(element("AXButton", "Notes"));
        let password = Arc::new(element("AXSecureTextField", "Reply"));
        for (text, elements, only) in [
            ("click 5 5", vec![&field], true),
            ("double 5 5", vec![&field], true),
            ("type \"Delete it\"", vec![&field], true),
            ("type \"two\\nlines\"", vec![&field], false),
            ("press return", vec![&field], false),
            ("drag 1 1 5 5", vec![&field], false),
            // Nobody knows where: what is typed is only words, and a click may
            // press anything.
            ("type \"Delete it\"", vec![], true),
            ("type \"two\\nlines\"", vec![], false),
            ("type \"away\\tfrom it\"", vec![], false),
            ("click 5 5", vec![], false),
            ("click 5 5", vec![&button], false),
            ("click 5 5", vec![&password], false),
            ("click 5 5", vec![&field, &button], false),
        ] {
            let elements: Vec<Arc<Element>> = elements.into_iter().cloned().collect();
            assert_eq!(only_writes(&line(text), &elements), only, "{text} on {elements:?}");
        }
    }

    #[test]
    fn return_sends_a_field_that_neither_searches_nor_loads() {
        let placeholder = Element {
            placeholder: "Search or enter address".into(),
            ..element("combobox", "")
        };
        let id = Element {
            id: "WEB_BROWSER_ADDRESS_AND_SEARCH_FIELD".into(),
            ..element("AXTextField", "")
        };
        for (el, sends) in [
            (element("AXTextField", "Name"), true),
            (element("AXSearchField", "Search"), false),
            // Windows and Linux have no search role, and a label is no proof.
            (element("field", "Search"), true),
            (element("AXTextField", "Address and search bar"), false),
            (placeholder, false),
            (id, false),
            (element("AXTextField", "Email address"), true),
            (element("AXSecureTextField", "Password"), true),
            (element("AXTextArea", ""), true),
            (element("document", ""), true),
            (element("AXButton", "Send"), false),
        ] {
            assert_eq!(return_may_send(&el, None), sends, "{el:?}");
        }
    }

    #[test]
    fn return_starts_a_new_line_in_a_document() {
        let (notes, code) = ("com.apple.Notes", "com.microsoft.VSCode");
        let area = |title| element("AXTextArea", title);
        // What is around it counts as much as its own name.
        let (terminal, message, chat) = (
            Element {
                ancestor: "terminal_output".into(),
                ..area("")
            },
            Element {
                dialog: "New message".into(),
                ..area("Note")
            },
            Element {
                ancestor: "Copilot chat".into(),
                ..area("Editor content")
            },
        );
        for (app, el, sends) in [
            (notes, area("Note"), false),
            (notes, element("document", "Note"), false),
            (notes, element("AXTextField", "Title"), true),
            (notes, area("Ask anything"), true),
            (notes, terminal, true),
            (notes, message, true),
            (code, chat, true),
            (code, area("Editor content; press Alt+F1"), false),
            (code, area("Filter files"), true),
            (code, area(""), true),
            ("com.apple.Notes.beta", area("Note"), true),
            ("com.tinyspeck.slackmacgap", area("Note"), true),
        ] {
            assert_eq!(return_may_send(&el, Some(app)), sends, "{app} {el:?}");
        }
    }
}
