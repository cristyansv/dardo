//! What kind of element a line acts on, from what its app says about it.

use std::sync::{Arc, LazyLock};

use freefall_lines::apps;
use freefall_lines::keys::{LINE_BREAKS, has_line_break};
use freefall_lines::{Command, Deed, Element, Verb};
use freefall_text::text::{is_format_char, lower};
use regex::Regex;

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

/// They have the keys when their app does not say what in them has.
const PLACE_ROLES: &[&str] = &[
    "",
    "AXApplication",
    "AXGroup",
    "AXScrollArea",
    "AXUnknown",
    "AXWebArea",
    "AXWindow",
    "document",
    "pane",
    "window",
];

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

/// Apps of macOS that send nothing: Return in a field of theirs names a file or
/// the Mac, adds a reminder or an event.
const QUIET_APPS: &[&str] = &[
    "com.apple.finder",
    "com.apple.ical",
    "com.apple.reminders",
    "com.apple.systempreferences",
];

/// Siri has the system's search since macOS 27: the field that finds an app
/// also takes a request ("send Ana a message"), and Return is all it needs.
const SIRI_APP: &str = "com.apple.campo";

/// The text of a mail, as the mail sites and apps call it: Gmail's "Message
/// Body", Outlook's "Message body, press Alt+F10 to exit". Return starts a new
/// line there and never sends. A page that calls its chat so gets what is typed
/// there all the same.
static MAIL_BODY: LazyLock<Regex> = LazyLock::new(|| {
    let names = "message body|mail body|cuerpo del mensaje|corps du message|nachrichtentext|corpo da mensagem";
    compile(&format!(r"\A(?:{names}){AFTER}"), IGNORE_CASE)
});
/// Who a mail is for, as nothing but a mail calls it: Gmail's "To recipients",
/// "Cc:". Return takes the address there and never sends.
static RECIPIENTS: LazyLock<Regex> =
    LazyLock::new(|| compile(r"\A(?:(?:to|cc|bcc) recipients|cc|bcc|cco)\s*:?\Z", IGNORE_CASE));
/// The same, but only in a mail: a bank also asks "To" whom the money goes, and
/// Return there may send it.
static TO: LazyLock<Regex> = LazyLock::new(|| {
    let names = "to|para|recipients|destinatarios(?: .*)?|reply to|responder a";
    compile(&format!(r"\A(?:{names})\s*:?\Z"), IGNORE_CASE)
});
const MAIL_APP: &str = "com.apple.mail";
/// The title of what opens on a page to write a mail in.
static NEW_MAIL: LazyLock<Regex> = LazyLock::new(|| {
    let titles = "new (?:message|mail|email)|compose|nuevo (?:mensaje|correo)|(?:mensaje|correo) nuevo|redactar";
    compile(&format!(r"\A(?:{titles}){AFTER}"), IGNORE_CASE)
});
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
    let others = "mensaje|mensagem|nachricht|escrib|respond|respuesta|pregunta";
    compile(
        &format!("{BEFORE}(?:{chat}|{others}|(?:{TERMINALS}){AFTER})"),
        IGNORE_CASE,
    )
});
const TERMINALS: &str = "terminal|console|shell|bash|zsh|fish|powershell|pwsh|cmd|ssh|tty";
/// Where a page asks for the code that it has sent: "Verification code", "Digit
/// 1 of 6". Not a "Security code", which is a card's, nor a zip or promo code.
static SENT_CODE: LazyLock<Regex> = LazyLock::new(|| {
    let english = "(?:verification|confirmation|one[- ]time|log-?in|sign-?in|access|authentication|sms|2fa) code";
    let spanish = "c[oó]digo de (?:verificaci[oó]n|confirmaci[oó]n|acceso|un solo uso)";
    let others = r"otp|passcode|(?:digit|d[ií]gito) \d+";
    compile(&format!("{BEFORE}(?:{english}|{spanish}|{others}){AFTER}"), IGNORE_CASE)
});

pub fn is_text_input(element: &Element) -> bool {
    TEXT_INPUT_ROLES.contains(&element.role.as_str()) || is_page_to_write_in(element)
}

/// Not its role says so but its app, as of the body of a mail.
fn is_page_to_write_in(element: &Element) -> bool {
    element.takes_text == Some(true) && !SINGLE_LINE_ROLES.contains(&element.role.as_str())
}

pub fn is_password(element: &Element) -> bool {
    element.role == PASSWORD_ROLE
}

/// Return there signs in, and sends nothing to anybody.
pub(crate) fn signs_in(element: &Element) -> bool {
    is_password(element) || element.names().into_iter().any(|name| SENT_CODE.is_match(name))
}

/// What is typed while this has the keys goes into it.
pub fn takes_text(element: &Element) -> bool {
    is_text_input(element) || is_password(element)
}

/// What Delete throws away when it has the keys: a mail, an event, a file, or
/// the list they are selected in.
pub(crate) fn is_item(element: &Element) -> bool {
    !takes_text(element) && !PLACE_ROLES.contains(&element.role.as_str())
}

/// It is one item, and its name says which. A list has a name, too, and what is
/// selected in it another.
pub(crate) fn is_row(element: &Element) -> bool {
    const ROLES: &[&str] = &[
        "AXButton",
        "AXCell",
        "AXImage",
        "AXLink",
        "AXRow",
        "AXStaticText",
        "row",
    ];
    ROLES.contains(&element.role.as_str())
}

/// It keeps the keys when Return goes down there: it starts a line, or sends
/// what is written. Any other field may have done its job and let go of them.
pub fn keeps_return(element: &Element) -> bool {
    MULTILINE_ROLES.contains(&element.role.as_str()) || is_page_to_write_in(element)
}

/// The line puts the caret into these fields. Or it writes one plain line,
/// there or where nobody knows, or presses Return where that sends nothing, as
/// in a note or a search: that pays and deletes nothing either, whatever a
/// field is called ("Write a reply"), and only one that asks for something
/// personal has to be judged. `plain`: see `return_may_send`.
pub(crate) fn only_writes(cmd: &Command, elements: &[Arc<Element>], plain: bool) -> bool {
    let is_known = !elements.is_empty();
    let sends = || {
        !is_known
            || elements
                .iter()
                .any(|el| takes_requests(el) || return_may_send(el, plain))
    };
    let writes = match &cmd.verb {
        Verb::Click { .. } | Verb::Double(_) | Verb::Use(_, Deed::Press | Deed::Focus) => {
            return is_known && elements.iter().all(|el| takes_text(el));
        }
        Verb::Press(keys) => keys[..] == ["return"] && !sends(),
        Verb::Type(text) | Verb::Use(_, Deed::Type(text)) => {
            is_plain_line(text) || (text.split(LINE_BREAKS).all(is_plain_line) && !sends())
        }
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
/// search or address field, who a mail is for, in an editor app the document
/// itself, and all of an app that sends nothing. `plain`: Return goes down
/// alone or with Shift, on a Mac. Only there its app counts.
pub(crate) fn return_may_send(element: &Element, plain: bool) -> bool {
    if plain && takes_recipients(element) {
        return false;
    }
    let role = element.role.as_str();
    let app = element.app().filter(|_| plain).map(lower);
    let app = app.as_deref();
    if SINGLE_LINE_ROLES.contains(&role) {
        let is_quiet = || !is_password(element) && app.is_some_and(|app| is_quiet(element, app));
        return role != "AXSearchField" && !is_address_bar(element) && !is_quiet();
    }
    let starts_a_line = |app: &str| is_document(element, app) || is_quiet(element, app);
    let is_mail = || plain && is_mail_body(element);
    keeps_return(element) && !is_mail() && !app.is_some_and(starts_a_line)
}

/// Return sends what is written there, or runs it: a chat, a prompt or a
/// terminal, and nothing that only might be one.
pub fn sends_with_return(element: &Element) -> bool {
    let is_one = is_terminal(element) || reads_like_a_chat(element);
    is_one && return_may_send(element, true) && !is_mail(element) && !signs_in(element)
}

/// What is written there is for somebody, and waits to be sent.
pub(crate) fn takes_answers(element: &Element) -> bool {
    is_mail_body(element) || takes_recipients(element) || return_may_send(element, true)
}

fn is_mail_body(element: &Element) -> bool {
    keeps_return(element) && MAIL_BODY.is_match(element.name())
}

/// Of a mail. A page has to say that it is one.
fn takes_recipients(element: &Element) -> bool {
    let name = element.name();
    is_text_input(element) && (RECIPIENTS.is_match(name) || TO.is_match(name) && is_mail(element))
}

/// It is in a mail program, or where one is written on a page.
pub(crate) fn is_mail(element: &Element) -> bool {
    let is_app = element.app().is_some_and(|app| lower(app) == MAIL_APP);
    is_app || NEW_MAIL.is_match(&element.dialog) || is_mail_body(element) || RECIPIENTS.is_match(element.name())
}

/// Return runs what is written there.
pub(crate) fn is_terminal(element: &Element) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| compile(&format!("{BEFORE}(?:{TERMINALS}){AFTER}"), IGNORE_CASE));
    let around = [element.name(), &element.ancestor, &element.dialog];
    let is_app = element.app().is_some_and(apps::is_terminal);
    is_app || around.into_iter().any(|name| NAMES.is_match(&name.replace('_', " ")))
}

/// By the name that it shows: "Warp", "iTerm2".
pub(crate) fn is_terminal_app(name: &str) -> bool {
    let program = |id: &&str| {
        id.rsplit('.')
            .next()
            .is_some_and(|program| program.starts_with(&lower(name)))
    };
    !name.is_empty() && apps::TERMINALS.iter().any(program)
}

/// What a Return does there depends on what was typed.
pub(crate) fn takes_requests(element: &Element) -> bool {
    element.app().is_some_and(|app| lower(app) == SIRI_APP)
}

/// Return there searches or loads, it does not send.
fn is_address_bar(element: &Element) -> bool {
    let is_one_of = |names: &[&str], name| names.contains(&lower(name).as_str());
    let mut names = element.names().into_iter();
    is_one_of(ADDRESS_BAR_IDS, &element.id) || names.any(|name| is_one_of(ADDRESS_BAR_NAMES, name))
}

/// A text area where Return starts a new line, in an app known for them. Never
/// one that reads like a chat.
fn is_document(element: &Element, app: &str) -> bool {
    let is_editor = || element.names().into_iter().any(|name| EDITOR_AREA.is_match(name));
    let is_known = DOCUMENT_APPS.contains(&app) || (CODE_EDITOR_APPS.contains(&app) && is_editor());
    is_known && !reads_like_a_chat(element)
}

fn is_quiet(element: &Element, app: &str) -> bool {
    QUIET_APPS.contains(&app) && !reads_like_a_chat(element)
}

/// Itself or what is around it: a chat, a prompt or a terminal.
fn reads_like_a_chat(element: &Element) -> bool {
    let around = [&element.ancestor, &element.dialog, &element.layer].map(String::as_str);
    // "terminal_output" is a terminal.
    let sends = |text: &str| CHAT_OR_TERMINAL.is_match(&text.replace('_', " "));
    element.names().into_iter().chain(around).any(sends)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{element, line};

    /// It belongs to that app.
    fn of(app: &str, element: Element) -> Element {
        Element {
            app: app.into(),
            ..element
        }
    }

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
            // It asks once something is typed.
            ("click 5 5", vec![&password], true),
            ("type \"hunter2\"", vec![&password], false),
            ("click 5 5", vec![&field, &button], false),
        ] {
            let elements: Vec<Arc<Element>> = elements.into_iter().cloned().collect();
            assert_eq!(
                only_writes(&line(text), &elements, true),
                only,
                "{text} on {elements:?}"
            );
        }
    }

    fn told(role: &str, name: &str, takes_text: Option<bool>) -> Element {
        Element {
            takes_text,
            ..element(role, name)
        }
    }

    #[test]
    fn a_page_is_a_text_when_its_app_says_so() {
        for (role, tells, takes, is_open) in [
            ("AXTextField", None, true, true),
            ("AXSecureTextField", Some(true), true, false),
            ("AXWebArea", None, false, false),
            ("AXWebArea", Some(false), false, false),
            // A mail is written in it.
            ("AXWebArea", Some(true), true, true),
        ] {
            let element = told(role, "Report", tells);
            let kinds = (takes_text(&element), is_text_input(&element));
            assert_eq!(kinds, (takes, is_open), "{element:?}");
            let writes = only_writes(&line("type \"Hola, Ana\""), &[Arc::new(element)], true);
            assert_eq!(writes, is_open, "{role} {tells:?}");
        }
    }

    /// As every text of many lines does.
    #[test]
    fn a_page_to_write_in_may_send_with_return_when_it_is_no_mail() {
        for (name, sends) in [("message body", false), ("Comment", true)] {
            let page = told("AXWebArea", name, Some(true));
            assert!(keeps_return(&page));
            assert_eq!(return_may_send(&page, true), sends, "{name}");
            assert!(return_may_send(&page, false), "Cmd+Return sends {name}");
            assert!(takes_answers(&page), "{name} waits to be sent");
            let page = [Arc::new(page)];
            assert_eq!(only_writes(&line("press return"), &page, true), !sends, "{name}");
        }
        assert!(!return_may_send(&told("AXWebArea", "Comment", Some(false)), true));
    }

    #[test]
    fn return_only_writes_where_it_sends_nothing() {
        let note = |app| of(app, element("AXTextArea", "Note"));
        let title = |app| of(app, element("AXTextField", "Title"));
        let search = |app| of(app, element("AXSearchField", "Search what to buy"));
        let (notes, siri) = ("com.apple.Notes", "com.apple.campo");
        for (text, el, only) in [
            ("type \"two\\nlines\"", note(notes), true),
            ("type \"two\\nlines\"", note(""), false),
            ("type \"two\\n\\tlines\"", note(notes), false),
            ("type \"two\\nlines\"", title(notes), false),
            ("type \"two\\nlines\"", title("com.apple.reminders"), true),
            ("type \"weather\\n\"", search(""), true),
            ("type \"weather\\n\"", search(siri), false),
            ("press return", note(notes), true),
            ("press return", note(""), false),
            ("press return", search(""), true),
            ("press return", search(siri), false),
            ("press shift+return", note(notes), false),
        ] {
            let elements = [Arc::new(el)];
            assert_eq!(
                only_writes(&line(text), &elements, true),
                only,
                "{text} on {elements:?}"
            );
            // With Command, or on another system, the app says nothing.
            let is_search = elements[0].role == "AXSearchField";
            let only = only && (is_search && elements[0].app.is_empty());
            assert_eq!(
                only_writes(&line(text), &elements, false),
                only,
                "{text} on {elements:?}"
            );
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
            assert_eq!(return_may_send(&el, true), sends, "{el:?}");
        }
    }

    #[test]
    fn return_sends_nothing_in_an_app_that_only_keeps_things() {
        let field = |name: &str| element("AXTextField", name);
        for (app, el, sends) in [
            ("com.apple.finder", field("Invoice.pdf"), false),
            ("com.apple.systempreferences", field("Name"), false),
            ("com.apple.iCal", field("Title"), false),
            ("com.apple.reminders", element("AXTextArea", "Notes"), false),
            ("com.apple.reminders", field("Message to the list"), true),
            ("com.apple.systempreferences", element("AXSecureTextField", ""), true),
            ("com.apple.mail", field("Subject"), true),
        ] {
            let el = of(app, el);
            assert_eq!(return_may_send(&el, true), sends, "{el:?}");
            assert!(return_may_send(&el, false), "{el:?}");
        }
    }

    #[test]
    fn return_sends_for_certain_in_a_chat_and_in_a_terminal() {
        let area = |name: &str| element("AXTextArea", name);
        for (app, el, sends) in [
            ("com.apple.Terminal", area(""), true),
            ("com.googlecode.iterm2", area("shell"), true),
            ("com.apple.MobileSMS", element("AXTextField", "Message"), true),
            ("net.whatsapp.WhatsApp", area("Escribe un mensaje"), true),
            ("com.google.Chrome", area("Write your prompt to Claude"), true),
            ("com.google.Chrome", area("Message Body"), false),
            ("com.google.Chrome", area("Description"), false),
            (
                "com.google.Chrome",
                element("AXSecureTextField", "Terminal password"),
                false,
            ),
            ("com.apple.mail", element("AXTextField", "Subject"), false),
            ("com.apple.Notes", area("Note"), false),
        ] {
            assert_eq!(sends_with_return(&of(app, el.clone())), sends, "{app} {el:?}");
        }
    }

    #[test]
    fn return_starts_a_new_line_in_a_mail() {
        for (name, sends) in [
            ("Message Body", false),
            ("Message body, press Alt+F10 to exit", false),
            ("Cuerpo del mensaje", false),
            ("Message", true),
            ("Message bodyguard", true),
            ("Reply to the message body", true),
        ] {
            let el = of("com.google.Chrome", element("AXTextArea", name));
            assert_eq!(return_may_send(&el, true), sends, "{name}");
            // Cmd+Return sends it.
            assert!(return_may_send(&el, false), "{name}");
        }
        assert!(return_may_send(&element("AXTextField", "Message Body"), true));
    }

    #[test]
    fn return_takes_the_address_in_a_new_mail() {
        let (mail, browser) = ("com.apple.mail", "com.google.Chrome");
        let field = |name: &str| element("AXTextField", name);
        let new = |name: &str| Element {
            dialog: "New Message To Subject".into(),
            ..field(name)
        };
        for (app, el, sends) in [
            (mail, field("To:"), false),
            (mail, field("Para:"), false),
            (mail, field("Cc:"), false),
            (mail, field("Responder a:"), false),
            (browser, element("AXComboBox", "To recipients"), false),
            (browser, element("AXTextArea", "Bcc"), false),
            (browser, field("Cco"), false),
            (browser, new("To"), false),
            (browser, new("Recipients"), false),
            (browser, new("Destinatarios en Para"), false),
            (browser, new("Subject"), true),
            // A bank asks so, too, for whom the money is.
            (browser, field("To"), true),
            (browser, field("Para"), true),
            (browser, field("Recipients"), true),
            (browser, field("Destinatarios"), true),
            (mail, field("Subject:"), true),
            (mail, field("To do"), true),
            (mail, element("AXSecureTextField", "To"), true),
        ] {
            let el = of(app, el);
            assert_eq!(return_may_send(&el, true), sends, "{el:?}");
            // Cmd+Return sends it.
            assert!(return_may_send(&el, false), "{el:?}");
        }
        // What is there is part of what waits to be sent.
        assert!(takes_answers(&of(mail, field("To:"))));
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
            let el = of(app, el);
            assert_eq!(return_may_send(&el, true), sends, "{el:?}");
        }
    }
}
