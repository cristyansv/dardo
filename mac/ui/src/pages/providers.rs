//! Who can think, and the key they ask for.

use freefall_app::{Provider, View, Wish};

use super::after_a_question;
use crate::own::Own;
use crate::page::{Row, button, line, secret, sentence};

/// The ones that work first.
pub fn in_order(view: &View) -> Vec<&Provider> {
    let mut providers: Vec<&Provider> = view.providers.iter().collect();
    providers.sort_by_key(|provider| provider.problem.is_some());
    providers
}

/// What stops them, in a few words.
pub fn trouble(provider: &Provider, view: &View) -> Option<&'static str> {
    match provider.problem {
        None => None,
        Some(_) if lacks_key(provider, view) => Some("needs a key"),
        Some(_) => Some("not ready"),
    }
}

/// And what to do about it. Of a missing key the place for it says enough.
pub fn advice(provider: &Provider, view: &View) -> Option<Row> {
    let problem = provider.problem.as_ref().filter(|_| !lacks_key(provider, view));
    problem.map(sentence)
}

fn lacks_key(provider: &Provider, view: &View) -> bool {
    provider.key.as_ref().is_some_and(|name| !view.keys.contains(name))
}

/// Their key, if they need one. Once it is saved nobody sees it again.
pub fn key(provider: &Provider, view: &View, own: &Own) -> Vec<Row> {
    let Some(name) = provider.key.clone() else {
        return vec![];
    };
    let new = view.new_key.as_ref().filter(|new| new.name == name);
    let came = new.map(|new| &new.came);
    let refusal = match came {
        Some(Some(Err(why))) => Some(sentence(why)),
        _ => None,
    };
    let pasted = own.key.as_ref().filter(|(of, _)| *of == name).map(|(_, key)| &**key);
    let is_saved = view.keys.contains(&name);
    let row = match pasted {
        _ if came == Some(&None) => line("Key").noted("Checking"),
        None if is_saved => saved(provider, name, own),
        _ => empty(provider, name, pasted.unwrap_or_default(), is_saved),
    };
    [Some(row), refusal].into_iter().flatten().collect()
}

fn saved(provider: &Provider, name: String, own: &Own) -> Row {
    let replace = {
        let name = name.clone();
        button("Replace", move |own| own.key = Some((name.clone(), String::new())))
    };
    let remove = format!("Remove the key of {}", provider.name);
    let remove = after_a_question(own, "Remove", remove, move |own| {
        own.wish(Wish::Key(name.clone(), None));
    });
    line("Key").noted("Saved").with(replace).with_all(remove)
}

fn empty(provider: &Provider, name: String, pasted: &str, is_saved: bool) -> Row {
    let save = |own: &mut Own| {
        // It does not stay here, whatever comes of it.
        let given = own.key.take_if(|(_, key)| !key.trim().is_empty());
        if let Some((name, key)) = given {
            own.wish(Wish::Key(name, Some(key.trim().into())));
        }
    };
    let typed = move |key, own: &mut Own| own.key = Some((name.clone(), key));
    let field = secret(pasted, "Paste it here", typed, save).named(format!("Key of {}", provider.name));
    let cancel = is_saved.then(|| button("Cancel", |own| own.key = None));
    line("Key").with(field).with(button("Save", save)).with_all(cancel)
}

#[cfg(test)]
mod tests {
    use freefall_app::NewKey;

    use super::*;
    use crate::page::Page;
    use crate::testing::samples::openai;

    const NAME: &str = "OPENAI_API_KEY";

    fn page(view: &View, own: &Own) -> Page {
        Page(key(&openai(), view, own))
    }

    fn saved() -> View {
        View {
            keys: [NAME.to_owned()].into(),
            ..View::default()
        }
    }

    fn came(came: Option<Result<(), String>>, view: View) -> View {
        let name = NAME.into();
        View {
            new_key: Some(NewKey { name, came }),
            ..view
        }
    }

    #[test]
    fn one_that_is_missing_can_be_pasted_right_there() {
        let mut own = Own::default();
        assert_eq!(trouble(&openai(), &View::default()), Some("needs a key"));
        let page = |own: &Own| page(&View::default(), own);
        assert!(page(&own).is_secret("Key of OpenAI"));
        page(&own).press("Save", &mut own);
        assert!(own.todo.is_empty(), "there is nothing to save");
        page(&own).write("Key of OpenAI", " sk-test ", &mut own);
        page(&own).press("Save", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Key(name, Some(key))] if name == NAME && key == "sk-test"));
        assert_eq!(own.key, None, "it does not stay here");
        // Return saves it too.
        page(&own).write("Key of OpenAI", "sk-test", &mut own);
        page(&own).enter("Key of OpenAI", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Key(..)]));
    }

    #[test]
    fn it_says_what_came_of_it() {
        let own = Own::default();
        let words = |view: &View| page(view, &own).words().join(", ");
        assert_eq!(words(&came(None, View::default())), "Key, Checking");
        let refused = came(Some(Err("OpenAI does not know this key.".into())), View::default());
        assert_eq!(words(&refused), "Key, OpenAI does not know this key.");
        assert!(page(&refused, &own).has("Key of OpenAI"), "they can paste another one");
        assert_eq!(words(&came(Some(Ok(())), saved())), "Key, Saved");
        // It is about the key of somebody else.
        let mut other = came(None, saved());
        other.new_key.as_mut().unwrap().name = "GEMINI_API_KEY".into();
        assert_eq!(words(&other), "Key, Saved");
    }

    #[test]
    fn a_saved_one_can_be_replaced_or_removed() {
        let mut own = Own::default();
        let page = |own: &Own| page(&saved(), own);
        assert!(!page(&own).has("Key of OpenAI"));
        page(&own).press("Replace", &mut own);
        assert!(page(&own).has("Key of OpenAI"));
        page(&own).press("Cancel", &mut own);
        assert!(!page(&own).has("Key of OpenAI"));

        page(&own).press("Remove the key of OpenAI", &mut own);
        assert!(own.todo.is_empty(), "it asks first");
        page(&own).press("Keep", &mut own);
        assert!(page(&own).has("Remove the key of OpenAI"));
        page(&own).press("Remove the key of OpenAI", &mut own);
        page(&own).press("Yes, remove", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Key(name, None)] if name == NAME));
    }

    #[test]
    fn whoever_needs_none_has_no_place_for_one() {
        let claude = Provider { key: None, ..openai() };
        assert!(key(&claude, &View::default(), &Own::default()).is_empty());
        assert_eq!(trouble(&claude, &View::default()), Some("not ready"));
    }
}
