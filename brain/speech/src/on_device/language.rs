//! Which language to tell a model that must be told.

use freefall_kernel::config::Env;

use super::catalog::SpeechModel;

/// The one in the settings, else the first of the user's own that the model
/// knows, else the model's first. Empty for a model that hears it.
pub(super) fn choose(model: &SpeechModel, set: &str, env: &Env) -> &'static str {
    first_known(
        model,
        [set.to_owned(), env.get("FREEFALL_SPEECH_LANGUAGE").unwrap_or("").into()],
    )
    .or_else(|| first_known(model, sys_locale::get_locales()))
    .or(model.languages.first())
    .unwrap_or(&"")
}

/// `wanted` are tags such as `fr`, `fr-FR` or `fr_CA.UTF-8`.
fn first_known(model: &SpeechModel, wanted: impl IntoIterator<Item = String>) -> Option<&'static &'static str> {
    wanted.into_iter().find_map(|tag| {
        let code = tag.split(['-', '_', '.']).next().unwrap_or("").to_lowercase();
        model.languages.iter().find(|known| **known == code)
    })
}

#[cfg(test)]
mod tests {
    use super::super::catalog::find;
    use super::*;

    #[test]
    fn the_language_is_the_users() {
        let cohere = find("cohere:transcribe-2-nano").unwrap();
        let env: Env = [("FREEFALL_SPEECH_LANGUAGE".into(), "fr-FR".into())]
            .into_iter()
            .collect();
        assert_eq!(choose(cohere, "", &env), "fr");
        assert_eq!(choose(cohere, "de", &env), "de");
        // One the model does not know changes nothing.
        assert_eq!(choose(cohere, "sv", &env), "fr");
        let prefer = |tags: &[&str]| first_known(cohere, tags.iter().map(|t| t.to_string())).copied();
        assert_eq!(prefer(&["ca-ES", "es-ES", "en-GB"]), Some("es"));
        assert_eq!(prefer(&["", "sv_SE.UTF-8"]), None);
        // Whatever this computer is set to, it is one the model knows.
        assert!(cohere.languages.contains(&choose(cohere, "", &Env::default())));
        assert_eq!(choose(find("parakeet:v3").unwrap(), "de", &env), "");
    }
}
