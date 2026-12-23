//! How far a page moves, in a window of WebKit, as in Safari, and in a Chrome
//! with a profile of its own. They open behind everything else and close again.
//!
//! `FREEFALL_MAC=1 cargo test -p freefall-hands --test scroll`
//!
//! It needs the permissions of the app, for the terminal that runs it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|arg| arg == webkit::ARGUMENT) {
        webkit::show();
    } else {
        freefall_system::testing::on_this_mac("it scrolls a page in windows of its own", scroll::try_all);
    }
}

/// It says in its title how far down it is, and how much of it can be seen.
#[cfg(target_os = "macos")]
const PAGE: &str = include_str!("parts.html");

#[cfg(target_os = "macos")]
mod scroll {
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use freefall_hands::{
        Action, Brake, Done, Layout, MacFrames, MacWorkspace, Order, Quartz, Refusal, Runner, Scope, Target,
    };
    use freefall_lines::Reach;
    use freefall_protocol::Mode;
    use freefall_system::{Desk, Handle, Mac, OwnWindows, Point};
    use objc2::MainThreadMarker;

    const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

    /// Nothing of the user's Chrome: not its windows, its profile or its keys.
    /// It draws also when other windows cover it.
    const OF_ITS_OWN: [&str; 9] = [
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-search-engine-choice-screen",
        "--use-mock-keychain",
        "--disable-sync",
        "--disable-component-update",
        "--disable-backgrounding-occluded-windows",
        "--window-size=1000,800",
        "--window-position=120,80",
    ];

    /// A line of the page moves at most this much more or less: browsers
    /// round.
    const ABOUT: i32 = 2;

    pub fn try_all() {
        let itself = std::env::current_exe().unwrap();
        let mut wrong = try_in("WebKit", Command::new(itself).arg(crate::webkit::ARGUMENT));
        if Path::new(CHROME).exists() {
            let folder = tempfile::tempdir().unwrap();
            let page = folder.path().join("parts.html");
            std::fs::write(&page, crate::PAGE).unwrap();
            let mut chrome = Command::new(CHROME);
            chrome.arg(format!("--user-data-dir={}", folder.path().display()));
            wrong += try_in("Chrome", chrome.args(OF_ITS_OWN).arg(page));
        } else {
            println!("left out: there is no Chrome");
        }
        assert_eq!(wrong, 0, "so many went somewhere else");
        println!("all of it works");
    }

    /// How many scrolls did not go where they were told.
    fn try_in(name: &str, browser: &mut Command) -> usize {
        println!("{name}");
        let desk: Arc<dyn Desk> = Arc::new(Mac);
        let in_front = desk.front();
        let mut page = Page::open(browser, desk.clone());
        for points in [100, 400, 800] {
            page.goes(Reach::Pixels(0, points.into()), points);
        }
        let shown = page.shown();
        page.goes(Reach::Pages(1.0), shown * 9 / 10);
        page.goes(Reach::Pages(-0.5), -shown * 9 / 20);
        for (reach, there) in [
            (Reach::NextSection, 2000),
            (Reach::NextSection, 3000),
            (Reach::PreviousSection, 2000),
            (Reach::Words("part 9".into()), 9000),
            (Reach::Words("what part 11 says".into()), 11_026),
        ] {
            page.goes_to(reach, there);
        }
        page.goes_to_its_end();
        page.goes_to(Reach::Words("Part 6".into()), 6000);
        page.goes(Reach::Top, -page.at());
        let wrong = page.wrong;
        drop(page);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(desk.front(), in_front, "it stayed behind, or gave the front back");
        wrong
    }

    /// Closed again, whatever happens.
    struct Page {
        browser: Child,
        desk: Arc<dyn Desk>,
        runner: Runner,
        middle: Point,
        wrong: usize,
    }

    impl Drop for Page {
        fn drop(&mut self) {
            let _ = self.browser.kill();
            let _ = self.browser.wait();
        }
    }

    impl Page {
        fn open(browser: &mut Command, desk: Arc<dyn Desk>) -> Page {
            let quiet = browser.stdout(Stdio::null()).stderr(Stdio::null());
            let browser = quiet.spawn().unwrap();
            let (layout, _following) = Layout::follow(MainThreadMarker::new().unwrap());
            let quartz = Quartz::new(desk.clone(), layout);
            let workspace = MacWorkspace::new(desk.clone());
            let mut page = Page {
                runner: Runner::new(
                    desk.clone(),
                    OwnWindows::default(),
                    Box::new(quartz),
                    Box::new(workspace),
                    Box::new(MacFrames),
                ),
                middle: Point::new(0.0, 0.0),
                wrong: 0,
                browser,
                desk,
            };
            page.middle = page.wait_for("the page", |page| {
                let area = page.window()?.facts()?.area?;
                let middle = area.center();
                // It says what is in it only some time after it was asked first.
                let mut around = page.app().at(middle)?.outwards();
                let web = around.find(|(_, facts)| facts.role == "AXWebArea")?.0;
                let headings = web.headings(20).ok()??;
                (page.says()?.1 > 0 && headings.len() >= 12).then_some(middle)
            });
            page
        }

        fn app(&self) -> Handle {
            self.desk.elements(self.browser.id() as i32)
        }

        fn window(&self) -> Option<Handle> {
            self.app().windows().into_iter().next()
        }

        /// How far down it is, and how much of it can be seen.
        fn says(&self) -> Option<(i32, i32)> {
            let title = self.window()?.text("AXTitle")?;
            let mut numbers = title.strip_prefix("at ")?.split(' ').map(str::parse);
            Some((numbers.next()?.ok()?, numbers.nth(1)?.ok()?))
        }

        fn at(&self) -> i32 {
            self.says().unwrap().0
        }

        fn shown(&self) -> i32 {
            self.says().unwrap().1
        }

        fn wait_for<T>(&self, what: &str, there: impl Fn(&Page) -> Option<T>) -> T {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(15) {
                if let Some(there) = there(self) {
                    return there;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("{what} does not show")
        }

        fn goes(&mut self, reach: Reach, far: i32) {
            let there = self.at() + far;
            self.comes_to(reach, there);
        }

        /// What is `there` in the page stands a tenth below the top of what can
        /// be seen.
        fn goes_to(&mut self, reach: Reach, there: i32) {
            self.comes_to(reach, there - self.shown() / 10);
        }

        fn goes_to_its_end(&mut self) {
            self.comes_to(Reach::Bottom, 14_000 - self.shown());
        }

        fn comes_to(&mut self, reach: Reach, there: i32) {
            let (before, start) = (self.at(), Instant::now());
            let done = self.scroll(&reach);
            let took = start.elapsed();
            let at = self.once_still();
            let is_there = done.is_ok() && (at - there).abs() <= ABOUT;
            let judged = match is_there {
                true => String::new(),
                false => format!("  WRONG, it is {there} ({done:?})"),
            };
            println!("{took:>9.1?}  {before:>6} -> {at:<6} {reach}{judged}");
            self.wrong += usize::from(!is_there);
        }

        fn scroll(&mut self, reach: &Reach) -> Result<Done, Refusal> {
            let (by, reach) = match reach {
                Reach::Pixels(right, down) => ((*right as f64, *down as f64), None),
                reach => ((0.0, 1.0), Some(reach.clone())),
            };
            let at = self.middle;
            let order = Order::Act(Action::Scroll { at, by, reach });
            let app = Target {
                name: "the browser of the test".into(),
                shared: self.desk.process(self.browser.id() as i32),
            };
            let scope = Scope {
                mode: Mode::Background,
                app: Some(app),
                sees_itself: false,
            };
            self.runner.run(&order, &scope, &Brake::default().ticket())
        }

        /// How far down it is once it did not move for a while.
        fn once_still(&self) -> i32 {
            let (mut last, mut since) = (self.at(), Instant::now());
            while since.elapsed() < Duration::from_millis(300) {
                std::thread::sleep(Duration::from_millis(20));
                match self.at() {
                    now if now == last => {}
                    now => (last, since) = (now, Instant::now()),
                }
            }
            last
        }
    }
}

/// A window that shows the page and says in its title what the page says. It
/// never comes to the front.
#[cfg(target_os = "macos")]
mod webkit {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use freefall_system::testing::app_behind;
    use objc2::rc::{Allocated, Retained};
    use objc2::{MainThreadMarker, MainThreadOnly, extern_class, extern_methods};
    use objc2_app_kit::{NSBackingStoreType, NSResponder, NSView, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL};

    pub const ARGUMENT: &str = "--page";

    #[link(name = "WebKit", kind = "framework")]
    unsafe extern "C" {}

    extern_class!(
        // SAFETY: that is what it is made of, and it is for the main thread.
        #[unsafe(super(NSView, NSResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        struct WKWebView;
    );

    impl WKWebView {
        extern_methods!(
            // SAFETY: these are its methods.
            #[unsafe(method(initWithFrame:))]
            #[unsafe(method_family = init)]
            fn init(this: Allocated<Self>, frame: NSRect) -> Retained<Self>;

            #[unsafe(method(loadHTMLString:baseURL:))]
            #[unsafe(method_family = none)]
            fn load(&self, page: &NSString, base: Option<&NSURL>) -> Option<Retained<NSObject>>;

            #[unsafe(method(title))]
            #[unsafe(method_family = none)]
            fn title(&self) -> Option<Retained<NSString>>;
        );
    }

    pub fn show() {
        let main = MainThreadMarker::new().unwrap();
        let app = app_behind(main);
        let area = NSRect::new(NSPoint::new(120.0, 120.0), NSSize::new(900.0, 700.0));
        // SAFETY: an ordinary window, released once by `Retained`.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                area,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        let view = WKWebView::init(WKWebView::alloc(main), area);
        window.setContentView(Some(&view));
        view.load(&NSString::from_str(crate::PAGE), None);
        window.orderFrontRegardless();
        let tell = RcBlock::new(move |_: NonNull<NSTimer>| {
            if let Some(title) = view.title() {
                window.setTitle(&title);
            }
        });
        // SAFETY: the block stays on this thread, where the timer runs.
        let _telling = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.02, true, &tell) };
        app.run();
    }
}
