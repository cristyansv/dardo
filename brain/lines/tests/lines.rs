//! The language of the lines, by example.

use freefall_lines::keys::KEYS;
use freefall_lines::testing::{element, listed};
use freefall_lines::{Area, Command, Element, Elements, Grammar, Hold, Scale, Verb, is_verb, verb_of};

/// #1 is a field, #2 a button, #3 a disabled button and #4 a button without a name of its own.
fn elements() -> Elements {
    listed([
        element("AXTextField", "Search"),
        element("AXButton", "Send"),
        Element {
            is_disabled: true,
            ..element("AXButton", "Archive")
        },
        Element {
            ancestor: "Message".into(),
            ..element("AXButton", "")
        },
    ])
}

/// The line as this program writes it, why it is refused, or "prose".
fn told(grammar: Grammar, line: &str) -> String {
    let read = grammar.read(line);
    let is_known = verb_of(line).is_some_and(|verb| is_verb(&verb));
    assert!(is_known || read.is_none(), "{line}");
    match read {
        None => "prose".into(),
        Some(Err(no)) => format!("no: {}", no.reason),
        Some(Ok(command)) => {
            let again = grammar.read(&command.to_string());
            let same = |again: Command| again.verb == command.verb;
            // The grid is read once: what is written then are pixels.
            let is_grid = matches!(grammar.scale, Scale::Grid(..));
            assert!(
                is_grid || again.is_some_and(|again| again.is_ok_and(same)),
                "{line}: {command}"
            );
            command.to_string()
        }
    }
}

fn check(examples: &[(&str, &str)]) {
    let elements = elements();
    let grammar = Grammar {
        scale: Scale::Pixels(1280, 800),
        elements: Some(&elements),
        windows: false,
    };
    for (line, expected) in examples {
        assert_eq!(told(grammar, line), *expected, "{line}");
    }
}

#[test]
fn a_model_has_its_own_ways_to_write_a_line() {
    check(&[
        ("click 10 20", "click 10 20"),
        ("  - click 10, 20 ", "click 10 20"),
        ("2. click 10 20", "click 10 20"),
        ("- `click 10 20`", "click 10 20"),
        ("click(10, 20)", "click 10 20"),
        ("CLICK 10.6 20", "click 11 20"),
        ("click 10 20 x2 right", "click 10 20 right x2"),
        ("rightclick 10 20", "click 10 20 right"),
        ("dblclick 10 20", "double 10 20"),
        ("hover 10 20", "move 10 20"),
        ("type “hi” ", "type \"hi\""),
        ("type: hi there", "type \"hi there\""),
        ("write 'it is \"so\"'", "type \"it is \\\"so\\\"\""),
        ("hotkey ctrl + alt + Delete", "press control+option+backspace"),
        ("sleep 300", "wait 300"),
        ("finish \"Sent\"", "done \"Sent\""),
    ]);
}

#[test]
fn a_line_acts() {
    check(&[
        ("move 0 799", "move 0 799"),
        ("double 5 6", "double 5 6"),
        ("click 5 6 middle x3", "click 5 6 middle x3"),
        ("drag 1 2 3 4", "drag 1 2 3 4"),
        ("scroll 5 6 0 -300", "scroll 5 6 0 -300"),
        ("type \"a\\nb\"", "type \"a\\nb\""),
        ("press cmd+shift+t", "press cmd+shift+t"),
        ("press return now", "press return"),
        ("hold shift", "hold shift"),
        ("hold mouse left", "hold mouse"),
        ("release mouse right", "release mouse right"),
        ("release all", "release all"),
        ("open \"Google Chrome\"", "open \"Google Chrome\""),
        ("open https://example.org/a", "open \"https://example.org/a\""),
        ("tab \"✳ audio | 120×40\"", "tab \"✳ audio | 120×40\""),
        ("Tab \"Audio\"", "tab \"Audio\""),
        ("tab Audio", "tab \"Audio\""),
        ("tab 3", "tab 3"),
        ("tab last", "tab last"),
        ("tab \"last\"", "tab \"last\""),
        ("tab \"3\"", "tab \"3\""),
        ("cancel", "cancel"),
        ("cancel any", "cancel any"),
        ("copy 10 20 300 200", "copy 10 20 300 200"),
        ("wait 0", "wait 0"),
        ("inspect -8 -4 20 14", "inspect -8 -4 20 14"),
        ("say Done with it", "say \"Done with it\""),
        ("done", "done \"\""),
        ("note \"x\"", "note \"x\""),
        ("task add \"Buy milk\"", "task add \"Buy milk\""),
        ("task activate \"2\"", "task activate 2"),
        ("task done 2", "task done 2"),
    ]);
}

const NO_NAME: &str = "no: tab needs the name of a tab or a window (1-200 printable chars); the key is press tab";

const NO_NUMBER: &str = "no: tab needs a name in quotes, or the number of a tab of the terminal";

const NO_REACH: &str = "no: scroll needs X Y and how far: down, up, down 2 (pages), top, bottom, next section, \
                        \"words to go to\" or DX DY (pixels)";

#[test]
fn a_scroll_goes_by_pages_or_by_pixels() {
    check(&[
        ("scroll 5 6 down", "scroll 5 6 down"),
        ("scroll 5, 6, Down 1", "scroll 5 6 down"),
        ("scroll 5 6 up 2 pages", "scroll 5 6 up 2"),
        ("scroll(5, 6, down, 0.333)", "scroll 5 6 down 0.33"),
        ("scroll 5 6 0 -300", "scroll 5 6 0 -300"),
        ("scroll 5 6 0, 31 slowly", "scroll 5 6 0 31"),
    ]);
}

#[test]
fn a_model_that_scrolls_by_a_few_means_steps_and_not_pixels() {
    check(&[
        ("scroll 5 6 0 5", "scroll 5 6 0 600"),
        ("scroll 5 6 0 -1", "scroll 5 6 0 -120"),
        ("scroll 5 6 -2 30", "scroll 5 6 -240 3600"),
    ]);
}

#[test]
fn a_scroll_goes_to_a_place_of_the_page() {
    check(&[
        ("scroll 5 6 top", "scroll 5 6 top"),
        ("scroll down to the bottom", "scroll 640 400 bottom"),
        ("scroll 5 6 end", "scroll 5 6 bottom"),
        ("scroll 5 6 next section", "scroll 5 6 next section"),
        ("scroll next", "scroll 640 400 next section"),
        ("scroll to the previous heading", "scroll 640 400 previous section"),
        ("scroll 5 6 \"Get  started\"", "scroll 5 6 \"Get started\""),
        ("scroll to 'Usage'", "scroll 640 400 \"Usage\""),
        ("scroll 5 6 down to @\"Usage\"", "scroll 5 6 \"Usage\""),
        ("scroll @\"Usage|Uso\"", "scroll 640 400 \"Usage|Uso\""),
        ("scroll @t1", NO_REACH),
        ("scroll \"\"", NO_REACH),
        ("scroll to the bottom of the page", NO_REACH),
    ]);
}

#[test]
fn a_scroll_without_a_place_is_in_the_middle() {
    check(&[
        ("scroll down", "scroll 640 400 down"),
        ("scroll up 0.5", "scroll 640 400 up 0.5"),
        ("Scroll down", "prose"),
        ("Scroll down to see more", "prose"),
        ("scroll down to see more", NO_REACH),
    ]);
    let grid = Grammar {
        scale: Scale::Grid(1280, 800),
        ..Grammar::default()
    };
    assert_eq!(told(grid, "scroll down"), "scroll 640 400 down");
    assert_eq!(
        told(Grammar::default(), "scroll down"),
        NO_REACH,
        "of a picture nobody has"
    );
}

#[test]
fn a_line_names_an_element_by_its_number() {
    check(&[
        ("press #2", "press #2"),
        ("click #2", "press #2"),
        ("focus #3", "focus #3"),
        ("type #1 \"hi\"", "type #1 \"hi\""),
        ("type #1: \"hi\"", "type #1 \"hi\""),
        ("point #2 \"This one\"", "point #2 \"This one\""),
        ("box #2 \"Here\"", "box #2 \"Here\""),
        ("press #3", "no: element #3 is disabled"),
        ("press #9", "no: no element #9 in the table"),
        ("press #Send", "no: press needs #N (an element id from the table)"),
        ("focus 10 20", "no: focus needs #N (an element id from the table)"),
        ("focus #1 now", "no: focus #N takes no options"),
        ("type #1 hi", "no: type #N needs quoted text: type #N \"text\""),
        ("line #1", "no: line takes coordinates, not #N"),
        ("circle #1 40", "no: unknown circle option '40'"),
        (
            "rightclick #2",
            "no: press #N takes no options; use coordinates for right or multiple clicks",
        ),
    ]);
    let none = Grammar::default();
    assert_eq!(
        told(none, "press #2"),
        "no: no element table this turn; use coordinates"
    );
}

#[test]
fn a_line_draws() {
    check(&[
        ("box 10 20 300 40", "box 10 20 300 40"),
        (
            "rect 10 20 300 40 \"Here\" @a keep red",
            "box 10 20 300 40 \"Here\" @a color=red keep",
        ),
        (
            "highlight 10 20 30 40 color=#FF8800",
            "highlight 10 20 30 40 color=#ff8800",
        ),
        ("oval 10 20 30 40 width=4", "ellipse 10 20 30 40 width=4"),
        ("circle 10 20 5", "circle 10 20 5"),
        ("line 1 2 3 4", "line 1 2 3 4"),
        ("arrow 1 2 3 4 \"there\" straight", "arrow 1 2 3 4 \"there\" straight"),
        ("stroke 1 1 5 5 9 1", "stroke 1 1 5 5 9 1"),
        ("pen 10 10 5 0 -5 5 speed=slow", "pen 10 10 5 0 -5 5 speed=300"),
        ("marker 10 10 50 0", "marker 10 10 50 0"),
        ("step 3 10 10 \"Then this\"", "step 3 10 10 \"Then this\""),
        (
            "label 10 10 \"Here\" icon=star.fill",
            "label 10 10 \"Here\" icon=star.fill",
        ),
        ("text 10 10 \"Words\"", "text 10 10 \"Words\""),
        ("callout 10 10 \"One\\nTwo\"", "card 10 10 \"One\\nTwo\""),
        ("answer \"## Steps\\n1. Open it\"", "answer \"## Steps\\n1. Open it\""),
        (
            "answer It's in the \"File\" menu",
            "answer \"It's in the \\\"File\\\" menu\"",
        ),
        ("answer 10 10 \"Here\"", "answer 10 10 \"Here\""),
        ("erase @a", "erase @a"),
        ("erase 1 2 3 4", "erase 1 2 3 4"),
        ("clear", "clear"),
        ("point 10 20 \"the menu\"", "point 10 20 \"the menu\""),
        ("point 10 20", "point 10 20"),
    ]);
}

#[test]
fn a_wrong_line_says_what_is_wrong() {
    check(&[
        ("click 1280 5", "no: point 1280,5 outside screenshot"),
        ("click 10", "no: click needs X Y"),
        ("click 10 20 sideways", "no: unknown click option 'sideways'"),
        ("drag 1 2 3", "no: drag needs X1 Y1 X2 Y2"),
        ("scroll 1 2 3", NO_REACH),
        ("scroll 1 2", NO_REACH),
        ("scroll 1 2 there", NO_REACH),
        ("scroll 1 2 down 0", NO_REACH),
        ("scroll 1 2 down 51", NO_REACH),
        ("scroll 1 2 down a lot", NO_REACH),
        ("scroll 5000 2 down", "no: point 5000,2 outside screenshot"),
        ("copy 1 2 3 200", "no: copy needs W and H of at least 8"),
        ("copy 5000 2 30 200", "no: point 5000,2 outside screenshot"),
        ("inspect 1 2 0 4", "no: inspect needs positive W H"),
        ("type \"\"", "no: type needs text"),
        ("type \"half", "no: unterminated quoted string"),
        ("press", "no: press needs KEY[+KEY]"),
        ("press cmd+nope", "no: unknown key in 'cmd+nope'"),
        ("hold nope", "no: unknown key 'nope'"),
        ("hold mouse sideways", "no: unknown mouse button 'sideways'"),
        (
            "open \"\"",
            "no: open needs an app, folder or link (1-200 printable chars)",
        ),
        (
            "open \"file:///etc\"",
            "no: open_scheme_refused: use an HTTP or HTTPS link or a mailto draft",
        ),
        ("tab", NO_NAME),
        ("tab 0", NO_NUMBER),
        ("tab 1000", NO_NUMBER),
        ("tab 2 of the terminal", NO_NUMBER),
        ("tab \" \"", NO_NAME),
        ("tab \"a\\nb\"", NO_NAME),
        ("wait", "no: wait needs MS"),
        ("wait 10001", "no: wait must be 0-10000 ms"),
        ("task add", "no: task add needs text"),
        ("task done x", "no: task done needs a numeric ID"),
        ("task drop 1", "no: task needs add|activate|done"),
        ("point \"here\"", "no: point needs X Y: point X Y \"label\""),
        (
            "point 1 2 here",
            "no: point X Y takes an optional quoted label: point X Y \"label\"",
        ),
    ]);
    let long = format!("type \"{}\"", "x".repeat(2001));
    assert_eq!(told(Grammar::default(), &long), "no: type text longer than 2000 chars");
}

#[test]
fn a_wrong_drawing_says_what_is_wrong() {
    check(&[
        ("box 1 2 3", "no: box needs X Y W H or #N"),
        ("box 1 2 0 4", "no: box needs positive W H"),
        ("box 1200 2 100 4", "no: box 1200,2 100x4 runs outside screenshot"),
        ("circle 1 2 0", "no: circle needs a positive R"),
        ("circle 1 2 1281", "no: circle R larger than the screenshot"),
        ("line 1 2 1 2", "no: line needs two different points"),
        ("line 1 2 3 4 \"x\"", "no: line takes no text"),
        ("pen 1 2 0 0", "no: pen needs a path longer than one pixel"),
        ("pen 1 2 -5 0", "no: point -4,2 outside screenshot"),
        ("pen 1 2 3", "no: pen needs X Y then 1-64 moves DX DY"),
        ("pen 1 2 3 4 speed=9", "no: speed must be slow, normal, fast or 50-4000"),
        ("stroke 1 1", "no: stroke needs 2-48 points: X1 Y1 X2 Y2 ..."),
        ("step 0 5 5", "no: step number must be 1-99"),
        ("step \"One\"", "no: step needs K X Y or K #N"),
        ("label 1 2", "no: label needs X Y \"text\" or #N \"text\""),
        ("answer", "prose"),
        ("answer \"\"", "no: answer needs text"),
        ("box 1 2 3 4 blurry", "no: unknown box option 'blurry'"),
        ("box 1 2 3 4 @no!", "no: bad id '@no!': 1-24 letters, digits, - or _"),
        ("box 1 2 3 4 width=30", "no: width must be 1-24"),
        (
            "box 1 2 3 4 color=beige",
            "no: unknown color 'beige': use a name (red, orange, yellow, green, mint, teal...) or #RRGGBB",
        ),
        (
            "box 1 2 3 4 color=#ff000010",
            "no: color '#ff000010' is nearly invisible: alpha at least 40",
        ),
        (
            "label 1 2 \"x\" icon=apple.logo",
            "no: icon 'apple.logo' is not allowed: a drawing never wears the system's marks",
        ),
        (
            "label 1 2 \"Enter your password\"",
            "no: label text asks for a password or code: Freefall never asks for one on screen",
        ),
        ("card 1 2 \"a\u{7}b\"", "no: card text has control characters"),
        ("erase 1 2 3", "no: erase needs @id or X Y W H"),
    ]);
}

#[test]
fn what_only_talks_is_no_line() {
    for line in [
        "",
        "```",
        "I will click Save.",
        "Click the button",
        "click the button",
        "Type the query into the field",
        "Open the menu",
        "Tab to the next field",
        "Point at it",
        "Label the field",
        "label it's",
        "box office",
        "Clear the field",
        "clear the field",
        "cancel the order",
        "Cancel any order",
        "Erase it",
        "42",
    ] {
        check(&[(line, "prose")]);
    }
    // A capital alone does not make it prose.
    check(&[
        ("Type \"hi\"", "type \"hi\""),
        ("Click 10 20", "click 10 20"),
        ("Press #2", "press #2"),
    ]);
}

#[test]
fn a_grid_becomes_pixels() {
    let grammar = Grammar {
        scale: Scale::Grid(1280, 800),
        ..Grammar::default()
    };
    for (line, expected) in [
        ("click 500 500", "click 640 400"),
        ("click 1000 1000", "click 1278 799"),
        ("click 1001 0", "no: point 1001,0 outside screenshot"),
        ("scroll 500 500 0 300", "scroll 640 400 0 300"),
        ("drag 0 0 500 500", "drag 0 0 640 400"),
        ("box 500 500 500 500", "box 640 400 640 400"),
        ("circle 500 500 100", "circle 640 400 104"),
        ("pen 500 500 100 0 0 100", "pen 640 400 128 0 0 80"),
        ("line 500 500 500 500", "no: line needs two different points"),
        ("inspect 500 500 100 50", "inspect 640 400 128 40"),
    ] {
        assert_eq!(told(grammar, line), expected, "{line}");
    }
}

#[test]
fn delete_is_another_key_on_windows() {
    let grammar = Grammar {
        windows: true,
        ..Grammar::default()
    };
    assert_eq!(told(grammar, "press delete"), "press forwarddelete");
    assert_eq!(told(grammar, "press backspace"), "press backspace");
}

#[test]
fn a_line_names_every_key() {
    for windows in [false, true] {
        let grammar = Grammar {
            windows,
            ..Grammar::default()
        };
        for &key in KEYS {
            for verb in [
                Verb::Press(vec![key]),
                Verb::Press(vec!["cmd", key]),
                Verb::Hold(Hold::Key(key)),
                Verb::Release(Some(Hold::Key(key))),
            ] {
                let command = Command::new(verb);
                assert_eq!(grammar.read(&command.to_string()), Some(Ok(command)));
            }
        }
    }
}

#[test]
fn a_command_knows_what_it_was_written_as() {
    let grammar = Grammar {
        scale: Scale::Grid(1280, 800),
        ..Grammar::default()
    };
    let command = grammar.read(" - `click 500 500` ").unwrap().unwrap();
    assert_eq!(
        (command.written.as_str(), command.point()),
        ("click 500 500", Some((640, 400)))
    );
    assert_eq!(Area::default().center(), (0, 0));
}
