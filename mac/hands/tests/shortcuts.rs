//! The shortcuts of an app fire with the keys that the hands press for them, on
//! the keyboard that this Mac has now. The app is this program: it shows
//! nothing, and no event leaves it.
//!
//! `cargo test -p freefall-hands --test shortcuts`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    shortcuts::fire();
}

#[cfg(target_os = "macos")]
mod shortcuts {
    use std::time::Duration;

    use freefall_hands::Layout;
    use freefall_hands::keys::flags_of;
    use freefall_lines::keys::{Key, joined};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, sel};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSMenu, NSMenuItem,
    };
    use objc2_core_graphics::{CGEvent, CGEventFlags};
    use objc2_foundation::{NSDate, NSRunLoop, NSString};

    const SIGNS: [Key; 11] = ["=", "-", "]", "[", "'", ";", "\\", ",", "/", ".", "`"];

    pub fn fire() {
        let main = MainThreadMarker::new().expect("a program begins on its main thread");
        // Shortcuts move when an app has started.
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        app.finishLaunching();
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(
            Duration::from_millis(300).as_secs_f64(),
        ));
        let (layout, _following) = Layout::follow(main);
        let mut dead = vec![];
        for sign in SIGNS {
            for keys in [vec!["cmd", sign], vec!["cmd", "shift", sign]] {
                let pressed = layout.in_menus(&keys).unwrap_or_else(|| keys.clone());
                println!("{:12} {}", joined(&keys), joined(&pressed));
                if !has(&layout, &pressed, &item(sign, keys.len() == 3, main), main) {
                    dead.push(joined(&keys));
                }
            }
        }
        assert!(dead.is_empty(), "these do nothing: {dead:?}");
        println!("all of them fire");
    }

    fn item(sign: Key, shift: bool, main: MainThreadMarker) -> Retained<NSMenuItem> {
        // SAFETY: every object takes that action, and nothing comes of it.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(main),
                &NSString::from_str("Item"),
                Some(sel!(hash)),
                &NSString::from_str(sign),
            )
        };
        let shift = if shift {
            NSEventModifierFlags::Shift
        } else {
            NSEventModifierFlags::empty()
        };
        item.setKeyEquivalentModifierMask(NSEventModifierFlags::Command | shift);
        item
    }

    /// Whether the item is what these keys do in a menu.
    fn has(layout: &Layout, keys: &[Key], item: &NSMenuItem, main: MainThreadMarker) -> bool {
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        menu.addItem(item);
        // SAFETY: it outlives the menu.
        unsafe { item.setTarget(Some(&menu)) };
        let (sign, modifiers) = keys.split_last().expect("a sign");
        let Some(stroke) = layout.stroke(sign) else {
            return false;
        };
        let event = CGEvent::new_keyboard_event(None, stroke.code, true).expect("an event");
        let flags = flags_of(modifiers.iter().copied()) | stroke.flags;
        CGEvent::set_flags(Some(&event), CGEventFlags(flags));
        NSEvent::eventWithCGEvent(&event).is_some_and(|event| menu.performKeyEquivalent(&event))
    }
}
