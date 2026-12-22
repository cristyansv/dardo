//! The shortcuts macOS itself changes the language of the keyboard with, as it
//! keeps them in its settings.

use freefall_app::Shortcut;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSUserDefaults};

use crate::shortcuts::from_flags;

/// To the one before, and to the next one.
const CHANGES: [(&str, &str); 2] = [("60", "control+space"), ("61", "control+option+space")];

/// On this Mac, now.
pub fn read() -> Vec<Shortcut> {
    let of = |app: &str, name: &str| {
        let settings = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&NSString::from_str(app)))?;
        settings.objectForKey(&NSString::from_str(name))
    };
    changes(
        of("com.apple.symbolichotkeys", "AppleSymbolicHotKeys").as_deref(),
        of("com.apple.HIToolbox", "AppleEnabledInputSources").as_deref(),
    )
}

/// `sources`: what one can write with here. With only one keyboard there is
/// nothing to change.
fn changes(hot_keys: Option<&AnyObject>, sources: Option<&AnyObject>) -> Vec<Shortcut> {
    let sources = sources.and_then(|sources| sources.downcast_ref::<NSArray>());
    let is_keyboard = |source: &Retained<AnyObject>| {
        let kind = get(source, "InputSourceKind").and_then(|kind| kind.downcast::<NSString>().ok());
        kind.is_none_or(|kind| kind.to_string() != "Non Keyboard Input Method")
    };
    if sources.map_or(0, |sources| sources.iter().filter(is_keyboard).count()) < 2 {
        return vec![];
    }
    let now = |(id, usual): (&str, &str)| {
        let usual = || usual.parse().expect("a test reads them");
        let Some(entry) = hot_keys.and_then(|hot_keys| get(hot_keys, id)) else {
            return Some(usual());
        };
        let is_on = get(&entry, "enabled").is_some_and(|on| number(&on) != Some(0));
        is_on.then(|| chosen(&entry).unwrap_or_else(usual))
    };
    CHANGES.into_iter().filter_map(now).collect()
}

/// The character, the key and its modifiers.
fn chosen(entry: &AnyObject) -> Option<Shortcut> {
    let parameters = get(&*get(entry, "value")?, "parameters")?.downcast::<NSArray>().ok()?;
    let numbers: Vec<i64> = parameters.iter().filter_map(|one| number(&one)).collect();
    let [_, code, flags, ..] = numbers[..] else { return None };
    Some(from_flags(code.try_into().ok()?, flags.try_into().ok()?))
}

fn get(from: &AnyObject, name: &str) -> Option<Retained<AnyObject>> {
    from.downcast_ref::<NSDictionary>()?
        .objectForKey(&NSString::from_str(name))
}

fn number(object: &AnyObject) -> Option<i64> {
    object.downcast_ref::<NSNumber>().map(NSNumber::as_i64)
}

#[cfg(test)]
mod tests {
    use objc2_foundation::{NSData, NSJSONReadingOptions, NSJSONSerialization};

    use super::*;

    const TWO: &str = r#"[
        {"InputSourceKind": "Keyboard Layout", "KeyboardLayout Name": "U.S."},
        {"InputSourceKind": "Keyboard Layout", "KeyboardLayout Name": "Arabic"},
        {"InputSourceKind": "Non Keyboard Input Method", "Bundle ID": "com.apple.CharacterPaletteIM"}
    ]"#;

    fn object(json: &str) -> Retained<AnyObject> {
        let data = NSData::with_bytes(json.as_bytes());
        NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions(0)).expect("JSON")
    }

    fn of(hot_keys: &str, sources: &str) -> Vec<String> {
        let shortcuts = changes(Some(&object(hot_keys)), Some(&object(sources)));
        shortcuts.iter().map(Shortcut::to_string).collect()
    }

    #[test]
    fn a_mac_that_never_changed_them_has_the_usual_ones() {
        assert_eq!(of("{}", TWO), ["⌃Space", "⌃⌥Space"]);
        assert_eq!(changes(None, Some(&object(TWO))).len(), 2);
    }

    #[test]
    fn one_keyboard_is_never_changed() {
        let one = r#"[{"InputSourceKind": "Keyboard Layout"}, {"InputSourceKind": "Non Keyboard Input Method"}]"#;
        assert_eq!(of("{}", one), [""; 0]);
        assert_eq!(changes(None, None), []);
    }

    #[test]
    fn one_can_be_off_and_another_have_other_keys() {
        let table = r#"{
            "60": {"enabled": false, "value": {"parameters": [32, 49, 262144]}},
            "61": {"enabled": true, "value": {"parameters": [32, 49, 1572864]}}
        }"#;
        assert_eq!(of(table, TWO), ["⌥⌘Space"]);
    }

    #[test]
    fn what_nobody_understands_is_as_usual() {
        let table = r#"{"60": {"enabled": true, "value": {"parameters": [32]}}, "61": {"enabled": 0}}"#;
        assert_eq!(of(table, TWO), ["⌃Space"]);
    }
}
