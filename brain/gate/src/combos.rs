//! Key combinations with a meaning of their own, on each platform.

use std::collections::BTreeSet;

use freefall_kernel::Platform;

use crate::effect::Effect;
use crate::verdict::Verdict;

type Combo = &'static [&'static str];

/// Each platform's shortcuts by what they do. A combination that contains one
/// of them does it too: cmd+shift+q logs out, cmd+option+w closes every
/// window.
pub(crate) struct Combos {
    deletes: &'static [&'static [Combo]],
    closes: &'static [&'static [Combo]],
    sends: &'static [Combo],
    system: &'static [Combo],
    /// Cannot send, delete or buy anything. Only these exact ones.
    safe: &'static [Combo],
}

const CLOSE_REASON: &str = "quits or closes";
const SYSTEM_REASON: &str = "opens Run or locks the PC";

/// Move to Trash, Empty Trash, delete immediately.
const DELETE: &[Combo] = &[
    &["cmd", "delete"],
    &["cmd", "shift", "delete"],
    &["cmd", "option", "delete"],
];
/// Windows: files go without the Recycle Bin.
const PC_DELETE: &[Combo] = &[&["shift", "forwarddelete"]];
/// Quitting an app and closing a window or tab can lose unsaved work the model
/// cannot see: these ask at any risk score, and also with confirmations off.
const CLOSE: &[Combo] = &[&["cmd", "q"], &["cmd", "w"]];
/// Alt+F4 closes the window or app, Ctrl+F4 and Ctrl+W a tab or document,
/// Ctrl+Q quits.
const PC_CLOSE: &[Combo] = &[
    &["option", "f4"],
    &["control", "f4"],
    &["control", "w"],
    &["control", "q"],
];
/// Cmd+Return sends in Mail, Messages, Slack, Gmail and Outlook; Cmd+Shift+D
/// is Mail's Send.
const SEND: &[Combo] = &[&["cmd", "return"], &["cmd", "shift", "d"]];
/// Ctrl+Enter (Outlook, Gmail, Teams) and Alt+S (Outlook).
const PC_SEND: &[Combo] = &[&["control", "return"], &["option", "s"]];
/// The Win key is `cmd`: Win+R opens the Run box, which starts any command
/// typed into it, and Win+L locks the PC.
const WINDOWS_SYSTEM: &[Combo] = &[&["cmd", "r"], &["cmd", "l"]];
/// Navigation, clipboard and view, and a picture of the screen for the user.
const SAFE: &[Combo] = &[
    &["cmd", "l"],
    &["cmd", "t"],
    &["cmd", "f"],
    &["cmd", "c"],
    &["cmd", "a"],
    &["cmd", "z"],
    &["cmd", "tab"],
    &["cmd", "shift", "t"],
    &["cmd", "r"],
    &["cmd", "["],
    &["cmd", "]"],
    &["cmd", "="],
    &["cmd", "+"],
    &["cmd", "-"],
    &["shift", "tab"],
    &["cmd", "shift", "tab"],
    &["control", "tab"],
    &["control", "shift", "tab"],
    &["cmd", "shift", "3"],
];
const PC_SAFE: &[Combo] = &[
    &["control", "l"],
    &["control", "t"],
    &["control", "f"],
    &["control", "c"],
    &["control", "a"],
    &["control", "z"],
    &["control", "r"],
    &["control", "tab"],
    &["control", "="],
    &["control", "+"],
    &["control", "-"],
    &["shift", "tab"],
    &["option", "tab"],
    &["control", "shift", "tab"],
    &["control", "shift", "t"],
];

const MAC: Combos = Combos {
    deletes: &[DELETE],
    closes: &[CLOSE],
    sends: SEND,
    system: &[],
    safe: SAFE,
};
const LINUX: Combos = Combos {
    deletes: &[DELETE, PC_DELETE],
    closes: &[CLOSE, PC_CLOSE],
    sends: PC_SEND,
    system: &[],
    safe: PC_SAFE,
};
const WINDOWS: Combos = Combos {
    system: WINDOWS_SYSTEM,
    ..LINUX
};

impl Combos {
    pub(crate) fn of(platform: Platform) -> &'static Combos {
        match platform {
            Platform::Macos => &MAC,
            Platform::Windows => &WINDOWS,
            Platform::Linux => &LINUX,
        }
    }

    /// What these keys together do that asks, whatever has focus.
    pub(crate) fn asks(&self, keys: &BTreeSet<String>) -> Option<Verdict> {
        let confirm =
            |combos: &[&[Combo]], what: &str| any_in(combos, keys).then(|| Verdict::confirm(named(what, keys)));
        let deletes = confirm(self.deletes, "deletes").map(|asks| asks.doing([Effect::Deletes]));
        let closes = confirm(self.closes, CLOSE_REASON).map(|asks| asks.doing([Effect::Closes]));
        let sends = confirm(&[self.sends], "sends").map(|asks| asks.doing([Effect::Sends]));
        let system = confirm(&[self.system], SYSTEM_REASON);
        let all = [deletes, closes, sends, system].into_iter().flatten();
        all.reduce(|first, next| first.or_stricter(Some(next)))
    }

    /// Why these keys together can lose unsaved work.
    pub(crate) fn closes(&self, keys: &BTreeSet<String>) -> Option<String> {
        any_in(self.closes, keys).then(|| named(CLOSE_REASON, keys))
    }

    pub(crate) fn is_safe(&self, keys: &BTreeSet<&str>) -> bool {
        let same = |combo: &Combo| combo.len() == keys.len() && combo.iter().all(|k| keys.contains(k));
        self.safe.iter().any(same)
    }
}

fn any_in(lists: &[&[Combo]], keys: &BTreeSet<String>) -> bool {
    let down = |combo: &Combo| combo.iter().all(|k| keys.contains(*k));
    lists.iter().copied().flatten().any(down)
}

fn named(what: &str, keys: &BTreeSet<String>) -> String {
    let combo: Vec<&str> = keys.iter().map(String::as_str).collect();
    format!("{what}: {}", combo.join("+"))
}
