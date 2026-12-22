//! Who thinks, and with which key.

use freefall_app::{Provider, View};
use freefall_kernel::split_spec;

use crate::own::Own;
use crate::page::{Page, Row, button, choice, field, label, line};
use crate::pages::providers;

pub fn page(view: &View, own: &Own) -> Page {
    let model = view.settings.model.as_ref().unwrap_or(&view.model);
    let (vendor, model) = split_spec(model);
    let vendor = own.model.as_ref().map_or(vendor, |(vendor, _)| vendor.clone());
    let mut rows = vec![whose(view, &vendor)];
    if let Some(provider) = view.providers.iter().find(|one| one.vendor == vendor) {
        rows.push(which(provider, model, own));
        if let Some((_, written)) = &own.model {
            rows.push(another(provider, written));
        }
        rows.extend(providers::advice(provider, view));
        rows.extend(providers::key(provider, view, own));
    }
    rows.extend(view.remarks.iter().map(|remark| label(remark).wrapped()));
    Page(rows)
}

fn whose(view: &View, chosen: &String) -> Row {
    let row = line("Whose model");
    if view.providers.is_empty() {
        return row.noted("Looking");
    }
    let all = providers::in_order(view);
    let best: Vec<_> = all
        .iter()
        .map(|provider| (provider.vendor.clone(), provider.models.first().cloned()))
        .collect();
    let named = |provider: &&Provider| {
        let name = match providers::trouble(provider, view) {
            None => provider.name.clone(),
            Some(trouble) => format!("{} ({trouble})", provider.name),
        };
        (provider.vendor.clone(), name)
    };
    row.with(choice(all.iter().map(named).collect(), chosen, move |vendor, own| {
        let model = best
            .iter()
            .find(|(of, _)| of == vendor)
            .and_then(|(_, model)| model.clone());
        match model {
            Some(model) => think_with(vendor, &model, own),
            // They have to write its name first.
            None => own.model = Some((vendor.clone(), String::new())),
        }
    }))
}

fn which(provider: &Provider, now: &str, own: &Own) -> Row {
    let mut models = provider.models.clone();
    let is_written = own.model.is_some();
    if !is_written && !now.is_empty() && !models.iter().any(|model| model == now) {
        models.push(now.into());
    }
    let named = models.into_iter().map(|model| (Some(model.clone()), model));
    let options = named.chain([(None, "Another one".into())]).collect();
    let now = (!is_written).then(|| now.to_owned());
    let vendor = provider.vendor.clone();
    line("Model").with(choice(options, &now, move |model, own| match model {
        Some(model) => think_with(&vendor, model, own),
        None => own.model = Some((vendor.clone(), String::new())),
    }))
}

fn another(provider: &Provider, written: &str) -> Row {
    let vendor = provider.vendor.clone();
    let typed = move |name, own: &mut Own| own.model = Some((vendor.clone(), name));
    let think = |own: &mut Own| {
        let written = own.model.take_if(|(_, name)| !name.trim().is_empty());
        if let Some((vendor, name)) = written {
            think_with(&vendor, name.trim(), own);
        }
    };
    let name = field(written, "", typed, think);
    line("Name of the model").with(name).with(button("Use it", think))
}

fn think_with(vendor: &str, model: &str, own: &mut Own) {
    own.model = None;
    let model = Some(format!("{vendor}:{model}"));
    own.change(move |settings| settings.model = model);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::Settings;

    use super::*;
    use crate::testing::samples::{claude, openai};

    fn with(model: &str) -> View {
        View {
            settings: Arc::new(Settings {
                model: Some(model.into()),
                ..Settings::default()
            }),
            model: "claude-code:claude-opus-5-6".into(),
            providers: vec![openai(), claude()],
            ..View::default()
        }
    }

    fn model(own: &mut Own) -> String {
        own.changed(&Settings::default()).model.unwrap()
    }

    #[test]
    fn whoever_works_comes_first() {
        let first = View {
            settings: Arc::default(),
            ..with("")
        };
        let page = page(&first, &Own::default());
        // Nobody chose one, so it is the one that thinks now.
        assert_eq!(
            page.options("Whose model"),
            (vec!["Claude", "OpenAI (needs a key)"], Some("Claude"))
        );
        assert_eq!(page.options("Model").1, Some("claude-opus-5-6"));
    }

    #[test]
    fn somebody_else_begins_with_their_best_model() {
        let mut own = Own::default();
        let page = page(&with("claude-code:claude-haiku-5"), &own);
        assert_eq!(page.options("Model").1, Some("claude-haiku-5"));
        page.choose("Whose model", "OpenAI (needs a key)", &mut own);
        assert_eq!(model(&mut own), "openai:gpt-6-luna");
        page.choose("Model", "claude-opus-5-6", &mut own);
        assert_eq!(model(&mut own), "claude-code:claude-opus-5-6");
    }

    #[test]
    fn a_model_that_is_not_in_the_list_can_be_written() {
        let mut own = Own::default();
        let view = with("openai:gpt-5-old");
        assert_eq!(
            page(&view, &own).options("Model"),
            (vec!["gpt-6-luna", "gpt-5-old", "Another one"], Some("gpt-5-old"))
        );
        page(&view, &own).choose("Model", "Another one", &mut own);
        let writes = page(&view, &own);
        assert_eq!(writes.options("Model").1, Some("Another one"));
        writes.enter("Name of the model", &mut own);
        assert!(own.todo.is_empty(), "it has no name yet");
        writes.write("Name of the model", " gpt-7 ", &mut own);
        page(&view, &own).press("Use it", &mut own);
        assert_eq!(model(&mut own), "openai:gpt-7");
        assert!(!page(&view, &own).has("Name of the model"));
    }

    #[test]
    fn whoever_has_no_list_gets_a_name_first() {
        let mut own = Own::default();
        let mut view = with("claude-code:claude-opus-5-6");
        view.providers.push(Provider {
            vendor: "ollama".into(),
            name: "Ollama".into(),
            models: vec![],
            key: None,
            problem: None,
        });
        page(&view, &own).choose("Whose model", "Ollama", &mut own);
        assert!(own.todo.is_empty());
        let writes = page(&view, &own);
        assert_eq!(writes.options("Whose model").1, Some("Ollama"));
        writes.write("Name of the model", "qwen3-vl:4b", &mut own);
        page(&view, &own).enter("Name of the model", &mut own);
        assert_eq!(model(&mut own), "ollama:qwen3-vl:4b");
    }

    #[test]
    fn what_is_wrong_is_told_once() {
        let mut view = with("claude-code:claude-opus-5-6");
        view.providers[1].problem = Some("Claude Code is not signed in.".into());
        view.remarks = vec!["Live with Gemini has no key, using Claude Code".into()];
        let words = |view: &View| page(view, &Own::default()).words().join("\n");
        let said = words(&view);
        assert!(
            said.contains("Claude Code is not signed in.") && said.contains("Live with Gemini has no key"),
            "{said}"
        );
        assert!(
            page(&view, &Own::default())
                .options("Whose model")
                .0
                .contains(&"Claude (not ready)")
        );
        // The place for its key says it already.
        assert!(!words(&with("openai:gpt-6-luna")).contains("No key for OpenAI"));
    }

    #[test]
    fn it_waits_until_everybody_was_asked() {
        let view = View {
            providers: vec![],
            ..with("openai:gpt-6-luna")
        };
        assert_eq!(page(&view, &Own::default()).words(), ["Whose model", "Looking"]);
    }
}
