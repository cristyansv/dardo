//! What people say to the agent alone, in a word or two.
//!
//! A model learned from whole sentences. A word alone it takes for one that
//! begins many of them, or for letters: "envíalo" comes out as "MBL" or
//! "Yeah". So these are expected. Only those that it hears badly are here:
//! "sí", "no" and "stop" it knows, and one that is expected is also heard
//! where nobody said it.

/// In the language with this code.
pub(super) fn orders(language: &str) -> &'static [&'static str] {
    match language {
        "es" => &[
            "envíalo",
            "envía",
            "enviar",
            "mándalo",
            "dale a enviar",
            "pulsa enter",
            "pulsa intro",
            "intro",
            "borra eso",
            "cancela",
            "para",
            "espera",
        ],
        "en" => &["send it"],
        _ => &[],
    }
}
