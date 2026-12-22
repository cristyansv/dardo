//! The language the user speaks, as an ISO 639-1 code.

/// The languages to offer, by code, in the order of their names. Any other
/// code works too.
pub const NAMES: [(&str, &str); 16] = [
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("fr", "French"),
    ("de", "German"),
    ("hi", "Hindi"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
];

/// `ES` and `pt-BR` as `es` and `pt`; empty for "", `auto` and `detect`. The
/// region only matters to the planner, which reads the language either way.
pub fn normalize(code: &str) -> Result<String, String> {
    let raw = code.trim().to_lowercase().replace('_', "-");
    if matches!(raw.as_str(), "" | "auto" | "detect") {
        return Ok(String::new());
    }
    let base = raw.split('-').next().unwrap_or("");
    if matches!(base.len(), 2 | 3) && base.bytes().all(|b| b.is_ascii_lowercase()) {
        return Ok(base.to_owned());
    }
    Err(format!(
        "unknown language {code:?}: use an ISO 639-1 code such as es, fr or pt-BR, or auto"
    ))
}

/// The language's English name, or the code itself when it is not a known one.
pub fn name(code: &str) -> &str {
    NAMES.iter().find(|(c, _)| *c == code).map_or(code, |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_language() {
        for (code, plain) in [
            ("es", "es"),
            ("ES", "es"),
            ("pt-BR", "pt"),
            ("pt_BR", "pt"),
            ("", ""),
            (" auto ", ""),
            ("yue", "yue"),
        ] {
            assert_eq!(normalize(code).as_deref(), Ok(plain));
        }
        for bad in ["spanish", "e", "3s", "español"] {
            assert!(normalize(bad).unwrap_err().contains("ISO 639-1"), "{bad}");
        }
    }

    #[test]
    fn names_what_it_knows() {
        assert_eq!((name("es"), name("sv")), ("Spanish", "sv"));
    }
}
