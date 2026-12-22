//! The keys of a shortcut on the user's keyboard. A menu that has it says which.
//! What is in no menu belongs to an app that looks at the keys itself, such as
//! a web page, and that goes by the sign.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use freefall_lines::keys::{Key, unside};
use freefall_system::{Attribute, Handle};

use super::Runner;

/// So long the menus of an app are searched. Most take a tenth of a second,
/// and much longer when nobody has opened them yet. Some have a thousand
/// bookmarks in them.
const SEARCHES_FOR: Duration = Duration::from_secs(1);

impl Runner {
    /// What to press for `keys` in that app, or in the one in front. `None`:
    /// just them.
    pub(super) fn shortcut(&self, keys: &[Key], app: Option<i32>) -> Option<Vec<Key>> {
        let there = self.poster.in_menus(keys)?;
        let app = app.or_else(|| Some(self.desk.front()?.pid))?;
        let bar = self.desk.elements(app).element("AXMenuBar");
        match bar.is_some_and(|bar| has(bar, &there)) {
            true => Some(there),
            false => in_no_menu(keys, there),
        }
    }
}

/// What does the same in an app that has it in no menu.
fn in_no_menu(keys: &[Key], there: Vec<Key>) -> Option<Vec<Key>> {
    let mut names: Vec<&str> = keys.iter().map(|key| unside(key)).collect();
    names.sort_unstable();
    match names[..] {
        // Every app with tabs knows these, too, and every keyboard has them.
        ["]", "cmd", "shift"] => Some(vec!["control", "tab"]),
        ["[", "cmd", "shift"] => Some(vec!["control", "shift", "tab"]),
        // On an American keyboard it is the same key.
        ["=", "cmd"] | ["=", "cmd", "shift"] => Some(vec!["cmd", "+"]),
        // The next window of an app: the Mac itself takes that one.
        ["`", "cmd"] | ["`", "cmd", "shift"] => Some(there),
        _ => None,
    }
}

/// Whether one of the menus has it. Those inside of others come last.
fn has(bar: Handle, keys: &[Key]) -> bool {
    let number = |key: &Key| match unside(key) {
        "shift" => 1,
        "option" => 2,
        "control" => 4,
        _ => 0,
    };
    let beside_cmd = keys.iter().fold(0, |held, key| held | number(key));
    let wanted = keys.last().map(|key| (key.to_string(), beside_cmd.to_string()));
    let start = Instant::now();
    let mut items = VecDeque::from([bar]);
    while let Some(item) = items.pop_front().filter(|_| start.elapsed() < SEARCHES_FOR) {
        let names = ["AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXChildren"];
        let mut read = item.read(&names).into_iter();
        let mut next = || read.next().flatten();
        let (character, held) = (next().and_then(Attribute::text), next().and_then(Attribute::text));
        if wanted.is_some() && character.map(|it| it.to_lowercase()).zip(held) == wanted {
            return true;
        }
        items.extend(next().and_then(Attribute::elements).unwrap_or_default());
    }
    false
}
