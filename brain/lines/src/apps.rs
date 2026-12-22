//! Apps by the names they show.

use freefall_text::text::{lower, split, strip};

/// By the name that the system gives the app.
pub fn is_browser(app: &str) -> bool {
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
