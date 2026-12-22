//! Whether macOS begins to dictate when Control is pressed twice, as it keeps
//! it in its settings.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSUserDefaults};

/// Its number among the shortcuts of macOS.
const DICTATION: &str = "164";
/// A modifier pressed twice, and not a key with modifiers.
const TWICE: &str = "modifier";
const CONTROL: i64 = 0x4_0000;

/// On this Mac, now.
pub fn has_control_twice() -> bool {
    let of_macos = NSString::from_str("com.apple.symbolichotkeys");
    let settings = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&of_macos));
    let hot_keys = settings.and_then(|all| all.objectForKey(&NSString::from_str("AppleSymbolicHotKeys")));
    hot_keys.is_some_and(|hot_keys| is_control_twice(&hot_keys) == Some(true))
}

/// `None`: it does not say.
fn is_control_twice(hot_keys: &AnyObject) -> Option<bool> {
    let dictation = get(hot_keys, DICTATION)?;
    let is_on = number(&*get(&dictation, "enabled")?)? != 0;
    let keys = get(&dictation, "value")?;
    let kind = get(&keys, "type")?.downcast::<NSString>().ok()?;
    let which = get(&keys, "parameters")?.downcast::<NSArray>().ok()?.firstObject()?;
    Some(is_on && kind.to_string() == TWICE && number(&which)? == CONTROL)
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

    fn says(hot_keys: &str) -> Option<bool> {
        let data = NSData::with_bytes(hot_keys.as_bytes());
        let json = NSJSONSerialization::JSONObjectWithData_options_error(&data, NSJSONReadingOptions(0));
        is_control_twice(&json.expect("JSON"))
    }

    fn dictation(enabled: bool, kind: &str, parameters: &str) -> String {
        format!(r#"{{"164": {{"enabled": {enabled}, "value": {{"parameters": [{parameters}], "type": "{kind}"}}}}}}"#)
    }

    #[test]
    fn it_does_when_that_is_its_shortcut() {
        let control = "262144, 4294705151";
        assert_eq!(says(&dictation(true, "modifier", control)), Some(true));
        assert_eq!(says(&dictation(false, "modifier", control)), Some(false), "it is off");
        let command = "1048576, 4293918719";
        assert_eq!(says(&dictation(true, "modifier", command)), Some(false));
        assert_eq!(says(&dictation(true, "standard", "65535, 65535, 0")), Some(false));
    }

    #[test]
    fn a_mac_where_nobody_changed_it_does_not_say() {
        for unknown in ["{}", r#"{"164": {"enabled": true}}"#, "[]", r#"{"164": 1}"#] {
            assert_eq!(says(unknown), None, "{unknown}");
        }
    }
}
