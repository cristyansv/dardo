//! Which display server the session runs on.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayServer {
    X11,
    Wayland,
}

/// From the session environment. Wayland wins when both are set (XWayland
/// sessions export DISPLAY too, but X11 capture there sees only X clients).
/// `None`: there is no desktop.
pub fn detect(env: &dyn Fn(&str) -> Option<String>) -> Option<DisplayServer> {
    let set = |k: &str| env(k).is_some_and(|v| !v.is_empty());
    let kind = env("XDG_SESSION_TYPE").unwrap_or_default().to_ascii_lowercase();
    if kind == "wayland" || set("WAYLAND_DISPLAY") {
        Some(DisplayServer::Wayland)
    } else if kind == "x11" || set("DISPLAY") {
        Some(DisplayServer::X11)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn the_session_says_what_it_is() {
        for (given, server) in [
            (
                &[("XDG_SESSION_TYPE", "wayland"), ("DISPLAY", ":0")][..],
                Some(DisplayServer::Wayland),
            ),
            (
                &[("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")],
                Some(DisplayServer::Wayland),
            ),
            (&[("DISPLAY", ":0")], Some(DisplayServer::X11)),
            (&[("XDG_SESSION_TYPE", "x11")], Some(DisplayServer::X11)),
            (&[("DISPLAY", "")], None),
        ] {
            assert_eq!(detect(&env(given)), server, "{given:?}");
        }
    }
}
