//! `freefall models`: the public models of a router, with no key sent.

use freefall_http::Http;
use freefall_kernel::config::Env;
use freefall_models::catalog::{Catalog, Listed, Vendor, load};
use serde_json::json;

use crate::args::Models;
use crate::{Failure, runtime, tell};

pub fn run(args: Models, env: Env) -> Result<(), Failure> {
    let vendor: Vendor = args.vendor.parse()?;
    let config = args.settings.load(env)?;
    let loaded = runtime::run(async { load(vendor, &config, &Http::new(), args.refresh).await })?;
    let Some(loaded) = loaded else { return Ok(()) };
    let mut catalog = loaded.map_err(|e| Failure::Other(e.to_string()))?;
    let all = catalog.models.len();
    catalog.keep(args.vision, args.tools);
    if args.json {
        tell(json!(catalog));
        return Ok(());
    }
    for line in lines(&catalog, all, args.vision, args.tools) {
        tell(line);
    }
    Ok(())
}

/// `all`: how many there are, also those that lack what was asked for.
fn lines(catalog: &Catalog, all: usize, vision: bool, tools: bool) -> Vec<String> {
    let vendor = catalog.vendor.as_str();
    let that = match (vision, tools) {
        (true, true) => " that take images and call tools",
        (true, false) => " that take images",
        (false, true) => " that call tools",
        (false, false) => "",
    };
    let (kept, date, source) = (catalog.models.len(), catalog.date(), &catalog.source);
    let mut lines = vec![format!(
        "{vendor} models{that}: {kept} of {all} (catalog from {date}, {source})"
    )];
    lines.extend(catalog.models.iter().map(|model| line(vendor, model)));
    if !(vision && tools) {
        lines.push(format!(
            "Freefall needs both: freefall models --vendor {vendor} --vision --tools"
        ));
    }
    lines
}

fn line(vendor: &str, model: &Listed) -> String {
    let can = match (model.vision, model.tools) {
        (true, true) => "images,tools",
        (true, false) => "images",
        (false, true) => "tools",
        (false, false) => "-",
    };
    let tested = if model.tested { "  tested with Freefall" } else { "" };
    let line = format!("  {vendor}:{:<48} {can:<13}{tested}", model.id);
    line.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use freefall_models::catalog::Vendor;

    use super::*;

    fn listed(id: &str, vision: bool, tools: bool, tested: bool) -> Listed {
        Listed {
            id: id.into(),
            name: id.into(),
            vision,
            tools,
            context: 1,
            tested,
        }
    }

    fn catalog(models: Vec<Listed>) -> Catalog {
        Catalog {
            vendor: Vendor::OpenRouter,
            fetched_at: 1_800_000_000.0,
            source: "cache".into(),
            models,
        }
    }

    #[test]
    fn a_line_for_each_model_says_what_it_can() {
        let models = vec![
            listed("a/sees", true, true, true),
            listed("a/reads", false, false, false),
            listed("a/draws", true, false, false),
        ];
        assert_eq!(
            lines(&catalog(models), 5, false, false),
            [
                "openrouter models: 3 of 5 (catalog from 2027-01-15 08:00 UTC, cache)",
                "  openrouter:a/sees                                           images,tools   tested with Freefall",
                "  openrouter:a/reads                                          -",
                "  openrouter:a/draws                                          images",
                "Freefall needs both: freefall models --vendor openrouter --vision --tools",
            ]
        );
    }

    #[test]
    fn it_says_what_was_asked_for() {
        let first = |vision, tools| lines(&catalog(vec![]), 2, vision, tools).remove(0);
        for (vision, tools, words) in [
            (true, true, "openrouter models that take images and call tools: 0 of 2 "),
            (true, false, "openrouter models that take images: 0 of 2 "),
            (false, true, "openrouter models that call tools: 0 of 2 "),
        ] {
            assert!(first(vision, tools).starts_with(words), "{}", first(vision, tools));
        }
        assert_eq!(lines(&catalog(vec![]), 2, true, true).len(), 1);
    }
}
