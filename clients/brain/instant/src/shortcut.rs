//! The shortcuts that every browser has, and which apps are one.

use freefall_kernel::Platform;
use freefall_pycompat::text::{lower, split, strip};

use Shortcut::{Back, Find, Forward, NewTab, Reload, Undo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Find,
    Back,
    Forward,
    Reload,
    NewTab,
    Undo,
}

impl Shortcut {
    /// By these words and no others: "go back to the inbox" is a task. The
    /// words are in lower case and without accents.
    pub fn named(words: &[&str]) -> Option<Shortcut> {
        Some(match words {
            ["find"]
            | ["find", "on" | "in", "page"]
            | ["find", "on" | "in", "this" | "the", "page"]
            | ["open" | "show", "find"]
            | ["open" | "show", "find", "bar"]
            | ["open" | "show", "the", "find"]
            | ["open" | "show", "the", "find", "bar"]
            | ["search", "this" | "the", "page"]
            | ["search", "on", "this" | "the", "page"]
            | ["abre" | "abra", "barra", "de", "busqueda"]
            | ["abre" | "abra", "la", "barra", "de", "busqueda"]
            | ["buscar", "en", "la" | "esta", "pagina"] => Find,

            ["back"]
            | ["go", "back"]
            | ["go", "back", "a", "page"]
            | ["atras"]
            | ["ir" | "vuelve" | "volver", "atras"]
            | ["volver" | "regresar"] => Back,

            // Not "forward" alone: that may be about a mail.
            ["go", "forward"] | ["adelante"] | ["ir", "adelante"] | ["avanzar"] => Forward,

            ["reload" | "refresh"]
            | ["reload" | "refresh", "the" | "this", "page"]
            | ["recarga" | "recargar" | "actualiza" | "actualizar"]
            | [
                "recarga" | "recargar" | "actualiza" | "actualizar",
                "la" | "esta",
                "pagina",
            ] => Reload,

            ["new", "tab"]
            | ["a" | "open", "new", "tab"]
            | ["open", "a", "new", "tab"]
            | ["nueva", "pestana"]
            | ["una" | "abre" | "abra", "nueva", "pestana"]
            | ["abre" | "abra", "una", "nueva", "pestana"] => NewTab,

            ["undo"]
            | ["undo", "that" | "it" | "this"]
            | ["deshacer" | "deshace"]
            | ["deshacer" | "deshace", "eso"] => Undo,

            _ => return None,
        })
    }

    pub fn keys(self, platform: Platform) -> &'static str {
        let mac = platform == Platform::Macos;
        match self {
            Find if mac => "cmd+f",
            Back if mac => "cmd+[",
            Forward if mac => "cmd+]",
            Reload if mac => "cmd+r",
            NewTab if mac => "cmd+t",
            Undo if mac => "cmd+z",
            Find => "control+f",
            Back => "alt+left",
            Forward => "alt+right",
            Reload => "control+r",
            NewTab => "control+t",
            Undo => "control+z",
        }
    }

    /// Whether the keys do this in the app. Outside a browser most of them do
    /// something else: cmd+r runs the code in Xcode and replies in Mail.
    pub fn works_in(self, app: Option<&str>) -> bool {
        self == Undo || app.is_some_and(is_browser)
    }
}

/// By the name that the system gives the app.
fn is_browser(app: &str) -> bool {
    let app = lower(strip(app));
    let app = app.strip_suffix(".exe").unwrap_or(&app);
    matches!(
        split(app).as_slice(),
        // With a channel or an edition: "Firefox Developer Edition".
        ["google", "chrome", ..]
            | ["microsoft", "edge", ..]
            | ["mozilla", "firefox", ..]
            | ["brave" | "chromium" | "firefox" | "opera" | "safari", ..]
            | ["arc" | "chrome" | "comet" | "dia" | "duckduckgo" | "edge" | "epiphany" | "floorp" | "konqueror"]
            | ["librewolf" | "msedge" | "orion" | "sigmaos" | "thorium" | "vivaldi" | "waterfox" | "whale"]
            | ["yandex" | "zen"]
            | ["mullvad" | "tor" | "zen", "browser"]
            | ["gnome", "web"]
            | ["naver", "whale"]
    )
}
