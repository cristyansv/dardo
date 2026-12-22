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
        let is_in_a_menu = |keys: &Vec<Key>| bar.clone().is_some_and(|bar| has(bar, keys));
        if is_in_a_menu(&there) {
            return Some(there);
        }
        let mut names: Vec<&str> = keys.iter().map(|key| unside(key)).collect();
        names.sort_unstable();
        match names[..] {
            // What browsers, Terminal and Finder have for the next tab, and for
            // the one before.
            ["]", "cmd", "shift"] => Some(vec!["control", "tab"]).filter(is_in_a_menu),
            ["[", "cmd", "shift"] => Some(vec!["control", "shift", "tab"]).filter(is_in_a_menu),
            // On an American keyboard it is the same key.
            ["=", "cmd"] | ["=", "cmd", "shift"] => Some(vec!["cmd", "+"]),
            // The next window of an app: the Mac itself takes that one.
            ["`", "cmd"] | ["`", "cmd", "shift"] => Some(there),
            _ => None,
        }
    }
}

/// Whether one of the menus has it. Those inside of others come last.
fn has(bar: Handle, keys: &[Key]) -> bool {
    let Some(key) = keys.last() else { return false };
    // As accessibility tells it: 8 is without cmd.
    let down = |name, number: u8| match keys.iter().any(|key| unside(key) == name) {
        true => number,
        false => 0,
    };
    let modifiers = down("shift", 1) + down("option", 2) + down("control", 4) + 8 - down("cmd", 8);
    let character = if *key == "tab" { "\t" } else { key };
    let wanted = Some((character.to_owned(), modifiers.to_string()));
    let start = Instant::now();
    let mut items = VecDeque::from([bar]);
    while let Some(item) = items.pop_front().filter(|_| start.elapsed() < SEARCHES_FOR) {
        let names = ["AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXChildren"];
        let mut read = item.read(&names).into_iter();
        let mut next = || read.next().flatten();
        let (character, held) = (next().and_then(Attribute::text), next().and_then(Attribute::text));
        if character.map(|it| it.to_lowercase()).zip(held) == wanted {
            return true;
        }
        items.extend(next().and_then(Attribute::elements).unwrap_or_default());
    }
    false
}
