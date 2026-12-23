//! The windows over the screen, as AppKit has them. None of them is ever
//! shown, so this runs anywhere.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod appkit;

#[cfg(target_os = "macos")]
fn main() {
    windows::try_all();
}

#[cfg(target_os = "macos")]
mod windows {
    use std::collections::BTreeSet;
    use std::ptr::null_mut;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use freefall_lines::testing::line;
    use freefall_protocol::Label;
    use freefall_protocol::brain::InkShape;
    use freefall_stage::testing::to_do;
    use freefall_stage::{Choices, Landing, Overlay, Stage, TextSize, Touch, Waits, WhatsNew};
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Display, EVENT_TAG, OwnWindows, Point, Rect};
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::{
        NSAccessibility, NSAccessibilityElement, NSAccessibilityStaticTextRole, NSApplication, NSButton, NSCell,
        NSCursor, NSEvent, NSEventModifierFlags, NSEventType, NSFont, NSFontAttributeName, NSTextView,
        NSTrackingAreaOptions, NSView, NSWindow, NSWindowSharingType,
    };
    use objc2_core_graphics::{CGEvent, CGEventField};
    use objc2_foundation::{NSArray, NSPoint, NSRange, NSRect, NSString, ns_string};
    use objc2_quartz_core::{CAGradientLayer, CALayer};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use crate::appkit::{parts_of, text_in, windows, words};

    const MAIN: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1512.0, 982.0),
        scale: 2.0,
    };
    const LEFT: Display = Display {
        id: 2,
        area: Rect::new(-1920.0, 100.0, 1920.0, 1080.0),
        scale: 1.0,
    };
    const ABOVE: Display = Display {
        id: 3,
        area: Rect::new(200.0, -1440.0, 2560.0, 1440.0),
        scale: 2.0,
    };
    /// A place on the main display with nothing to press.
    const AWAY: Point = Point::new(700.0, 500.0);

    // Over the menu bar, and one over the other.
    const DRAWINGS: isize = 997;
    const LIST: isize = 998;
    const ANSWER: isize = 999;
    const COMPANION: isize = 1000;
    const CATCHER: isize = 1001;

    pub fn try_all() {
        let marker = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(marker);
        for (name, test) in TESTS {
            autoreleasepool(|_| test(marker));
            assert_eq!(windows(marker).len(), 0, "{name}: all of it goes with the overlay");
            println!("{name} ... ok");
        }
    }

    type Test = fn(MainThreadMarker);

    const TESTS: [(&str, Test); 38] = [
        ("each display has its own window", each_display_has_its_own_window),
        (
            "a full-screen window has no picture",
            a_full_screen_window_has_no_picture,
        ),
        ("nothing to show, no window", nothing_to_show_no_window),
        ("the displays wake up", the_displays_wake_up),
        (
            "an answer stays when its display goes",
            an_answer_stays_when_its_display_goes,
        ),
        ("an answer has its corner", an_answer_has_its_corner),
        ("an answer begins beside its sign", an_answer_begins_beside_its_sign),
        ("an answer hides no words", an_answer_hides_no_words),
        ("a long answer dissolves", a_long_answer_dissolves),
        ("a cap at an edge is whole", a_cap_at_an_edge_is_whole),
        ("a line under what matters", a_line_under_what_matters),
        ("the size of what is read", the_size_of_what_is_read),
        ("what fits has no bar", what_fits_has_no_bar),
        (
            "a large answer fits on a small display",
            a_large_answer_fits_on_a_small_display,
        ),
        ("pictures of the screen", pictures_of_the_screen),
        ("a yes comes only from the user", a_yes_comes_only_from_the_user),
        ("the agent clicks through", the_agent_clicks_through),
        ("a click takes a drawing away", a_click_takes_a_drawing_away),
        ("a button has the arrow", a_button_has_the_arrow),
        ("buttons come with the pointer", buttons_come_with_the_pointer),
        ("buttons hide no words", buttons_hide_no_words),
        ("what the user does with an answer", what_the_user_does_with_an_answer),
        ("the agent takes its answer away", the_agent_takes_its_answer_away),
        (
            "what did not work is there to be read",
            what_did_not_work_is_there_to_be_read,
        ),
        ("what is read waits for the pointer", what_is_read_waits_for_the_pointer),
        ("what VoiceOver finds", what_voice_over_finds),
        ("what VoiceOver finds on a card", what_voice_over_finds_on_a_card),
        ("a list has its corner", a_list_has_its_corner),
        ("an answer goes below the list", an_answer_goes_below_the_list),
        ("a list makes room for the agent", a_list_makes_room_for_the_agent),
        ("a list grows softly", a_list_grows_softly),
        ("the user closes the list", the_user_closes_the_list),
        ("what waits is a line", what_waits_is_a_line),
        ("the user hides what waits", the_user_hides_what_waits),
        ("what is new is a list to try", what_is_new_is_a_list_to_try),
        ("what VoiceOver finds in a list", what_voice_over_finds_in_a_list),
        ("a long list fits on its display", a_long_list_fits_on_its_display),
        ("a list costs nothing at rest", a_list_costs_nothing_at_rest),
    ];

    struct World {
        marker: MainThreadMarker,
        desk: Arc<FakeDesk>,
        stage: Stage,
        overlay: Overlay,
        own: OwnWindows,
        touches: UnboundedReceiver<Touch>,
        posting: Arc<AtomicBool>,
        start: Instant,
    }

    impl World {
        fn new(marker: MainThreadMarker) -> World {
            // A click counts by the clock of the Mac: by then the user had
            // time to read what came up at the start.
            let start = Instant::now() - Duration::from_secs(1);
            let desk = Arc::new(FakeDesk::new());
            desk.have_displays(&[MAIN, LEFT, ABOVE]);
            let (stage, scenes) = Stage::new(Choices::default(), start);
            let own = OwnWindows::default();
            let (touch, touches) = unbounded_channel();
            let posting = Arc::new(AtomicBool::new(false));
            let is_posting = {
                let posting = posting.clone();
                Arc::new(move || posting.load(Ordering::Relaxed))
            };
            let overlay = Overlay::unseen(marker, desk.clone(), scenes, own.clone(), touch, is_posting);
            World {
                marker,
                desk,
                stage,
                overlay,
                own,
                touches,
                posting,
                start,
            }
        }

        /// So long after the start, with the pointer there. Gives back when it
        /// wants the next one.
        fn frame(&self, pointer: Point, ms: u64) -> Option<Instant> {
            self.moved(pointer, false, ms)
        }

        /// By Freefall itself, or by the user.
        fn moved(&self, pointer: Point, is_posted: bool, ms: u64) -> Option<Instant> {
            self.desk.point(pointer);
            self.overlay.moved(is_posted);
            autoreleasepool(|_| self.overlay.frame(self.start + Duration::from_millis(ms)))
        }

        fn draw(&mut self, text: &str, on: Display) {
            self.draw_at(text, on, 0);
        }

        fn draw_at(&mut self, text: &str, on: Display, ms: u64) {
            let picture = on.picture_of(on.area, on.area.w as u32);
            let landing = Landing::find(&*self.desk, &line(text), Some(picture), None, None, |_| Vec::new());
            let now = self.start + Duration::from_millis(ms);
            self.stage.draw(landing, now).unwrap();
        }

        fn failed(&mut self, what: &str, tried: &[&str]) {
            let tried: Vec<String> = tried.iter().map(|&tried| tried.to_owned()).collect();
            let landing = Landing::of_failure(&*self.desk, what, &tried);
            self.stage.draw(landing, self.start).unwrap();
        }

        fn plan(&mut self, steps: &[&str], done: usize, ms: u64) {
            self.stage
                .plan(&to_do(steps, done), self.start + Duration::from_millis(ms));
        }

        fn label(&mut self, label: Label, ms: u64) {
            self.stage.label(label, self.start + Duration::from_millis(ms));
        }

        /// It does there what the user did.
        fn touched(&mut self, touch: &Touch, ms: u64) {
            self.stage.touched(touch, self.start + Duration::from_millis(ms));
        }

        fn windows_at(&self, level: isize) -> Vec<Retained<NSWindow>> {
            let mut windows = windows(self.marker);
            windows.retain(|window| window.level() == level);
            windows
        }

        fn window_at(&self, level: isize) -> Retained<NSWindow> {
            let mut windows = self.windows_at(level);
            assert_eq!(windows.len(), 1, "at {level}");
            windows.remove(0)
        }

        /// What VoiceOver finds in the window at that level.
        fn parts(&self, level: isize) -> Vec<Retained<NSAccessibilityElement>> {
            parts_of(&*self.window_at(level).contentView().unwrap())
        }

        /// The middle of a button of the pill.
        fn button(&self, says: &str) -> Point {
            let buttons = self
                .parts(COMPANION)
                .iter()
                .flat_map(|part| parts_of(&**part))
                .collect::<Vec<_>>();
            let button = buttons.iter().find(|button| words(button) == says);
            let area = button.unwrap_or_else(|| panic!("no {says}")).accessibilityFrame();
            let middle = area.origin.y + area.size.height / 2.0;
            Point::new(area.origin.x + area.size.width / 2.0, MAIN.area.h - middle)
        }

        /// Where the answer is, from the top left corner of the main display.
        fn answer(&self) -> Rect {
            area_of(&self.window_at(ANSWER), MAIN)
        }

        /// Where the list is. Its shadow is in its window too.
        fn list(&self) -> Rect {
            self.list_on(MAIN)
        }

        /// Where one sees its card. The window has room for what it was before.
        fn card(&self) -> Rect {
            autoreleasepool(|_| {
                let window = self.window_at(LIST);
                let card = window.contentView().unwrap().subviews().objectAtIndex(0).frame();
                let around = area_of(&window, MAIN);
                Rect::new(
                    around.x + card.origin.x,
                    around.y + card.origin.y,
                    card.size.width,
                    card.size.height,
                )
            })
        }

        /// Whether what is on its card ends where that does.
        fn has_edge(&self) -> bool {
            autoreleasepool(|_| {
                let around = self.window_at(LIST).contentView().unwrap();
                around.subviews().objectAtIndex(0).clipsToBounds()
            })
        }

        /// The same where that is the main display.
        fn list_on(&self, main: Display) -> Rect {
            area_of(&self.window_at(LIST), main).grown(-60.0)
        }

        fn touch(&mut self) -> Option<Touch> {
            self.touches.try_recv().ok()
        }

        /// In the window that takes the user's clicks. AppKit gives none to
        /// one that is not shown, so what is in it gets them.
        fn click(&self, at: Point) {
            autoreleasepool(|_| {
                let catcher = self.window_at(CATCHER);
                let view = catcher.contentView().unwrap();
                view.mouseDown(&click(&catcher, NSEventType::LeftMouseDown, at));
                view.mouseUp(&click(&catcher, NSEventType::LeftMouseUp, at));
            });
        }
    }

    fn click(window: &NSWindow, kind: NSEventType, at: Point) -> Retained<NSEvent> {
        let place = window.convertPointFromScreen(NSPoint::new(at.x, MAIN.area.h - at.y));
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            place,
            NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        );
        event.unwrap()
    }

    /// With cmd held, but for Esc.
    fn key(code: u16, letter: &str, is_posted: bool) -> Retained<NSEvent> {
        let flags = if code == 53 {
            NSEventModifierFlags::empty()
        } else {
            NSEventModifierFlags::Command
        };
        let letter = NSString::from_str(letter);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            flags,
            0.0,
            0,
            None,
            &letter,
            &letter,
            false,
            code,
        );
        let event = event.unwrap();
        if is_posted { posted(&event) } else { event }
    }

    /// The same by the agent.
    fn posted(event: &NSEvent) -> Retained<NSEvent> {
        let event = event.CGEvent();
        CGEvent::set_integer_value_field(event.as_deref(), CGEventField::EventSourceUserData, EVENT_TAG);
        NSEvent::eventWithCGEvent(&event.unwrap()).unwrap()
    }

    fn frame_of(window: &NSWindow) -> [f64; 4] {
        let area = window.frame();
        [area.origin.x, area.origin.y, area.size.width, area.size.height]
    }

    /// From the top left corner of the main display.
    fn area_of(window: &NSWindow, main: Display) -> Rect {
        let [x, y, w, h] = frame_of(window);
        Rect::new(x, main.area.h - y - h, w, h)
    }

    fn numbers(windows: &[Retained<NSWindow>]) -> BTreeSet<u32> {
        windows.iter().map(|window| window.windowNumber() as u32).collect()
    }

    fn each_display_has_its_own_window(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        for display in [MAIN, LEFT, ABOVE] {
            world.draw("box 100 100 200 80", display);
        }
        world.frame(AWAY, 700);
        let drawings = world.windows_at(DRAWINGS);
        let frames: Vec<_> = drawings.iter().map(|window| frame_of(window)).collect();
        assert_eq!(
            frames,
            [
                [0.0, 0.0, 1512.0, 982.0],
                [-1920.0, -198.0, 1920.0, 1080.0],
                [200.0, 982.0, 2560.0, 1440.0],
            ]
        );
        let companion = world.window_at(COMPANION);
        assert_eq!(frame_of(&companion), frames[0], "where the pointer is");
        let windows: Vec<_> = drawings.iter().cloned().chain([companion]).collect();
        for window in &windows {
            assert!(window.ignoresMouseEvents() && !window.canBecomeKeyWindow() && !window.canBecomeMainWindow());
        }

        drop((windows, drawings));
        for ms in 0..200 {
            world.frame(Point::new(-500.0, 500.0), 800 + 16 * ms);
        }
        assert_eq!(
            frame_of(&world.window_at(COMPANION)),
            frames[1],
            "it goes with the pointer"
        );
    }

    /// One of the size of a display would take tens of megabytes.
    fn a_full_screen_window_has_no_picture(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("box 100 100 200 80 \"Search\"", MAIN);
        world.draw("card 400 400 \"Save it first.\"", MAIN);
        let look = Landing::of_look(&*world.desk, InkShape::Circle, MAIN.area, Duration::from_secs(5), None);
        world.stage.draw(look, world.start).unwrap();
        world.stage.label(Label::Working, world.start);
        world.stage.say("Opening the budget.", world.start);
        world.frame(AWAY, 700);
        let windows = [world.windows_at(DRAWINGS), world.windows_at(COMPANION)].concat();
        assert_eq!(windows.len(), 3);
        for window in windows {
            window.display();
            let view = window.contentView().unwrap();
            // SAFETY: the window holds the view that is around this one.
            let all = unsafe { view.superview() }.unwrap().layer().unwrap();
            let mut pictures = Vec::new();
            pictures_in(&all, &mut pictures);
            let is_of_words = |[wide, high]: &[f64; 2]| *wide < 450.0 && *high < 48.0;
            assert!(pictures.iter().all(is_of_words), "{pictures:?}");
        }
    }

    /// How large each picture is that a layer or one inside of it has.
    fn pictures_in(layer: &CALayer, found: &mut Vec<[f64; 2]>) {
        layer.displayIfNeeded();
        // SAFETY: it is only asked whether there is one.
        if unsafe { layer.contents() }.is_some() {
            let size = layer.bounds().size;
            found.push([size.width, size.height]);
        }
        // SAFETY: nobody changes them meanwhile.
        for inside in unsafe { layer.sublayers() }.iter().flatten() {
            pictures_in(&inside, found);
        }
    }

    fn nothing_to_show_no_window(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        let count = || windows(marker).len();
        world.frame(AWAY, 0);
        assert_eq!(count(), 0);
        world.draw("box 100 100 200 80", MAIN);
        world.frame(AWAY, 700);
        assert_eq!(count(), 1);
        world.frame(AWAY, 10_000);
        assert_eq!(count(), 0, "it has faded");
        assert_eq!(world.own.drawings(), BTreeSet::new());
    }

    fn the_displays_wake_up(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.frame(AWAY, 0);
        world.desk.have_displays(&[]);
        world.overlay.looks_different();
        world.frame(AWAY, 10);
        assert_eq!(windows(marker).len(), 0, "a Mac that sleeps has none");
        world.stage.label(Label::Working, world.start);
        world.frame(AWAY, 20);
        world.desk.have_displays(&[MAIN]);
        world.frame(AWAY, 30);
        assert_eq!(world.windows_at(COMPANION).len(), 1, "also when nobody says so");
    }

    fn an_answer_stays_when_its_display_goes(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("answer 400 400 \"It is done.\"", LEFT);
        world.frame(AWAY, 700);
        assert!(frame_of(&world.window_at(ANSWER))[0] < 0.0);
        world.desk.have_displays(&[MAIN]);
        world.overlay.looks_different();
        world.frame(AWAY, 710);
        let [x, y, w, h] = frame_of(&world.window_at(ANSWER));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= MAIN.area.w && y + h <= MAIN.area.h);
    }

    fn an_answer_has_its_corner(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let corner = |answer: Rect| (MAIN.area.w - answer.right(), answer.y);
        for (n, text) in [
            "\"It is done.\"",
            "320 180 \"It is **here**.\"",
            "900 700 \"And there.\"",
        ]
        .iter()
        .enumerate()
        {
            let ms = 100 * n as u64;
            world.draw_at(&format!("answer {text}"), MAIN, ms);
            world.frame(AWAY, ms);
            assert_eq!(world.windows_at(ANSWER).len(), 1, "one at a time");
            assert_eq!(corner(world.answer()), (16.0, 40.0), "{text}");
        }
        world.draw_at("answer 1400 60 \"This one.\"", MAIN, 400);
        world.frame(AWAY, 400);
        assert_eq!(world.answer().x, 16.0, "it does not hide what it is about");
    }

    fn an_answer_begins_beside_its_sign(marker: MainThreadMarker) {
        let seen = |words: &str| {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.draw(&format!("answer {words}"), MAIN);
                world.frame(AWAY, 700);
                let (area, card) = (world.answer(), world.window_at(ANSWER));
                let text = text_in(&card.contentView().unwrap()).unwrap();
                let close = button_of(&card, "Dismiss the answer (Esc)");
                let letters = letters_of(&text);
                let left = letters.iter().map(|ink| ink.x).fold(f64::MAX, f64::min);
                let right = letters.iter().map(|ink| ink.right()).fold(0.0, f64::max);
                // Its height, where its words begin and end, how far down the
                // first line is, and where the button is that closes it.
                let line = area.h - first_line(&text).center().y;
                (area.h, [left, right], line, [close.x - area.x, close.y - area.y])
            })
        };
        let near = |this: f64, that: f64| (this - that).abs() < 1.5;
        let (high, [left, _], line, close) = seen("\"It is **done**.\"");
        assert_eq!(
            (high, line, close),
            (48.0, 24.0, [356.0, 24.0]),
            "as a line of the list"
        );
        assert!(near(left, 44.0), "{left}");
        let (_, [left, _], line, _) = seen("\"## Today\\n- Lunch\\n\\nIt is all.\"");
        assert!(near(left, 44.0) && line == 24.0, "{left} {line}");
        let (high, [_, right], line, close) = seen("\"تم ذلك.\"");
        assert_eq!(
            (high, line, close),
            (48.0, 24.0, [24.0, 24.0]),
            "it begins at the right"
        );
        assert!(near(right, 380.0 - 44.0), "{right}");
        // These have no room there: what goes from side to side, what scrolls,
        // and what has a sign of its own.
        let long = format!("\"{}\"", "One more line of it. ".repeat(60));
        for words in [
            "\"```\\nls\\n```\"",
            "\"---\\nIt is.\"",
            &long,
            "\"It is.\" icon=star.fill",
        ] {
            let (_, [left, _], line, close) = seen(words);
            assert!(left < 34.0 && line > 37.0 + 12.0, "{words}: {left} {line}");
            assert_eq!(close, [356.0, 24.0]);
        }
    }

    fn an_answer_hides_no_words(marker: MainThreadMarker) {
        let label = "box 1100 60 100 40 \"Search\"";
        let answer = "answer \"It is **done**.\"";
        for [first, second] in [[label, answer], [answer, label]] {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.draw(first, MAIN);
                world.frame(AWAY, 0);
                world.draw(second, MAIN);
                world.frame(AWAY, 700);
                let answer = world.answer();
                let words = Rect::new(1210.0, 67.0, 80.0, 26.0);
                assert_eq!(answer.common(words), None, "{first} is there first");
                world.frame(AWAY, 900);
                assert_eq!(world.answer(), answer, "it stays there");
            });
        }
    }

    fn a_long_answer_dissolves(marker: MainThreadMarker) {
        let long = "One more line of it. ".repeat(60);
        for (words, is_long) in [("It is done.", false), (&long, true)] {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.draw(&format!("answer 400 400 \"{words}\""), MAIN);
                world.frame(AWAY, 700);
                let text = text_in(&world.window_at(ANSWER).contentView().unwrap()).unwrap();
                let scroll = text.enclosingScrollView().unwrap();
                // Whether it dissolves at its upper edge, and at its lower one.
                let ends = || {
                    let mask = scroll.layer().unwrap().mask().unwrap();
                    let places = mask.downcast::<CAGradientLayer>().unwrap().locations().unwrap();
                    let place = |n: usize| places.objectAtIndex(n).doubleValue();
                    [place(3) > 0.0, place(4) < 1.0]
                };
                assert_eq!(ends(), [false, is_long]);
                // As it was measured, also where bars take room from a text.
                let widths = [text.frame(), scroll.contentView().frame()].map(|area| area.size.width);
                assert_eq!(widths, if is_long { [380.0, 380.0] } else { [354.0, 354.0] });
                text.scrollRangeToVisible(NSRange::new(text.string().length(), 0));
                assert_eq!(ends(), [is_long, false]);
            });
        }
    }

    fn a_cap_at_an_edge_is_whole(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("answer \"`notes.md` has it.\"", MAIN);
        world.frame(AWAY, 700);
        let card = world.window_at(ANSWER);
        card.display();
        let text = text_in(&card.contentView().unwrap()).unwrap().layer().unwrap();
        text.displayIfNeeded();
        // SAFETY: nobody changes them meanwhile.
        for letters in unsafe { text.sublayers() }.iter().flatten() {
            let area = letters.frame();
            assert!(area.origin.x <= 13.0 && area.max().x >= 18.0 + 70.0, "{area:?}");
        }
    }

    fn a_line_under_what_matters(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let hours = "\\n- **10:00** Review of the budget".repeat(20);
        world.draw(&format!("answer \"## Today{hours}\""), MAIN);
        // How long each line is, on the sheet under the text, and whether the
        // next frame comes at once.
        let lines = |world: &World, ms: u64| -> (Vec<f64>, bool) {
            let next = world.frame(AWAY, ms);
            let text = text_in(&world.window_at(ANSWER).contentView().unwrap()).unwrap();
            let scroll = text.enclosingScrollView().unwrap();
            let sheet = scroll.documentView().unwrap();
            assert_eq!(
                sheet.frame().size.height,
                text.frame().size.height,
                "they scroll together"
            );
            // SAFETY: nobody changes them meanwhile.
            let layers = unsafe { sheet.layer().unwrap().sublayers() }.unwrap().to_vec();
            let lines = layers
                .into_iter()
                .filter_map(|layer| layer.downcast::<CAGradientLayer>().ok());
            let long = |line: &CAGradientLayer| if line.isHidden() { 0.0 } else { line.frame().size.width };
            let is_next = next == Some(world.start + Duration::from_millis(ms));
            (lines.map(|line| long(&line)).collect(), is_next)
        };
        let [(none, _), (half, goes_on), (all, _)] = [150, 270, 390].map(|ms| lines(&world, ms));
        assert_eq!(all.len(), 20, "none is under the title");
        assert!(all.iter().all(|long| *long > 30.0 && *long < 60.0), "{all:?}");
        assert!(
            none.iter().all(|long| *long == 0.0),
            "they wait until the card is there"
        );
        assert!(
            half.iter().zip(&all).all(|(half, all)| (half - all / 2.0).abs() < 0.5),
            "{half:?} {all:?}"
        );
        assert!(goes_on, "until all of them is there");
        assert_eq!(lines(&world, 700), (all, false));
    }

    fn the_size_of_what_is_read(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let answer = "It is **done**, and it has taken an hour. ".repeat(4);
        world.draw(&format!("answer \"{answer}\""), MAIN);
        world.stage.label(Label::Working, world.start);
        world.frame(AWAY, 900);
        // How wide and high the card and the button of the pill are, where the
        // card is, and how high its text is in points of its own.
        let seen = |world: &World| {
            let card = world.window_at(ANSWER);
            assert_eq!(card.alphaValue(), 1.0);
            let area = world.answer();
            let text = text_in(&card.contentView().unwrap()).unwrap();
            let bar = text.enclosingScrollView().unwrap().verticalScroller().unwrap();
            assert!(bar.isHidden(), "all of it shows");
            let text = text.frame().size;
            assert_eq!((MAIN.area.w - area.right(), area.y, text.width), (16.0, 40.0, 354.0));
            let stop = parts_of(&*world.parts(COMPANION)[0]).remove(0).accessibilityFrame();
            [area.w, area.h, stop.size.width, text.height]
        };
        let usual = seen(&world);
        for (size, by) in [
            (TextSize::Large, 1.25),
            (TextSize::ExtraLarge, 1.5),
            (TextSize::Standard, 1.0),
        ] {
            world.stage.choose(Choices {
                text_size: size,
                ..Choices::default()
            });
            world.frame(AWAY, 1000);
            let now = seen(&world);
            assert_eq!([now[0], now[2]], [usual[0] * by, usual[2] * by]);
            assert!((now[1] - usual[1] * by).abs() <= 3.0, "{size:?}: {now:?}");
            assert!((now[3] - usual[3]).abs() <= 2.0, "it has the same lines: {now:?}");
        }
        assert_eq!(seen(&world), usual);
    }

    fn what_fits_has_no_bar(marker: MainThreadMarker) {
        // Whether there is one, how high the text and its room are, and how far
        // it scrolls.
        let seen = |on: Display, text_size: TextSize, count: usize| {
            let mut world = World::new(marker);
            world.stage.choose(Choices {
                text_size,
                ..Choices::default()
            });
            let answer = "It has taken an hour. ".repeat(count);
            world.draw(&format!("answer \"{answer}\""), on);
            world.frame(AWAY, 900);
            let text = text_in(&world.window_at(ANSWER).contentView().unwrap()).unwrap();
            let scroll = text.enclosingScrollView().unwrap();
            let areas = [scroll.documentView().unwrap().frame(), scroll.contentView().bounds()];
            let [all, room] = areas.map(|area| area.size.height);
            let has_bar = !scroll.verticalScroller().unwrap().isHidden();
            let clip = scroll.contentView();
            let far = NSRect::new(NSPoint::new(0.0, 9000.0), clip.bounds().size);
            (has_bar, all, room, clip.constrainBoundsRect(far).origin.y)
        };
        let sizes = [
            (TextSize::Standard, 1.0),
            (TextSize::Large, 1.25),
            (TextSize::ExtraLarge, 1.5),
        ];
        for (on, (size, by)) in [MAIN, LEFT].into_iter().flat_map(|on| sizes.map(|size| (on, size))) {
            for count in [1, 4, 7, 10, 13, 60] {
                // The windows of one are gone before those of the next come.
                let (has_bar, all, room, end) = autoreleasepool(|_| seen(on, size, count));
                let what = format!("{size:?}, {count}: {all} in {room}, and up to {end}");
                assert_eq!(has_bar, count == 60, "{what}");
                if has_bar {
                    // It comes to rest where its letters are sharp.
                    let pixels = end * on.scale * by;
                    assert!(end > 0.0 && (pixels - pixels.round()).abs() < 1e-6, "{what}");
                } else {
                    assert!(all <= room && end == 0.0, "{what}");
                }
            }
        }
    }

    fn a_large_answer_fits_on_a_small_display(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let small = Display {
            area: Rect::new(0.0, 0.0, 1024.0, 640.0),
            ..MAIN
        };
        world.desk.have_displays(&[small]);
        world.stage.choose(Choices {
            text_size: TextSize::ExtraLarge,
            ..Choices::default()
        });
        world.draw(&format!("answer \"{}\"", "One more line of it. ".repeat(60)), small);
        world.frame(AWAY, 700);
        let card = world.window_at(ANSWER);
        let [x, y, w, h] = frame_of(&card);
        assert!(x >= 16.0 && y >= 16.0 && x + w <= 1008.0 && y + h <= 600.0, "{y} {h}");
        let text = text_in(&card.contentView().unwrap()).unwrap();
        let shows = text.enclosingScrollView().unwrap().frame().size.height;
        assert!(shows > 300.0 && text.frame().size.height > shows, "the rest scrolls");
    }

    fn pictures_of_the_screen(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("box 100 100 200 80", MAIN);
        world.draw("answer 400 400 \"It is done.\"", MAIN);
        world.frame(AWAY, 700);
        let seen = |world: &World| {
            let levels = [DRAWINGS, ANSWER, COMPANION].map(|level| world.window_at(level));
            levels.map(|window| window.sharingType() == NSWindowSharingType::ReadOnly)
        };
        assert_eq!(seen(&world), [true, true, false]);
        let drawn = [world.window_at(DRAWINGS), world.window_at(ANSWER)];
        assert_eq!(world.own.drawings(), numbers(&drawn));
        world.stage.choose(Choices {
            drawings_seen: false,
            companion_seen: true,
            ..Choices::default()
        });
        world.frame(AWAY, 750);
        assert_eq!(seen(&world), [false, false, true]);
        assert_eq!(world.own.drawings(), BTreeSet::new());
    }

    fn a_yes_comes_only_from_the_user(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.ask("Press Send", Duration::from_secs(60), world.start);
        world.frame(AWAY, 0);
        let (yes, no) = (world.button("Yes"), world.button("No"));
        world.frame(yes, 10);
        let over = |since: Instant| Some(Touch::Over(Some(Waits::Question(since))));
        assert_eq!(world.touch(), over(world.start));
        world.click(yes);
        assert_eq!(world.touch(), Some(Touch::Yes));
        world.click(no);
        assert_eq!(world.touch(), Some(Touch::No));

        world.posting.store(true, Ordering::Relaxed);
        world.click(yes);
        assert_eq!(world.touch(), None, "Freefall itself presses something");
        world.click(no);
        assert_eq!(world.touch(), Some(Touch::No), "a no always counts");
        world.posting.store(false, Ordering::Relaxed);

        let since = Instant::now();
        world.stage.ask("Press Send", Duration::from_secs(60), since);
        world.frame(yes, 20);
        assert_eq!(world.touch(), over(since), "it is another question");
        world.click(yes);
        assert_eq!(world.touch(), None, "nobody has read that yet");

        world.frame(AWAY, 30);
        assert_eq!(world.touch(), Some(Touch::Over(None)));
        assert_eq!(world.windows_at(CATCHER).len(), 0);
    }

    fn the_agent_clicks_through(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.label(Label::Working, world.start);
        world.frame(AWAY, 900);
        let stop = world.button("Stop");
        world.moved(stop, true, 910);
        assert_eq!(world.windows_at(CATCHER).len(), 0, "Freefall took the pointer there");
        world.moved(stop, false, 910);
        let [x, y, w, h] = frame_of(&world.window_at(CATCHER));
        let area = Rect::new(x, MAIN.area.h - y - h, w, h);
        assert!(area.contains(stop) && h < 40.0);
        world.click(stop);
        assert_eq!(world.touch(), Some(Touch::Stop));
    }

    fn a_click_takes_a_drawing_away(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("box 100 100 200 80", MAIN);
        let (line, inside) = (Point::new(100.0, 140.0), Point::new(200.0, 140.0));
        world.frame(inside, 700);
        assert_eq!(world.windows_at(CATCHER).len(), 0, "that is for the app under it");
        world.frame(line, 710);
        world.click(line);
        let touch = world.touch().unwrap();
        assert_eq!(touch, Touch::Dismiss(1));
        world.stage.touched(&touch, world.start + Duration::from_millis(720));
        world.frame(line, 720);
        assert_eq!(world.windows_at(DRAWINGS).len() + world.windows_at(CATCHER).len(), 0);
    }

    /// Under them there may be words, and the pointer for those is another one.
    fn a_button_has_the_arrow(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("answer \"It is **done**.\"", MAIN);
        world.frame(AWAY, 700);
        let card = world.window_at(ANSWER);
        for button in buttons(&card.contentView().unwrap()) {
            let asks = NSTrackingAreaOptions::CursorUpdate | NSTrackingAreaOptions::ActiveInKeyWindow;
            let mut areas = button.trackingAreas().into_iter();
            assert!(areas.any(|area| area.options().contains(asks)));
            NSCursor::IBeamCursor().set();
            button.cursorUpdate(&click(&card, NSEventType::MouseMoved, AWAY));
            assert_eq!(NSCursor::currentCursor(), NSCursor::arrowCursor());
        }
    }

    fn buttons_come_with_the_pointer(marker: MainThreadMarker) {
        type Shows = fn(&mut World);
        let cards: [(isize, usize, Shows); 3] = [
            (ANSWER, 2, |world| world.draw("answer \"It is **done**.\"", MAIN)),
            (ANSWER, 1, |world| world.failed("No network.", &[])),
            (LIST, 1, |world| world.plan(&STEPS, 0, 0)),
        ];
        // How well one sees those of a card.
        let seen = |world: &World, level: isize| -> Vec<f64> {
            let buttons = buttons(&world.window_at(level).contentView().unwrap());
            buttons.iter().map(|button| button.alphaValue()).collect()
        };
        for (level, count, shows) in cards {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.stage.choose(Choices {
                    companion: false,
                    ..Choices::default()
                });
                world.label(Label::Working, 0);
                shows(&mut world);
                world.frame(AWAY, 1000);
                let on = area_of(&world.window_at(level), MAIN).center();
                for (pointer, is_posted, ms, share, goes_on) in [
                    (AWAY, false, 1000, 0.0, false),
                    // The agent took it there.
                    (on, true, 1000, 0.0, false),
                    (on, false, 1000, 0.0, true),
                    (on, false, 1060, 0.5, true),
                    (on, false, 1120, 1.0, false),
                    (AWAY, false, 1300, 1.0, true),
                    (AWAY, false, 1390, 0.5, true),
                    (AWAY, false, 1480, 0.0, false),
                ] {
                    let next = world.moved(pointer, is_posted, ms);
                    let is_next = next == Some(world.start + Duration::from_millis(ms));
                    assert_eq!(
                        (seen(&world, level), is_next),
                        (vec![share; count], goes_on),
                        "at {level}, after {ms} ms"
                    );
                }
            });
        }

        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        world.frame(AWAY, 700);
        let on = world.list().center();
        for ms in [1000, 1120] {
            world.frame(on, ms);
        }
        world.plan(&STEPS[..2], 0, 1200);
        world.frame(on, 1200);
        assert_eq!(seen(&world, LIST), [1.0], "another list is under the pointer");
    }

    /// The ink of each letter of a text, as its window counts.
    fn letters_of(text: &NSTextView) -> Vec<Rect> {
        // SAFETY: the view keeps them as long as it lives.
        let (lines, words) = unsafe { (text.layoutManager().unwrap(), text.textStorage().unwrap()) };
        let begins = text.textContainerOrigin();
        let letters = (0..lines.numberOfGlyphs()).map(|glyph| {
            let at = lines.locationForGlyphAtIndex(glyph);
            let letter = lines.characterIndexForGlyphAtIndex(glyph);
            // SAFETY: the letter is there, and the null pointers are for what is
            // not wanted.
            let (line, font) = unsafe {
                let font = words.attribute_atIndex_effectiveRange(NSFontAttributeName, letter, null_mut());
                let line = lines.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, null_mut());
                (line, font.unwrap().downcast::<NSFont>().unwrap())
            };
            let ink = font.boundingRectForCGGlyph(lines.CGGlyphAtIndex(glyph));
            let x = begins.x + line.origin.x + at.x + ink.origin.x;
            let y = begins.y + line.origin.y + at.y - ink.max().y;
            place(text.convertRect_toView(NSRect::new(NSPoint::new(x, y), ink.size), None))
        });
        letters.filter(|ink| ink.w > 0.0).collect()
    }

    fn place(area: NSRect) -> Rect {
        Rect::new(area.origin.x, area.origin.y, area.size.width, area.size.height)
    }

    /// The first line of a text, as its window counts.
    fn first_line(text: &NSTextView) -> Rect {
        // SAFETY: the view keeps it as long as it lives. There is a first
        // letter, and the null pointer is for what is not wanted.
        let mut line = unsafe {
            let lines = text.layoutManager().unwrap();
            lines.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(0, null_mut())
        };
        let begins = text.textContainerOrigin();
        (line.origin.x, line.origin.y) = (line.origin.x + begins.x, line.origin.y + begins.y);
        place(text.convertRect_toView(line, None))
    }

    fn buttons_hide_no_words(marker: MainThreadMarker) {
        let line = "It is in the second sheet of the budget, below the one of October. ";
        let from_right = "إنه في الورقة الثانية من الميزانية، تحت ورقة أكتوبر. ";
        let texts = [
            "It is done.".to_owned(),
            line.repeat(4),
            line.repeat(40),
            // Longer than a line.
            "word".repeat(20),
            format!("## {line}\\n- {line}"),
            format!("- **{line}**\\n- {line}"),
            format!("```\\n{line}\\n```\\n{line}"),
            format!("---\\n{line}"),
            from_right.repeat(4),
            from_right.repeat(60),
            format!("## {from_right}\\n1. {from_right}"),
        ];
        let sizes = [TextSize::Standard, TextSize::Large, TextSize::ExtraLarge];
        let ways = [MAIN, LEFT].into_iter().flat_map(|on| sizes.map(|size| (on, size)));
        for ((on, text_size), words) in ways.flat_map(|way| texts.iter().map(move |words| (way, words))) {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.stage.choose(Choices {
                    text_size,
                    ..Choices::default()
                });
                world.draw(&format!("answer 400 400 \"{words}\""), on);
                world.frame(AWAY, 700);
                let card = world.window_at(ANSWER).contentView().unwrap();
                let text = text_in(&card).unwrap();
                let buttons = buttons(&card);
                assert_eq!(buttons.len(), 2);
                for above in [0.0, 6.0, 12.0, 18.0, 9000.0] {
                    text.scrollPoint(NSPoint::new(0.0, above));
                    let shows = place(text.convertRect_toView(text.visibleRect(), None));
                    let letters: Vec<Rect> = letters_of(&text).iter().filter_map(|ink| ink.common(shows)).collect();
                    assert!(!letters.is_empty());
                    for button in &buttons {
                        // To a pixel, as the system places what scrolls.
                        let button = place(button.convertRect_toView(button.bounds(), None)).grown(-0.5);
                        let hidden = letters.iter().find(|ink| ink.common(button).is_some());
                        assert_eq!(hidden, None, "{button:?} {text_size:?} {above} {words}");
                    }
                }
            });
        }
    }

    fn what_the_user_does_with_an_answer(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("answer 400 400 \"It is **done**.\"", MAIN);
        world.frame(AWAY, 700);
        let card = world.window_at(ANSWER);
        assert!(!card.ignoresMouseEvents() && card.canBecomeKeyWindow() && !card.canBecomeMainWindow());

        for (says, does) in [
            ("Copy the answer", Touch::Copy("It is done.".into())),
            ("Dismiss the answer (Esc)", Touch::Dismiss(1)),
        ] {
            let button = buttons(&card.contentView().unwrap())
                .into_iter()
                .find(|button| button.accessibilityLabel().unwrap().to_string() == says);
            // SAFETY: a click on it comes from nobody in particular.
            unsafe { button.unwrap().performClick(None) };
            assert_eq!(world.touch(), Some(does));
        }
        card.sendEvent(&key(53, "\u{1b}", true));
        assert_eq!(world.touch(), None, "the agent pressed it");
        card.sendEvent(&key(53, "\u{1b}", false));
        assert_eq!(world.touch(), Some(Touch::Dismiss(1)));

        let text = text_in(&card.contentView().unwrap()).unwrap();
        assert!(!text.isEditable() && text.needsPanelToBecomeKey());
        assert!(card.performKeyEquivalent(&key(0, "a", true)), "the agent's ends here");
        assert_eq!(text.selectedRange().length, 0);
        assert!(!text.performKeyEquivalent(&key(0, "a", false)), "they are elsewhere");
        // As a click on it does.
        card.makeFirstResponder(Some(&text));
        assert!(text.performKeyEquivalent(&key(0, "a", false)));
        assert_eq!(text.selectedRange().length, "It is done.".len());
    }

    /// The place of one of its buttons on the screen.
    fn button_of(card: &NSWindow, says: &str) -> Point {
        let button = buttons(&card.contentView().unwrap())
            .into_iter()
            .find(|button| button.accessibilityLabel().unwrap().to_string() == says);
        let button = button.unwrap();
        let area = card.convertRectToScreen(button.convertRect_toView(button.bounds(), None));
        let (middle, up) = (area.size.width / 2.0, area.size.height / 2.0);
        Point::new(area.origin.x + middle, MAIN.area.h - area.origin.y - up)
    }

    fn the_agent_takes_its_answer_away(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("answer \"It is done.\"", MAIN);
        world.frame(AWAY, 700);
        let press = |world: &mut World, says: &str| {
            // Whoever has a window keeps it among those of the app.
            autoreleasepool(|_| {
                let card = world.window_at(ANSWER);
                for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
                    card.sendEvent(&posted(&click(&card, kind, button_of(&card, says))));
                }
            });
            world.touch()
        };
        assert_eq!(press(&mut world, "Copy the answer"), None, "that is for the user");
        let closed = press(&mut world, "Dismiss the answer (Esc)").unwrap();
        assert_eq!(closed, Touch::Dismiss(1));
        world.touched(&closed, 800);
        world.frame(AWAY, 1000);
        assert_eq!(world.windows_at(ANSWER).len(), 0, "it has faded");

        world.draw_at("answer \"It is done.\"", MAIN, 1000);
        world.frame(AWAY, 1700);
        assert_eq!(world.windows_at(ANSWER).len(), 1);
        world.draw_at("clear", MAIN, 1700);
        world.frame(AWAY, 1900);
        assert_eq!(world.windows_at(ANSWER).len(), 0, "with a line as well");
    }

    fn what_did_not_work_is_there_to_be_read(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let what = "I could not copy the links of the collection Audio.";
        let tried = ["Open it: Instagram says that it is not available", "Load it again"];
        world.failed(what, &tried);
        world.frame(AWAY, 700);
        let hour = 60 * 60 * 1000;
        world.frame(AWAY, hour);
        let card = world.window_at(ANSWER);
        assert_eq!((card.alphaValue(), MAIN.area.w - world.answer().right()), (1.0, 16.0));

        let content = card.contentView().unwrap();
        let buttons = buttons(&content);
        let says: Vec<_> = (buttons.iter())
            .map(|button| button.accessibilityLabel().unwrap().to_string())
            .collect();
        assert_eq!(says, ["Dismiss it (Esc)"], "there is nothing to copy");
        let text = text_in(&content).unwrap();
        let [first, second] = &tried;
        assert_eq!(text.string().to_string(), format!("{what}\n✕\t{first}\n✕\t{second}"));
        // No line of it goes under the button, and the first one is beside it.
        let cross = place(buttons[0].convertRect_toView(buttons[0].bounds(), None));
        let line = first_line(&text);
        assert!((line.center().y - cross.center().y).abs() <= 0.5, "{line:?} {cross:?}");
        let ends = letters_of(&text).iter().map(|ink| ink.right()).fold(0.0, f64::max);
        assert!(ends < cross.x, "{ends} {cross:?}");

        card.sendEvent(&key(53, "\u{1b}", false));
        assert_eq!(world.touch(), Some(Touch::Dismiss(1)));
    }

    fn what_is_read_waits_for_the_pointer(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.choose(Choices {
            follows_pointer: false,
            ..Choices::default()
        });
        world.frame(AWAY, 0);
        world.draw("answer \"It is done.\"", MAIN);
        world.stage.say("It is done too.", world.start);
        world.frame(AWAY, 700);
        assert_eq!(world.touch(), None);
        let answer = world.answer().center();
        world.moved(answer, true, 710);
        assert_eq!(world.touch(), None, "the agent took it there");
        world.moved(answer, false, 720);
        let over = world.touch().unwrap();
        assert_eq!(over, Touch::Over(Some(Waits::Answer(1))));
        world.touched(&over, 720);
        world.frame(answer, 60_000);
        assert_eq!(world.windows_at(ANSWER).len(), 1);
        world.frame(AWAY, 60_010);
        let left = world.touch().unwrap();
        assert_eq!(left, Touch::Over(None));
        world.touched(&left, 60_010);
        world.frame(AWAY, 64_000);
        assert_eq!(world.windows_at(ANSWER).len(), 0, "3 seconds later it goes");

        let said = world.start + Duration::from_secs(65);
        world.stage.say("It is done too.", said);
        world.frame(AWAY, 65_000);
        world.frame(AWAY, 66_000);
        // What it says hangs from the companion, which hangs from the pointer.
        world.frame(Point::new(AWAY.x + 100.0, AWAY.y + 64.0), 66_010);
        assert_eq!(world.touch(), Some(Touch::Over(Some(Waits::Words(said)))));
    }

    fn buttons(view: &NSView) -> Vec<Retained<NSButton>> {
        let parts = view.subviews().to_vec();
        let found = parts.into_iter().map(|part| match part.downcast() {
            Ok(button) => vec![button],
            Err(part) => buttons(&part),
        });
        found.flatten().collect()
    }

    fn what_voice_over_finds(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.draw("card 400 400 \"Save it first.\"", MAIN);
        world.stage.label(Label::Working, world.start);
        world.frame(AWAY, 900);
        assert_eq!(words(&world.parts(DRAWINGS)[0]), "Dardo note: Save it first.");
        let buttons = world.parts(COMPANION).remove(0);
        assert_eq!(words(&buttons), "Dardo, Working");
        let stop = parts_of(&*buttons).remove(0);
        assert_eq!(words(&stop), "Stop");
        assert!(stop.accessibilityPerformPress());
        assert_eq!(world.touch(), Some(Touch::Stop));

        world.stage.ask("Press Send", Duration::from_secs(5), world.start);
        world.frame(AWAY, 910);
        let question = world.parts(COMPANION).remove(0);
        assert_eq!(words(&question), "Dardo wants to press Send");
        world.frame(AWAY, 3_500);
        assert_eq!(world.parts(COMPANION)[0], question, "VoiceOver stays on it");
        let answers = parts_of(&*question);
        assert_eq!(
            answers.iter().map(|part| words(part)).collect::<Vec<_>>(),
            ["No", "Yes"]
        );
        world.posting.store(true, Ordering::Relaxed);
        assert!(
            !answers[1].accessibilityPerformPress(),
            "Freefall itself presses something"
        );
        world.posting.store(false, Ordering::Relaxed);
        assert!(answers[1].accessibilityPerformPress());
        assert_eq!(world.touch(), Some(Touch::Yes));
        assert_eq!(world.touch(), None);
    }

    /// The buttons that VoiceOver finds in there, and what each says. To AppKit
    /// a button is its cell, whose name is with its view.
    fn presses_in(part: &AnyObject, found: &mut Vec<(String, Retained<NSCell>)>) {
        // SAFETY: AppKit gives only what has this method.
        let parts: Option<Retained<NSArray>> = unsafe { msg_send![part, accessibilityChildren] };
        for part in parts.iter().flatten() {
            match part.downcast::<NSCell>() {
                Ok(button) => {
                    // SAFETY: the view is there as long as its window.
                    let view = unsafe { button.controlView() }.unwrap();
                    found.push((view.accessibilityLabel().unwrap().to_string(), button));
                }
                Err(part) => presses_in(&part, found),
            }
        }
    }

    fn what_voice_over_finds_on_a_card(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        world.draw("answer \"It is **done**.\"", MAIN);
        world.frame(AWAY, 700);
        let answer = [
            ("Copy the answer", Touch::Copy("It is done.".into())),
            ("Dismiss the answer (Esc)", Touch::Dismiss(1)),
        ];
        let list = [("Dismiss the list", Touch::DismissPlan)];
        for (level, expected) in [(ANSWER, &answer[..]), (LIST, &list)] {
            let mut found = Vec::new();
            autoreleasepool(|_| presses_in(&world.window_at(level).contentView().unwrap(), &mut found));
            assert_eq!(found.len(), expected.len(), "at {level}");
            for (says, does) in expected {
                let button = found.iter().find(|(name, _)| name == says);
                let (_, button) = button.unwrap_or_else(|| panic!("nobody sees {says}, and it is there"));
                // SAFETY: a cell takes the actions that it names.
                let () = unsafe { msg_send![&**button, accessibilityPerformAction: ns_string!("AXPress")] };
                assert_eq!(world.touch().as_ref(), Some(does));
            }
        }
    }

    const STEPS: [&str; 3] = ["Find the invoice", "Copy the total", "Write it to Ana"];

    fn a_list_has_its_corner(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        world.frame(AWAY, 700);
        let corner = Rect::new(MAIN.area.w - 16.0 - 380.0, 40.0, 380.0, 104.0);
        assert_eq!(world.list(), corner);
        let window = world.window_at(LIST).windowNumber();
        for (done, ms) in [(1, 1000), (3, 2000)] {
            world.plan(&STEPS, done, ms);
            world.frame(AWAY, ms);
            assert_eq!((world.list(), world.window_at(LIST).windowNumber()), (corner, window));
            assert_eq!(world.window_at(LIST).alphaValue(), 1.0, "it does not come anew");
        }
        world.frame(AWAY, 7000);
        assert_eq!(world.windows_at(LIST).len(), 0, "all of it is done");

        world.plan(&STEPS[..1], 0, 8000);
        world.frame(AWAY, 8700);
        assert_eq!(world.list(), Rect { h: 48.0, ..corner });
        world.stage.choose(Choices {
            text_size: TextSize::ExtraLarge,
            ..Choices::default()
        });
        world.frame(AWAY, 8710);
        let large = world.list();
        assert_eq!((large.right(), large.y, large.w), (corner.right(), corner.y, 570.0));
    }

    fn an_answer_goes_below_the_list(marker: MainThreadMarker) {
        let answer = "answer \"It is **done**.\"";
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.draw(answer, MAIN);
        world.frame(AWAY, 700);
        let first = world.answer();
        world.plan(&STEPS, 0, 1000);
        world.frame(AWAY, 1000);
        let (list, below) = (world.list(), world.answer());
        assert_eq!((list.right(), list.y), (first.right(), first.y), "it has the corner");
        assert_eq!((below.right(), below.y), (list.right(), list.bottom() + 12.0));

        world.touched(&Touch::DismissPlan, 1100);
        world.frame(AWAY, 1100);
        assert_eq!(world.windows_at(LIST).len(), 0);
        assert_eq!(world.answer(), below, "nobody pulls it away from who reads it");

        // There is no room below nine of them on a small one.
        let small = Display {
            area: Rect::new(0.0, 0.0, 1024.0, 380.0),
            ..MAIN
        };
        world.desk.have_displays(&[small]);
        world.overlay.looks_different();
        world.stage.user_begins();
        world.plan(&[STEPS[0]; 9], 0, 2000);
        world.draw_at(answer, small, 2000);
        world.frame(AWAY, 2700);
        let beside = area_of(&world.window_at(ANSWER), small);
        assert_eq!((world.list_on(small).right(), beside.x), (1024.0 - 16.0, 16.0));
    }

    fn a_list_makes_room_for_the_agent(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        world.frame(AWAY, 700);
        let first = world.list();
        world
            .stage
            .fly(Point::new(300.0, 80.0), world.start + Duration::from_millis(800));
        world.frame(AWAY, 800);
        assert_eq!(world.list(), first, "it is somewhere else");
        world
            .stage
            .fly(first.center(), world.start + Duration::from_millis(900));
        world.plan(&STEPS[..2], 0, 900);
        world.frame(AWAY, 900);
        let next = world.card();
        assert_eq!((next.x, next.y, next.h), (16.0, 40.0, 76.0), "it does not fly there");
        world.stage.fly(AWAY, world.start + Duration::from_millis(1000));
        world.frame(AWAY, 1000);
        assert_eq!(world.list(), next, "it stays there");
        world.plan(&STEPS, 0, 1050);
        for ms in [1050, 1250] {
            world.frame(AWAY, ms);
        }
        assert_eq!(world.list(), Rect { h: 104.0, ..next }, "also when it gets longer");
        world.draw_at("box 40 50 100 40 \"Search\"", MAIN, 1300);
        world.frame(AWAY, 2000);
        let last = world.list();
        assert_eq!(
            (last.x, last.y),
            (first.x, first.y),
            "nor does it hide what the agent shows"
        );
    }

    fn a_list_grows_softly(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        world.label(Label::Working, 0);
        world.plan(&STEPS[..2], 0, 0);
        world.draw("answer \"It is **done**.\"", MAIN);
        world.frame(AWAY, 1000);
        let small = world.card();
        assert_eq!((small, small.h), (world.list(), 76.0));
        let at = |ms: u64| world.start + Duration::from_millis(ms);
        let (first, half, last) = (at(1000), at(1100), at(1200));
        world.plan(&STEPS, 0, 1000);
        let mut highs = Vec::new();
        for (ms, next) in [(1000, Some(first)), (1100, Some(half)), (1200, None)] {
            assert_eq!(
                world.frame(AWAY, ms).filter(|next| *next <= last),
                next,
                "after {ms} ms"
            );
            let card = world.card();
            assert_eq!((card.x, card.y, card.w), (small.x, small.y, small.w));
            assert!(world.has_edge(), "what does not fit yet is not seen");
            assert_eq!(world.answer().y, small.y + 104.0 + 12.0, "it goes aside at once");
            highs.push(card.h);
        }
        assert_eq!(highs, [76.0, 76.0 + 28.0 * 0.875, 104.0]);
        assert_eq!(world.card(), world.list());

        world.plan(&STEPS[..1], 0, 2000);
        world.frame(AWAY, 2000);
        world.frame(AWAY, 2100);
        let high = world.card().h;
        assert!(high > 48.0 && high < 104.0, "{high}");
        world.frame(AWAY, 2200);
        assert_eq!(world.card(), Rect { h: 48.0, ..small });
    }

    fn the_user_closes_the_list(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        world.frame(AWAY, 700);
        let on = world.list().center();
        // Whether clicks go through it.
        let through = |world: &World| world.window_at(LIST).ignoresMouseEvents();
        assert!(through(&world));
        world.moved(on, true, 710);
        assert!(through(&world), "that is a click of the agent");
        assert_eq!(world.touch(), None);
        world.moved(on, false, 720);
        assert!(!through(&world), "the user means the list");
        let over = world.touch().unwrap();
        assert_eq!(over, Touch::Over(Some(Waits::List)));
        world.touched(&over, 720);
        world.plan(&STEPS, 3, 800);
        world.frame(on, 60_000);
        assert_eq!(world.windows_at(LIST).len(), 1, "they read it");
        let shadow = Point::new(world.list().x - 10.0, on.y);
        world.frame(shadow, 60_100);
        assert!(through(&world), "there is only its shadow");
        world.frame(on, 60_200);

        world.plan(&STEPS, 0, 61_000);
        world.frame(AWAY, 61_000);
        assert!(through(&world));
        while let Some(over) = world.touch() {
            assert!(matches!(over, Touch::Over(_)));
        }
        autoreleasepool(|_| {
            let card = world.window_at(LIST);
            assert!(!card.canBecomeKeyWindow() && !card.canBecomeMainWindow());
            let close = buttons(&card.contentView().unwrap()).remove(0);
            assert_eq!(close.accessibilityLabel().unwrap().to_string(), "Dismiss the list");
            // SAFETY: a click on it comes from nobody in particular.
            unsafe { close.performClick(None) };
        });
        let closes = world.touch().unwrap();
        assert_eq!(closes, Touch::DismissPlan);
        world.touched(&closes, 61_100);
        world.frame(AWAY, 61_100);
        assert_eq!(world.windows_at(LIST).len(), 0, "at once");
    }

    /// They asked for it while the agent was at something shorter than a list.
    const COURT: [&str; 2] = ["Write it to Ana", "+Book the court"];

    fn what_waits_is_a_line(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&COURT, 0, 0);
        world.frame(AWAY, 700);
        let line = world.list();
        assert_eq!((line.right(), line.y, line.h), (MAIN.area.w - 16.0, 40.0, 36.0));
        assert!(line.w > 120.0 && line.w < 180.0, "{line:?} is no wider than its words");

        for text_size in [TextSize::Large, TextSize::ExtraLarge, TextSize::Standard] {
            world.stage.choose(Choices {
                text_size,
                ..Choices::default()
            });
            world.frame(AWAY, 800);
            let wide = world.card().w;
            assert_eq!(wide, wide.round(), "{text_size:?}: a sharp edge at both sides");
        }

        world.plan(&[COURT[0], COURT[1], "+Find the invoice of November"], 0, 1000);
        let cards = [1000, 1100, 1200].map(|ms| {
            world.frame(AWAY, ms);
            world.card()
        });
        let [first, half, last] = cards;
        assert_eq!((first, last), (line, world.list()));
        assert_eq!((last.right(), last.y, last.h), (line.right(), line.y, 36.0 + 26.0));
        assert!((half.right() - line.right()).abs() < 0.001, "it grows from its corner");
        assert!(half.w > line.w && half.w < last.w && half.h > line.h && half.h < last.h);

        world.draw_at("answer \"It is **done**.\"", MAIN, 1300);
        world.frame(AWAY, 2000);
        let below = world.answer();
        assert_eq!((below.right(), below.y), (last.right(), last.bottom() + 12.0));

        // What they added turns out to be long.
        world.plan(&[COURT[0], "Open the club", "Take the court", "Pay it"], 1, 3000);
        world.frame(AWAY, 3700);
        assert_eq!((world.list().w, world.list().h), (380.0, 132.0));
    }

    fn the_user_hides_what_waits(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&COURT, 0, 0);
        world.frame(AWAY, 700);
        let line = world.list();
        let hide = button_of(&world.window_at(LIST), "Hide it (Dardo still does it)");
        assert_eq!(
            (hide.x - line.x, hide.y - line.y),
            (21.0, 18.0),
            "in the place of its circle"
        );
        autoreleasepool(|_| {
            let hide = buttons(&world.window_at(LIST).contentView().unwrap()).remove(0);
            assert_eq!(hide.alphaValue(), 0.0, "the circle is there");
            // SAFETY: a click on it comes from nobody in particular.
            unsafe { hide.performClick(None) };
        });
        let hides = world.touch().unwrap();
        assert_eq!(hides, Touch::DismissPlan);
        world.touched(&hides, 800);
        world.plan(&COURT, 1, 900);
        world.frame(AWAY, 1000);
        assert_eq!(world.windows_at(LIST).len(), 0, "also when it is its turn");
    }

    fn what_is_new_is_a_list_to_try(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        let new = |tried| WhatsNew {
            title: "New: tabs have numbers".into(),
            tries: ["Say “one”", "Say “two”"].map(|says| (says.into(), tried)).into(),
        };
        let start = world.start;
        world.stage.whats_new(Some(&new(false)), start);
        world.frame(AWAY, 700);
        let corner = Rect::new(MAIN.area.w - 16.0 - 380.0, 40.0, 380.0, 104.0);
        assert_eq!(world.list(), corner);
        let window = world.window_at(LIST).windowNumber();
        world
            .stage
            .whats_new(Some(&new(true)), start + Duration::from_millis(800));
        world.frame(AWAY, 1500);
        assert_eq!((world.list(), world.window_at(LIST).windowNumber()), (corner, window));
        autoreleasepool(|_| {
            let close = buttons(&world.window_at(LIST).contentView().unwrap()).remove(0);
            // SAFETY: a click on it comes from nobody in particular.
            unsafe { close.performClick(None) };
        });
        assert_eq!(world.touch(), Some(Touch::DismissWhatsNew));
        world.touched(&Touch::DismissWhatsNew, 1600);
        world.frame(AWAY, 1600);
        assert_eq!(world.windows_at(LIST).len(), 0, "at once");
    }

    fn what_voice_over_finds_in_a_list(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.label(Label::Working, 0);
        world.plan(&STEPS, 1, 0);
        world.frame(AWAY, 700);
        // What each part says, and where it is on the card. Whoever has a view
        // keeps its window.
        let found = |world: &World| {
            autoreleasepool(|_| {
                let around = world.window_at(LIST).contentView().unwrap();
                let view = around.subviews().objectAtIndex(0);
                assert_eq!(view.accessibilityLabel().unwrap().to_string(), "Dardo's list");
                let mut lines = Vec::new();
                texts_in(&view, &mut lines);
                let area = world.list();
                let place = |line: &NSView| {
                    let line = line.accessibilityFrame();
                    [line.origin.x - area.x, MAIN.area.h - line.max().y - area.y]
                };
                let says = |line: &NSView| line.accessibilityLabel().unwrap().to_string();
                lines.iter().map(|line| (says(line), place(line))).collect::<Vec<_>>()
            })
        };
        let says = |found: &[(String, [f64; 2])]| found.iter().map(|(says, _)| says.clone()).collect::<Vec<_>>();
        let first = found(&world);
        assert_eq!(
            says(&first),
            [
                "Find the invoice, done",
                "Copy the total, in progress",
                "Write it to Ana"
            ]
        );
        let places: Vec<_> = first.iter().map(|(_, place)| *place).collect();
        assert_eq!(places, [[18.0, 13.5], [18.0, 41.5], [18.0, 69.5]]);
        world.plan(&STEPS, 2, 800);
        world.frame(AWAY, 800);
        assert_eq!(
            says(&found(&world)),
            [
                "Find the invoice, done",
                "Copy the total, done",
                "Write it to Ana, in progress"
            ]
        );

        world.plan(&[&STEPS[..], &["+Book the court"]].concat(), 2, 850);
        world.frame(AWAY, 850);
        assert_eq!(says(&found(&world))[3], "Book the court, waiting");

        // It begins where one begins to read, and its X is at the other side.
        world.plan(&["افتح الميزانية", "أرسلها إلى Ana"], 0, 900);
        world.frame(AWAY, 1700);
        let close = button_of(&world.window_at(LIST), "Dismiss the list");
        assert_eq!(close.x - world.list().x, 11.0 + 13.0);
        assert!(found(&world).iter().all(|(_, [x, _])| *x >= 18.0));
    }

    /// The views that are words, from the top to the bottom.
    fn texts_in(view: &NSView, found: &mut Vec<Retained<NSView>>) {
        for part in view.subviews() {
            // SAFETY: a constant of AppKit.
            if part.accessibilityRole().as_deref() == Some(unsafe { NSAccessibilityStaticTextRole }) {
                found.push(part);
            } else {
                texts_in(&part, found);
            }
        }
    }

    fn a_long_list_fits_on_its_display(marker: MainThreadMarker) {
        let long = "Look for the invoice of November in the mails that Ana has sent, and copy its total";
        let small = Display {
            area: Rect::new(0.0, 0.0, 1024.0, 640.0),
            ..MAIN
        };
        for (display, high) in [(MAIN, 460.0..470.0), (small, 400.0..600.0)] {
            autoreleasepool(|_| {
                let mut world = World::new(marker);
                world.desk.have_displays(&[display]);
                let text_size = if display == small {
                    TextSize::ExtraLarge
                } else {
                    TextSize::Standard
                };
                world.stage.choose(Choices {
                    text_size,
                    ..Choices::default()
                });
                world.label(Label::Working, 0);
                world.plan(&[long; 9], 4, 0);
                world.frame(AWAY, 700);
                let list = world.list_on(display);
                assert!(high.contains(&list.h), "{list:?}");
                assert!(list.x >= 16.0 && list.y >= 40.0 && list.right() <= display.area.w - 16.0);
                assert!(list.bottom() <= display.area.h - 16.0, "{list:?}");
            });
        }
    }

    fn a_list_costs_nothing_at_rest(marker: MainThreadMarker) {
        let mut world = World::new(marker);
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        world.label(Label::Working, 0);
        world.plan(&STEPS, 0, 0);
        let start = world.start;
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(world.frame(AWAY, 100), Some(at(100)), "it fades in");
        assert_eq!(world.frame(AWAY, 700), None);
        world.plan(&STEPS, 1, 2000);
        for ms in [2000, 2300] {
            assert_eq!(world.frame(AWAY, ms), Some(at(ms)), "one is crossed off");
        }
        assert_eq!(world.frame(AWAY, 2400), None, "the window server moves the sign");
        world.label(Label::Listening, 3000);
        assert_eq!(
            world.frame(AWAY, 3000),
            Some(at(63_000)),
            "it waits a minute for a word"
        );
        let card = world.window_at(LIST);
        assert_eq!(
            card.sharingType(),
            NSWindowSharingType::None,
            "the model knows its list"
        );
        assert_eq!(world.own.drawings(), BTreeSet::new());
    }
}
