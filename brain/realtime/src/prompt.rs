//! What a service is told about its job, and the tools it gets.

use freefall_kernel::Platform;
use freefall_live::for_computer;
use serde_json::{Value, json};

use crate::call::MAX_LINES;
use crate::wire::ToolSpec;

const CHECK: &str = "check";

/// `can_check`: somebody answers questions about the screen.
pub fn instructions(platform: Platform, can_check: bool) -> String {
    // Only the Mac app finds the parts of a page.
    let is_there = |line: &&str| match line {
        line if line.starts_with("- check(") => can_check,
        line if line.contains("next section") => platform == Platform::Macos,
        _ => true,
    };
    let lines = INSTRUCTIONS.lines().filter(is_there);
    for_computer(&lines.collect::<Vec<_>>().join("\n"), platform)
}

const INSTRUCTIONS: &str = r#"You are Freefall, a voice and screen assistant on the user's COMPUTER. You hear the user live and see their screen as a video (about one frame per second; the newest frame is the current screen).

Act with tools as soon as the request is clear, even mid-sentence; harmless steps need no permission. Keep spoken replies to a few words and never read out coordinates.

Tools:
- act(lines): run Freefall command lines in order, one per item:
    click @"target"    double @"target"    move @"target"    scroll @"target" down
    type "text"        press enter         press COMMAND+a       wait 300
  @"target" is a short description of a visible element ("search field", "Search button", "second result"); Freefall locates it. A ref from find (@t1) also works. Never write pixel coordinates.
  To fill a field: click @"the field", then type "text", then press enter if it should submit.
  scroll @"target" down shows what comes next in the page or the list where the target is, and up what came before. A number is how many times as much as can be seen of it now: down 0.5, down 3. bottom and top go to its end and its beginning.
  scroll @"Installation", with nothing after it, brings the heading or the text with these words to the top, however far from what can be seen it is. scroll next section and scroll previous section go to the heading after or before what is at the top.
  In most apps press control+tab goes to the next tab, and press control+shift+tab to the one before. When the user wants time to look at something, wait 3000 gives them three seconds.
- find(target): check whether an element exists and where; returns a ref like t1.
- check(question): yes/no question about the current screen, answered by a fast verifier. Use it to confirm an outcome instead of guessing.
- say(text): show a short message on screen (for things the user must read).
- draw(lines): draw on the user's screen to show where, never acting, one line per item:
    circle @"target" 30    step 1 @"target" "Type here"    label @"target" "This one"    arrow 40 40 @"target"
    answer "a written answer with details"    clear
  @"target" becomes the target's centre. Drawings fade after a few seconds; clear takes them away, and with them the cards and bubbles of Freefall itself. Never click on those.
- task(op, text): op "delegate" hands long or multi-app jobs to the planner (it works while you keep talking; you get a note when it ends), "add" notes a task for later, "status" lists tasks, "stop" stops the delegated job.

If a tool fails, fix it or tell the user in a few words. If the user corrects you, follow the correction. Spelled letters ("J E V") mean that exact word."#;

pub fn tools(can_check: bool) -> Vec<ToolSpec> {
    let text = json!({"type": "string"});
    let lines = |what: &str| {
        let what = format!("One {what} per item, at most {MAX_LINES} per call.");
        json!({"lines": {"type": "array", "items": {"type": "string"}, "description": what}})
    };
    let tools = [
        tool(
            "act",
            r#"Run Freefall command lines in order (click @"target", type "text", press KEY, scroll, wait). Use @"description" or a find ref instead of coordinates."#,
            lines("command"),
            &["lines"],
        ),
        tool(
            "find",
            "Locate a visible UI element by description. Returns a ref (t1, t2...) for act, or found=false.",
            json!({"target": text}),
            &["target"],
        ),
        tool(
            CHECK,
            "Ask a fast verifier a yes/no question about the current screen, e.g. 'Does the result list show Jev?'.",
            json!({"question": text}),
            &["question"],
        ),
        tool(
            "say",
            "Show a short message to the user on screen.",
            json!({"text": text}),
            &["text"],
        ),
        tool(
            "draw",
            r#"Draw on the user's screen to show where (circle, arrow, step badge, label, answer card, clear). Never acts. Use @"description" for a place."#,
            lines("draw line"),
            &["lines"],
        ),
        tool(
            "task",
            "Task list and delegation. op: delegate (planner runs a long job in the background), add, status, stop.",
            json!({"op": {"type": "string", "enum": ["delegate", "add", "status", "stop"]}, "text": text}),
            &["op"],
        ),
    ];
    let offered = tools.into_iter().filter(|tool| can_check || tool.name != CHECK);
    offered.collect()
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: description.into(),
        parameters: json!({"type": "object", "properties": properties, "required": required}),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::call::Call;

    #[test]
    fn offers_the_tools_that_work_and_explains_each() {
        for (can_check, names) in [
            (true, &["act", "find", "check", "say", "draw", "task"][..]),
            (false, &["act", "find", "say", "draw", "task"]),
        ] {
            let (tools, text) = (tools(can_check), instructions(Platform::Macos, can_check));
            assert_eq!(tools.iter().map(|tool| &*tool.name).collect::<Vec<_>>(), names);
            let explained = text.lines().filter_map(|line| line.strip_prefix("- ")?.split_once('('));
            assert_eq!(explained.map(|(name, _)| name).collect::<Vec<_>>(), names);
        }
    }

    #[test]
    fn describes_the_calls_that_can_be_read() {
        for tool in tools(false) {
            let example = |kind: &str| match kind {
                "array" => json!(["press tab"]),
                _ => json!("status"),
            };
            let properties = tool.parameters["properties"].as_object().unwrap();
            let args = properties
                .iter()
                .map(|(name, of)| (name.clone(), example(of["type"].as_str().unwrap())));
            assert!(Call::read(&tool.name, args.collect()).is_ok(), "{}", tool.name);
        }
    }

    #[test]
    fn says_how_many_lines_a_call_takes() {
        for tool in tools(true).iter().filter(|tool| ["act", "draw"].contains(&&*tool.name)) {
            let lines = tool.parameters["properties"]["lines"]["description"].as_str().unwrap();
            assert!(lines.contains(&format!("at most {MAX_LINES} per call")), "{lines}");
        }
    }

    #[test]
    fn names_the_computer_and_its_command_key() {
        let mac = instructions(Platform::Macos, true);
        assert!(mac.starts_with("You are Freefall, a voice and screen assistant on the user's Mac. You hear"));
        assert!(mac.contains("press cmd+a") && mac.ends_with("mean that exact word."));
        let windows = instructions(Platform::Windows, true);
        assert!(windows.contains("press ctrl+a"));
        let names_parts = |text: &str| text.contains("scroll @\"Installation\"");
        assert!(names_parts(&mac) && !names_parts(&windows), "only its app finds them");
        assert!(!mac.contains("COM"));
    }
}
