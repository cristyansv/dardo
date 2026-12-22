//! Shows the real windows over the screen for some seconds, to see how they
//! move. Nothing is pressed, and it ends by itself.
//!
//! `cargo run -p freefall-stage --example live`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    screen::show();
}

#[cfg(target_os = "macos")]
mod screen {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use freefall_lines::{Parsed, parse_line};
    use freefall_protocol::Label;
    use freefall_stage::{Choices, Landing, Overlay, Stage};
    use freefall_system::{Desk, Mac, OwnWindows};
    use objc2::MainThreadMarker;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEventMask};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode};
    use tokio::sync::mpsc::unbounded_channel;

    /// Lines whose numbers are thousandths of the main display.
    fn draw(stage: &mut Stage, lines: &[&str]) {
        let main = Mac.displays()[0];
        let mut picture = main.picture_of(main.area, 1000);
        picture.height = 1000;
        for text in lines {
            let Some(Parsed::Command(line)) = parse_line(text, Some(1000), Some(1000), 0, None, false) else {
                panic!("not a line: {text}")
            };
            let landing = Landing::find(&Mac, &line, Some(picture), None, None, |_| Vec::new());
            if let Err(error) = stage.draw(landing, Instant::now()) {
                println!("{text}: {error}");
            }
        }
    }

    /// What happens, and for how many milliseconds it is to be seen.
    type Step = (u64, fn(&mut Stage, Instant));

    const STEPS: [Step; 8] = [
        (1500, |_, _| {}),
        (2500, |stage, now| {
            stage.microphone(true, now);
            stage.level(0.7);
            stage.transcript("Open the budget and", now);
        }),
        (2000, |stage, now| {
            stage.microphone(false, now);
            stage.label(Label::Thinking, now);
        }),
        (3000, |stage, now| {
            let area = Mac.displays()[0].area;
            stage.label(Label::Working, now);
            stage.say("Opening the budget in Numbers.", now);
            stage.fly(area.center(), now);
        }),
        (3500, |stage, _| {
            draw(
                stage,
                &[
                    "box 300 300 120 60 \"Search\"",
                    "step 1 550 400 \"Type\"",
                    "pen 600 600 40 -30 40 40 40 -40",
                ],
            );
        }),
        (3000, |stage, now| {
            stage.label(Label::Asking, now);
            stage.ask("Press Send", Duration::from_secs(5), now);
        }),
        (2500, |stage, now| {
            stage.answered(true, now);
            stage.label(Label::Listening, now);
            stage.done(now);
        }),
        (3000, |stage, _| {
            draw(stage, &["answer \"The **Search** box is at the top.\""])
        }),
    ];

    pub fn show() {
        if Mac.displays().is_empty() {
            println!("nothing to see: the displays sleep");
            return;
        }
        let main = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        let (mut stage, scenes) = Stage::new(Choices::default(), Instant::now());
        let (touch, mut touches) = unbounded_channel();
        let _overlay = Overlay::new(main, scenes, OwnWindows::default(), touch, Arc::new(|| false));
        for (lasts, happens) in STEPS {
            happens(&mut stage, Instant::now());
            let until = NSDate::dateWithTimeIntervalSinceNow(lasts as f64 / 1000.0);
            let next = || {
                // SAFETY: the mode is a constant.
                let mode = unsafe { NSDefaultRunLoopMode };
                let event =
                    app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true);
                event.map(|event| app.sendEvent(&event)).is_some()
            };
            while autoreleasepool(|_| next()) {}
            while let Ok(did) = touches.try_recv() {
                println!("{did:?}");
                stage.touched(&did, Instant::now());
            }
        }
    }
}
