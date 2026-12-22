//! The menus. Nobody sees a menu bar of ours, but AppKit finds there what ⌘V
//! means in a field.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use crate::draw::{Act, Target};
use crate::own::Window;
use crate::page::button;
use crate::pages::settings::Pane;

/// For the other button of the mouse.
pub fn of_the_icon(act: &Act, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.addItem(&settings(act, mtm));
    menu.addItem(&item("Quit Freefall", sel!(terminate:), "q", mtm));
    menu
}

pub fn main(act: &Act, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let edit = [
        ("Undo", sel!(undo:), "z"),
        ("Redo", sel!(redo:), "Z"),
        ("Cut", sel!(cut:), "x"),
        ("Copy", sel!(copy:), "c"),
        ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
        ("Close", sel!(performClose:), "w"),
    ];
    let of_fields = NSMenu::new(mtm);
    for (title, action, key) in edit {
        of_fields.addItem(&item(title, action, key, mtm));
    }
    let all = NSMenu::new(mtm);
    for menu in [of_the_icon(act, mtm), of_fields] {
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        all.addItem(&holder);
    }
    all
}

fn settings(act: &Act, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let open = button("Settings", |own| own.open(Window::Settings(Pane::General)));
    let target = Target::new(open.kind, act.clone(), mtm);
    let item = item("Settings…", sel!(act:), ",", mtm);
    // SAFETY: the target has that method, and the item holds it.
    unsafe {
        item.setTarget(Some(&target));
        item.setRepresentedObject(Some(&target));
    }
    item
}

/// With ⌘, for whoever has the keyboard and knows this.
fn item(title: &str, action: Sel, key: &str, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let (title, key) = (NSString::from_str(title), NSString::from_str(key));
    // SAFETY: AppKit asks everybody whether they have that method.
    unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &title, Some(action), &key) }
}
