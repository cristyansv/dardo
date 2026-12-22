//! A window with a password in it that does what it is told on standard input.
//! It never comes to the front, and nothing in it is anybody's.

use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::thread;

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSApplication,
    NSApplicationActivationPolicy, NSBackingStoreType, NSButton, NSColor, NSScreen, NSSecureTextField, NSTextField,
    NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSTimer, ns_string};

pub const ARGUMENT: &str = "--window";
pub const SECRET: &str = "hunter2";

/// The other program, for the one that looks at it.
pub struct Window {
    program: Child,
    hears: ChildStdin,
    says: BufReader<ChildStdout>,
    /// Where it is on the screens, and what is in it.
    pub area: Rect,
    pub field: Rect,
    pub password: Rect,
    pub button: Rect,
    /// White or black.
    pub light: Rect,
}

impl Window {
    pub fn open() -> Window {
        let mut program = Command::new(std::env::current_exe().unwrap())
            .arg(ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let hears = program.stdin.take().unwrap();
        let mut says = BufReader::new(program.stdout.take().unwrap());
        let mut place = || {
            let line = line(&mut says);
            let sides: Vec<f64> = line.split(' ').map(|side| side.parse().unwrap()).collect();
            Rect::new(sides[0], sides[1], sides[2], sides[3])
        };
        let [area, field, password, button, light] = [(); 5].map(|()| place());
        Window {
            program,
            hears,
            says,
            area,
            field,
            password,
            button,
            light,
        }
    }

    pub fn pid(&self) -> i32 {
        self.program.id() as i32
    }

    /// The light goes on or off. When it did, in nanoseconds of [`uptime`].
    pub fn flip(&mut self) -> u64 {
        self.tell("flip");
        line(&mut self.says).parse().unwrap()
    }

    /// Something in it moves a little with every picture of the screen.
    pub fn move_inside(&mut self, moves: bool) {
        self.tell(if moves { "move" } else { "rest" });
    }

    /// Further to the left, by that many points.
    pub fn slide(&mut self, by: f64) {
        self.tell(&format!("slide {by}"));
        for part in [
            &mut self.area,
            &mut self.field,
            &mut self.password,
            &mut self.button,
            &mut self.light,
        ] {
            part.x -= by;
        }
    }

    /// It answers nobody until it is woken.
    pub fn sleep(&self) {
        self.signal(libc::SIGSTOP);
    }

    pub fn wake(&self) {
        self.signal(libc::SIGCONT);
    }

    pub fn quit(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }

    fn signal(&self, signal: i32) {
        // SAFETY: a process that this one started and still waits for.
        unsafe { libc::kill(self.pid(), signal) };
    }

    fn tell(&mut self, what: &str) {
        writeln!(self.hears, "{what}").unwrap();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.quit();
    }
}

fn line(says: &mut impl BufRead) -> String {
    let mut line = String::new();
    says.read_line(&mut line).unwrap();
    line.trim_end().to_owned()
}

/// The same in every program, and what `Instant` counts too.
pub fn uptime() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `now` outlives the call.
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &raw mut now) };
    now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64
}

struct Shown {
    window: Retained<NSWindow>,
    light: Retained<NSTextField>,
    is_on: Cell<bool>,
    block: Retained<NSTextField>,
    moves: Cell<bool>,
    steps: Cell<u32>,
}

impl Shown {
    fn flip(&self) {
        self.is_on.set(!self.is_on.get());
        let colour = match self.is_on.get() {
            true => NSColor::whiteColor(),
            false => NSColor::blackColor(),
        };
        self.light.setBackgroundColor(Some(&colour));
        self.light.display();
    }

    fn step(&self) {
        if self.moves.get() {
            self.steps.set(self.steps.get() + 1);
            let along = self.steps.get() * 2 % 300;
            self.block.setFrameOrigin(NSPoint::new(20.0 + f64::from(along), 6.0));
        }
    }

    fn hear(&self, order: &str) {
        match order.split_once(' ') {
            Some(("slide", by)) => {
                let corner = self.window.frame().origin;
                let by: f64 = by.parse().unwrap();
                self.window.setFrameOrigin(NSPoint::new(corner.x - by, corner.y));
            }
            _ if order == "flip" => {
                self.flip();
                say(uptime());
            }
            _ => self.moves.set(order == "move"),
        }
    }
}

fn say(what: impl std::fmt::Display) {
    println!("{what}");
    let _ = std::io::stdout().flush();
}

pub fn show() {
    let main = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let window = window(main);
    let content = window.contentView().unwrap();
    let put = |view: &NSView, [x, y, w, h]: [f64; 4]| {
        view.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(w, h)));
        content.addSubview(view);
    };
    let field = NSTextField::textFieldWithString(ns_string!("Ada Lovelace"), main);
    field.setAccessibilityLabel(Some(ns_string!("Name")));
    put(&field, [20.0, 150.0, 200.0, 24.0]);
    let password = NSSecureTextField::new(main);
    password.setStringValue(&NSString::from_str(SECRET));
    password.setAccessibilityLabel(Some(ns_string!("Password")));
    put(&password, [20.0, 110.0, 200.0, 24.0]);
    // SAFETY: there is nothing it would call.
    let button = unsafe { NSButton::buttonWithTitle_target_action(ns_string!("Sign in"), None, None, main) };
    put(&button, [230.0, 106.0, 110.0, 32.0]);
    let (light, block) = (paint(main), paint(main));
    put(&light, [20.0, 20.0, 320.0, 60.0]);
    put(&block, [20.0, 6.0, 20.0, 8.0]);
    block.setBackgroundColor(Some(&NSColor::blackColor()));

    say_place(window.frame(), main);
    let views: [&NSView; 4] = [&field, &password, &button, &light];
    for view in views {
        say_place(window.convertRectToScreen(view.frame()), main);
    }
    let shown = Shown {
        window: window.clone(),
        light,
        is_on: Cell::new(false),
        block,
        moves: Cell::new(false),
        steps: Cell::new(0),
    };
    shown.flip();
    let shown = Arc::new(MainThreadBound::new(shown, main));
    let moving = shown.clone();
    let step = RcBlock::new(move |_| moving.get(MainThreadMarker::new().unwrap()).step());
    // SAFETY: a timer of the main run loop calls it on the main thread.
    let _timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &step) };
    thread::spawn(move || {
        for order in std::io::stdin().lines().map_while(Result::ok) {
            let shown = shown.clone();
            DispatchQueue::main().exec_async(move || shown.get(MainThreadMarker::new().unwrap()).hear(&order));
        }
        // Whoever opened it is gone.
        std::process::exit(0);
    });
    window.orderFrontRegardless();
    app.run();
}

/// At the bottom right, and as bright on every Mac.
fn window(main: MainThreadMarker) -> Retained<NSWindow> {
    let free = NSScreen::mainScreen(main).unwrap().visibleFrame();
    let corner = NSPoint::new(free.origin.x + free.size.width - 380.0, free.origin.y + 20.0);
    // SAFETY: an ordinary window, released once by `Retained`.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            NSRect::new(corner, NSSize::new(360.0, 200.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(ns_string!("Freefall test"));
    // SAFETY: a name of the system.
    let bright = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
    window.setAppearance(bright.as_deref());
    window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces);
    window
}

/// An area of one colour, which accessibility does not know.
fn paint(main: MainThreadMarker) -> Retained<NSTextField> {
    let area = NSTextField::labelWithString(ns_string!(""), main);
    area.setDrawsBackground(true);
    area.setAccessibilityElement(false);
    area
}

/// As the rest of the Mac counts: from the top left.
fn say_place(of: NSRect, main: MainThreadMarker) {
    let screens = NSScreen::screens(main);
    let top = screens.objectAtIndex(0).frame().size.height - of.origin.y - of.size.height;
    say(format!("{} {top} {} {}", of.origin.x, of.size.width, of.size.height));
}
