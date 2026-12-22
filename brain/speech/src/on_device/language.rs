//! Which languages the user may be speaking, for a model that hears better
//! when it is told.

use freefall_kernel::config::Env;

use super::catalog::SpeechModel;

/// The one in the settings, else those of this computer, in the user's own
/// order. Only what the model knows. Empty: it has to find out by itself.
pub(super) fn choose(model: &SpeechModel, set: &str, env: &Env) -> Vec<&'static str> {
    let set = [set, env.get("FREEFALL_SPEECH_LANGUAGE").unwrap_or("")];
    match known(model, set.map(str::to_owned)).first() {
        Some(one) => vec![one],
        None => known(model, sys_locale::get_locales()),
    }
}

/// `tags` are such as `fr`, `fr-FR` or `fr_CA.UTF-8`.
fn known(model: &SpeechModel, tags: impl IntoIterator<Item = String>) -> Vec<&'static str> {
    let mut known = vec![];
    for tag in tags {
        let code = tag.split(['-', '_', '.']).next().unwrap_or("").to_lowercase();
        let language = model.languages.iter().find(|language| **language == code);
        known.extend(language.filter(|language| !known.contains(*language)));
    }
    known
}

#[cfg(test)]
mod tests {
    use super::super::catalog::find;
    use super::*;

    #[test]
    fn the_languages_are_the_users() {
        let cohere = find("cohere:transcribe-2-nano").unwrap();
        let of_this_computer = |tags: &[&str]| known(cohere, tags.iter().map(|tag| tag.to_string()));
        assert_eq!(of_this_computer(&["en-US", "es-US"]), ["en", "es"]);
        assert_eq!(of_this_computer(&["ca-ES", "es-ES", "en-GB", "es-MX"]), ["es", "en"]);
        assert_eq!(of_this_computer(&["", "sv_SE.UTF-8"]), [""; 0]);
        let any = choose(cohere, "", &Env::default());
        assert!(
            any.iter().all(|language| cohere.languages.contains(language)),
            "{any:?}"
        );
    }

    #[test]
    fn one_that_is_set_is_the_only_one() {
        let cohere = find("cohere:transcribe-2-nano").unwrap();
        let env: Env = [("FREEFALL_SPEECH_LANGUAGE".into(), "fr-FR".into())]
            .into_iter()
            .collect();
        assert_eq!(choose(cohere, "", &env), ["fr"]);
        assert_eq!(choose(cohere, "de", &env), ["de"]);
        // One the model does not know changes nothing.
        assert_eq!(choose(cohere, "sv", &env), ["fr"]);
        let hears_it = find("parakeet:v3").unwrap();
        assert_eq!(choose(hears_it, "de", &env), [""; 0]);
    }
}
