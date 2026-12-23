//! One line, from its words to what it asks for.

use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text::{int, is_printable, is_space, len, lower, quoted, squash, strip};

use crate::command::{Button, Command, Deed, Hold, Nth, Tab, Task, Verb};
use crate::drawing;
use crate::element::{Elements, Target};
use crate::keys::{combo, key};
use crate::links::link_error;
use crate::number::{NUMBER, begins_with_number, number};
use crate::place::{Area, Place, Point, Scale};
use crate::quotes::{is_quoted, said, unquote};
use crate::reach::{self, Reach};

pub const MAX_TYPED: usize = 2_000;
pub const MAX_OPENED: usize = 200;
pub const MAX_WAIT_MS: i64 = 10_000;
const MAX_LABEL: usize = 120;
/// Of a picture for the clipboard, across and down.
const MIN_COPIED: i64 = 8;

/// Other names that models have for verbs.
const ALIASES: [(&str, &str); 21] = [
    ("doubleclick", "double"),
    ("double_click", "double"),
    ("dblclick", "double"),
    ("rightclick", "click"),
    ("right_click", "click"),
    ("mouse_move", "move"),
    ("hover", "move"),
    ("key", "press"),
    ("hotkey", "press"),
    ("keypress", "press"),
    ("sleep", "wait"),
    ("finish", "done"),
    ("write", "type"),
    ("rect", "box"),
    ("rectangle", "box"),
    ("oval", "ellipse"),
    ("polyline", "stroke"),
    ("highlighter", "marker"),
    ("badge", "step"),
    ("eraser", "erase"),
    ("callout", "card"),
];

/// All verbs but the ones that draw.
const VERBS: [&str; 21] = [
    "cancel", "click", "copy", "done", "double", "drag", "focus", "hold", "inspect", "move", "note", "open", "point",
    "press", "release", "say", "scroll", "tab", "task", "type", "wait",
];

/// Bullets, a number or backticks before a line.
static LEAD: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"^\s*(?:[-*•>]+\s*|\d+[.)]\s+|`+\s*)*"));
/// `click(10, 20)`.
static CALL: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"^([A-Za-z_]+)\((.*)\)\s*;?$"));
static VERB: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"([A-Za-z_]+)\b(.*)$"));
static ELEMENT: LazyLock<Pattern> = LazyLock::new(|| through_lines(r"#(\d{1,6})\b(.*)$"));
static POINT: LazyLock<Pattern> = LazyLock::new(|| through_lines(&format!(r"({NUMBER})[\s,]+({NUMBER})(.*)$")));
static GAP: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(r"[\s,]+"));

fn through_lines(pattern: &str) -> Pattern {
    let flags = Flags {
        dotall: true,
        ..Flags::default()
    };
    Pattern::new(pattern, flags)
}

/// What the lines of a model can be about.
#[derive(Debug, Clone, Copy, Default)]
pub struct Grammar<'a> {
    pub scale: Scale,
    /// `None`: the model was shown none.
    pub elements: Option<&'a Elements>,
    /// Keys have the names that they have there.
    pub windows: bool,
}

/// A line with something wrong in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Rejected {
    pub line: String,
    /// For the model, which writes it again.
    pub reason: String,
}

/// Why a line is no command.
#[derive(Debug)]
pub(crate) enum No {
    /// It only talks: "Click the button".
    Prose,
    Wrong(String),
}

pub(crate) type Read<T> = Result<T, No>;

impl From<String> for No {
    fn from(reason: String) -> No {
        No::Wrong(reason)
    }
}

impl From<&str> for No {
    fn from(reason: &str) -> No {
        No::Wrong(reason.to_owned())
    }
}

/// The verb that a line begins with, by its full name. `None`: it begins with no word.
pub fn verb_of(line: &str) -> Option<String> {
    let line = clean(line);
    let (verb, _) = first_word(&line)?;
    Some(full_name(&verb.to_ascii_lowercase()).to_owned())
}

/// Whether the grammar has this verb. It is a full name, as [`verb_of`] says it.
pub fn is_verb(verb: &str) -> bool {
    VERBS.contains(&verb) || drawing::draws(verb)
}

/// The line without what a model puts around it.
fn clean(line: &str) -> String {
    let plain = |c| match c {
        '“' | '”' | '„' => '"',
        '‘' | '’' => '\'',
        _ => c,
    };
    let line: String = strip(line).chars().map(plain).collect();
    let line = LEAD.replace(&line, |_| String::new());
    let line = strip(line.trim_end_matches('`'));
    CALL.replace(line, |call| format!("{} {}", group(call, 1), group(call, 2)))
}

fn first_word(line: &str) -> Option<(&str, &str)> {
    let found = VERB.at_start(line)?;
    Some((group(&found, 1), strip(group(&found, 2))))
}

fn full_name(verb: &str) -> &str {
    let alias = ALIASES.iter().find(|(alias, _)| *alias == verb);
    alias.map_or(verb, |(_, verb)| verb)
}

impl Grammar<'_> {
    /// `None`: it asks for nothing, as an empty line or prose.
    pub fn read(&self, line: &str) -> Option<Result<Command, Rejected>> {
        let line = clean(line);
        match self.verb(&line) {
            Ok(verb) => Some(Ok(Command { verb, written: line })),
            Err(No::Prose) => None,
            Err(No::Wrong(reason)) => Some(Err(Rejected { line, reason })),
        }
    }

    fn verb(&self, line: &str) -> Read<Verb> {
        let (word, rest) = first_word(line).ok_or(No::Prose)?;
        // "Type the query into the field" only talks, and `type the query` types.
        let is_capital = word.starts_with(|c: char| c.is_ascii_uppercase());
        let word = word.to_ascii_lowercase();
        let verb = full_name(&word);
        let button = match word.as_str() {
            "rightclick" | "right_click" => Button::Right,
            _ => Button::Left,
        };
        let takes_element = matches!(verb, "press" | "click" | "type" | "focus" | "point");
        if let Some((number, rest)) = element_number(rest).filter(|_| takes_element) {
            return self.on_element(verb, number, rest, button);
        }
        match verb {
            "type" | "say" | "done" | "note" | "open" | "tab" | "focus" if is_capital && !is_quoted(rest) => {
                Err(No::Prose)
            }
            "point" | "scroll" if is_capital && !begins_with_number(rest) => Err(No::Prose),
            _ if takes_element && (verb == "focus" || rest.starts_with('#')) => {
                Err(format!("{verb} needs #N (an element id from the table)").into())
            }
            "tab" if rest == "last" => Ok(Verb::Tab(Tab::OfTheTerminal(Nth::Last))),
            "tab" if begins_with_number(rest) => nth_tab(rest),
            "type" | "say" | "done" | "note" | "open" | "tab" => with_words(verb, rest),
            "point" => self.point(rest),
            "scroll" => self.scroll(rest),
            "move" | "double" | "click" | "drag" | "inspect" | "copy" => self.pointer(verb, rest, button),
            "press" | "hold" | "release" => self.with_keys(verb, rest),
            "cancel" if rest.is_empty() => Ok(Verb::Cancel { any: false }),
            "cancel" if rest == "any" => Ok(Verb::Cancel { any: true }),
            "wait" => wait(rest),
            "task" => task(rest),
            _ => self.drawn(verb, rest, is_capital),
        }
    }

    fn on_element(&self, verb: &str, number: i64, rest: &str, button: Button) -> Read<Verb> {
        let deed = match verb {
            "point" => {
                let label = label("point #N", rest)?;
                return Ok(Verb::Point(Place::On(self.target(number)?), label));
            }
            "type" => {
                let text = after_colon(rest);
                if !is_quoted(text) {
                    return Err("type #N needs quoted text: type #N \"text\"".into());
                }
                Deed::Type(typed(unquote(text))?)
            }
            "focus" if rest.is_empty() => Deed::Focus,
            "focus" => return Err("focus #N takes no options".into()),
            _ if rest.is_empty() && button == Button::Left => Deed::Press,
            _ => return Err("press #N takes no options; use coordinates for right or multiple clicks".into()),
        };
        let target = self.target(number)?;
        if target.element.is_disabled && deed != Deed::Focus {
            return Err(format!("element #{number} is disabled").into());
        }
        Ok(Verb::Use(target, deed))
    }

    pub(crate) fn target(&self, number: i64) -> Result<Target, String> {
        let elements = self.elements.ok_or("no element table this turn; use coordinates")?;
        let known = u32::try_from(number).ok().and_then(|number| elements.numbered(number));
        known.ok_or_else(|| format!("no element #{number} in the table"))
    }

    fn point(&self, rest: &str) -> Read<Verb> {
        let (place, rest) = place(rest).ok_or("point needs X Y: point X Y \"label\"")?;
        let at = self.scale.pixel(place)?;
        Ok(Verb::Point(Place::At(at), label("point X Y", rest)?))
    }

    /// Without a place it is in the middle of the picture.
    fn scroll(&self, rest: &str) -> Read<Verb> {
        let (at, far) = match place(rest) {
            Some((at, far)) => (self.scale.pixel(at)?, far),
            None => (self.scale.middle().ok_or(reach::NEEDED)?, rest),
        };
        let by = Reach::read(far).ok_or(reach::NEEDED)?;
        Ok(Verb::Scroll { at, by })
    }

    fn pointer(&self, verb: &str, rest: &str, button: Button) -> Read<Verb> {
        let said = words(rest);
        let pixel = |x, y| self.scale.pixel((x, y));
        Ok(match verb {
            "drag" => {
                let [x1, y1, x2, y2] = numbers(&said).ok_or("drag needs X1 Y1 X2 Y2")?;
                Verb::Drag {
                    from: pixel(x1, y1)?,
                    to: pixel(x2, y2)?,
                }
            }
            "inspect" => {
                let [x, y, w, h] = numbers(&said).ok_or("inspect needs X Y W H")?;
                if w <= 0 || h <= 0 {
                    return Err("inspect needs positive W H".into());
                }
                Verb::Inspect(self.scale.area(Area { x, y, w, h }))
            }
            "copy" => {
                let [x, y, w, h] = numbers(&said).ok_or("copy needs X Y W H")?;
                if w < MIN_COPIED || h < MIN_COPIED {
                    return Err(format!("copy needs W and H of at least {MIN_COPIED}").into());
                }
                pixel(x, y)?;
                Verb::Copy(self.scale.area(Area { x, y, w, h }))
            }
            _ => {
                let Some([x, y]) = numbers(&said) else {
                    let has_number = said.first().is_some_and(|word| begins_with_number(word));
                    return Err(if has_number {
                        format!("{verb} needs X Y").into()
                    } else {
                        No::Prose
                    });
                };
                let at = pixel(x, y)?;
                match verb {
                    "move" => Verb::Move(at),
                    "double" => Verb::Double(at),
                    _ => {
                        let (button, times) = click(&said[2..], button)?;
                        Verb::Click { at, button, times }
                    }
                }
            }
        })
    }

    fn with_keys(&self, verb: &str, rest: &str) -> Read<Verb> {
        let said = words(rest);
        let Some(first) = said.first() else {
            let what = if verb == "press" { "KEY[+KEY]" } else { "KEY" };
            return Err(format!("{verb} needs {what}").into());
        };
        if verb == "press" {
            // `cmd + t` is one combination, and what comes after `return ` is no key.
            let written = if rest.contains('+') { rest } else { first };
            let keys = combo(written, self.windows).ok_or_else(|| format!("unknown key in {}", quoted(rest)))?;
            return Ok(Verb::Press(keys));
        }
        let name = lower(first);
        if verb == "release" && name == "all" {
            return Ok(Verb::Release(None));
        }
        let what = if name == "mouse" {
            let named = said
                .get(1)
                .map(|name| button(name).ok_or_else(|| format!("unknown mouse button {}", quoted(name))));
            Hold::Mouse(named.transpose()?.unwrap_or_default())
        } else {
            Hold::Key(key(first, self.windows).ok_or_else(|| format!("unknown key {}", quoted(first)))?)
        };
        Ok(match verb {
            "hold" => Verb::Hold(what),
            _ => Verb::Release(Some(what)),
        })
    }
}

/// The number of `#3 ...`, and what comes after it.
pub(crate) fn element_number(text: &str) -> Option<(i64, &str)> {
    let found = ELEMENT.at_start(text)?;
    Some((int(group(&found, 1))?, strip(group(&found, 2))))
}

/// `X Y`, and what comes after it.
fn place(text: &str) -> Option<(Point, &str)> {
    let found = POINT.at_start(text)?;
    let at = (number(group(&found, 1))?, number(group(&found, 2))?);
    Some((
        at,
        group(&found, 3).trim_start_matches(|c: char| c == ',' || is_space(c)),
    ))
}

fn words(rest: &str) -> Vec<&str> {
    let mut words = GAP.split(rest);
    words.retain(|word| !word.is_empty());
    words
}

/// The first of the words, which all have to be numbers.
fn numbers<const N: usize>(words: &[&str]) -> Option<[i64; N]> {
    let numbers: Option<Vec<i64>> = words.get(..N)?.iter().map(|word| number(word)).collect();
    numbers?.try_into().ok()
}

fn button(name: &str) -> Option<Button> {
    match lower(name).as_str() {
        "left" => Some(Button::Left),
        "right" => Some(Button::Right),
        "middle" => Some(Button::Middle),
        _ => None,
    }
}

/// `right x2`, in any order.
fn click(options: &[&str], mut which: Button) -> Result<(Button, u8), String> {
    let mut times = 1;
    for option in options {
        match (button(option), lower(option).as_str()) {
            (Some(button), _) => which = button,
            (_, "x1") => times = 1,
            (_, "x2") => times = 2,
            (_, "x3") => times = 3,
            _ => return Err(format!("unknown click option {}", quoted(option))),
        }
    }
    Ok((which, times))
}

/// `type: "text"` is `type "text"`.
pub(crate) fn after_colon(rest: &str) -> &str {
    let rest = strip(rest);
    rest.strip_prefix(':').map_or(rest, strip)
}

fn with_words(verb: &str, rest: &str) -> Read<Verb> {
    let text = said(after_colon(rest))?;
    Ok(match verb {
        "type" => Verb::Type(typed(text)?),
        "open" => Verb::Open(opened(text)?),
        "tab" => Verb::Tab(Tab::Named(named(text)?)),
        "say" => Verb::Say(text),
        "done" => Verb::Done(text),
        _ => Verb::Note(text),
    })
}

fn typed(text: String) -> Result<String, String> {
    match len(&text) {
        0 => Err("type needs text".into()),
        1..=MAX_TYPED => Ok(text),
        _ => Err(format!("type text longer than {MAX_TYPED} chars")),
    }
}

fn opened(name: String) -> Result<String, String> {
    if !is_name(&name) {
        return Err(format!(
            "open needs an app, folder or link (1-{MAX_OPENED} printable chars)"
        ));
    }
    link_error(&name).map_or(Ok(name), Err)
}

fn named(name: String) -> Result<String, String> {
    match is_name(&name) {
        true => Ok(name),
        false => Err(format!(
            "tab needs the name of a tab or a window (1-{MAX_OPENED} printable chars); the key is press tab"
        )),
    }
}

/// Without quotation marks: a tab can be called "3".
fn nth_tab(rest: &str) -> Read<Verb> {
    let nth = rest.parse().ok().filter(|nth| *nth > 0);
    let nth = nth.ok_or("tab needs a name in quotes, or the number of a tab of the terminal")?;
    Ok(Verb::Tab(Tab::OfTheTerminal(Nth::At(nth))))
}

fn is_name(name: &str) -> bool {
    !strip(name).is_empty() && len(name) <= MAX_OPENED && is_printable(name)
}

/// The label that `form` can have after it. Empty: none.
fn label(form: &str, rest: &str) -> Result<String, String> {
    let rest = after_colon(rest);
    let label = squash(&unquote(rest));
    match rest.is_empty() || is_quoted(rest) && len(&label) <= MAX_LABEL && is_printable(&label) {
        true => Ok(label),
        false => Err(format!("{form} takes an optional quoted label: {form} \"label\"")),
    }
}

fn wait(rest: &str) -> Read<Verb> {
    let [ms] = numbers(&words(rest)).ok_or("wait needs MS")?;
    match (0..=MAX_WAIT_MS).contains(&ms) {
        true => Ok(Verb::Wait(ms.unsigned_abs())),
        false => Err(format!("wait must be 0-{MAX_WAIT_MS} ms").into()),
    }
}

fn task(rest: &str) -> Read<Verb> {
    let (what, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let what = lower(what);
    let id = || {
        let id = strip(rest).trim_matches('"');
        let is_number = !id.starts_with('+');
        id.parse()
            .ok()
            .filter(|_| is_number)
            .ok_or_else(|| format!("task {what} needs a numeric ID"))
    };
    Ok(Verb::Task(match what.as_str() {
        "add" => match said(rest)? {
            text if text.is_empty() => return Err("task add needs text".into()),
            text => Task::Add(text),
        },
        "activate" => Task::Activate(id()?),
        "done" => Task::Done(id()?),
        _ => return Err("task needs add|activate|done".into()),
    }))
}
