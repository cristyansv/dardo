//! A window that says on standard output what happens in it. It never comes to
//! the front.

use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::ptr::NonNull;

use block2::RcBlock;
use freefall_system::testing::app_behind;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType,
    NSPopUpButton, NSScreen, NSTextField, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize, ns_string};

pub const ARGUMENT: &str = "--window";

/// The other program, for the one that looks at it.
pub struct Window {
    program: Child,
    says: BufReader<ChildStdout>,
}

impl Window {
    pub fn open() -> Window {
        let mut program = Command::new(std::env::current_exe().unwrap())
            .arg(ARGUMENT)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let says = BufReader::new(program.stdout.take().unwrap());
        Window { program, says }
    }

    pub fn pid(&self) -> i32 {
        self.program.id() as i32
    }

    pub fn next(&mut self) -> String {
        let mut line = String::new();
        self.says.read_line(&mut line).unwrap();
        line.trim_end_matches('\n').to_owned()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

fn say(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

struct Form {
    count: Cell<u32>,
    colour: Retained<NSPopUpButton>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Form]
    struct Pressed;

    impl Pressed {
        #[unsafe(method(count:))]
        fn count(&self, _: &NSButton) {
            let count = &self.ivars().count;
            count.set(count.get() + 1);
            say(&format!("count {}", count.get()));
        }

        #[unsafe(method(save:))]
        fn save(&self, _: &NSButton) {
            let colour = self.ivars().colour.titleOfSelectedItem();
            say(&format!("saved {}", colour.expect("one is always picked")));
        }
    }

    unsafe impl NSObjectProtocol for Pressed {}
);

pub fn show() {
    let main = MainThreadMarker::new().unwrap();
    let app = app_behind(main);
    let screen = NSScreen::mainScreen(main).unwrap().visibleFrame();
    let corner = NSPoint::new(screen.origin.x + screen.size.width - 340.0, screen.origin.y + 20.0);
    // SAFETY: an ordinary window, released once by `Retained`.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            NSRect::new(corner, NSSize::new(320.0, 200.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(ns_string!("Freefall test"));
    window.setAcceptsMouseMovedEvents(true);
    window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces);
    let field = NSTextField::textFieldWithString(ns_string!(""), main);
    field.setFrame(NSRect::new(NSPoint::new(20.0, 150.0), NSSize::new(180.0, 24.0)));
    field.setAccessibilityLabel(Some(ns_string!("Name")));
    let colour = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(main),
        NSRect::new(NSPoint::new(20.0, 100.0), NSSize::new(180.0, 26.0)),
        false,
    );
    for name in [ns_string!("Red"), ns_string!("Green"), ns_string!("Blue")] {
        colour.addItemWithTitle(name);
    }
    colour.setAccessibilityLabel(Some(ns_string!("Colour")));
    let form = Form {
        count: Cell::new(0),
        colour: colour.clone(),
    };
    // SAFETY: `init` of an NSObject.
    let pressed: Retained<Pressed> = unsafe { msg_send![super(Pressed::alloc(main).set_ivars(form)), init] };
    let button = |title, action: Sel, y| {
        let target: &AnyObject = &pressed;
        // SAFETY: it has that method, and outlives the button.
        let button = unsafe { NSButton::buttonWithTitle_target_action(title, Some(target), Some(action), main) };
        button.setFrame(NSRect::new(NSPoint::new(210.0, y), NSSize::new(90.0, 32.0)));
        button
    };
    let content = window.contentView().unwrap();
    content.addSubview(&field);
    content.addSubview(&colour);
    content.addSubview(&button(ns_string!("Count"), sel!(count:), 146.0));
    content.addSubview(&button(ns_string!("Save"), sel!(save:), 96.0));
    let told = RcBlock::new(|event: NonNull<NSEvent>| {
        // SAFETY: the event is there for as long as this call.
        match describe(unsafe { event.as_ref() }) {
            // It goes no further: nobody here takes it, and the Mac would beep.
            Some(line) => {
                say(&line);
                std::ptr::null_mut()
            }
            None => event.as_ptr(),
        }
    });
    // SAFETY: the block gives back the event it was given, or none.
    let _monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::Any, &told) };
    window.orderFrontRegardless();
    app.run();
}

fn describe(event: &NSEvent) -> Option<String> {
    let mouse = |what: &str| {
        let at = event.locationInWindow();
        format!("{what} {} at {:.0} {:.0}", event.clickCount(), at.x, at.y)
    };
    let kind = event.r#type();
    Some(match kind {
        NSEventType::MouseMoved => "move".into(),
        NSEventType::LeftMouseDown => mouse("down"),
        NSEventType::RightMouseDown => mouse("right down"),
        NSEventType::LeftMouseUp => format!("up {}", event.clickCount()),
        NSEventType::RightMouseUp => format!("right up {}", event.clickCount()),
        NSEventType::LeftMouseDragged => "drag".into(),
        NSEventType::ScrollWheel => format!("scroll {} {}", event.scrollingDeltaX(), event.scrollingDeltaY()),
        NSEventType::KeyDown => {
            let names = [
                (NSEventModifierFlags::Command, "cmd"),
                (NSEventModifierFlags::Shift, "shift"),
                (NSEventModifierFlags::Option, "option"),
            ];
            let flags = event.modifierFlags();
            let down: Vec<_> = names
                .iter()
                .filter(|(flag, _)| flags.contains(*flag))
                .map(|(_, name)| *name)
                .collect();
            let characters = event.characters().map(|text| text.to_string()).unwrap_or_default();
            format!("key {characters:?} {}", down.join("+"))
        }
        _ => return None,
    })
}
