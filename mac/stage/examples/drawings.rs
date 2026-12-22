//! Paints what Freefall shows into picture files, to look at it. Nothing
//! comes on the screen and nothing of the screen is in them.
//!
//! `cargo run -p freefall-stage --features testing --example drawings -- <folder>`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    pictures::paint()
}

#[cfg(target_os = "macos")]
mod pictures {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use freefall_lines::{Parsed, parse_line};
    use freefall_protocol::Label;
    use freefall_protocol::brain::InkShape;
    use freefall_stage::testing::Shot;
    use freefall_stage::{Choices, Landing, Scene, Stage};
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Mapping, Point, Rect};
    use tokio::sync::watch;

    struct World {
        stage: Stage,
        scene: watch::Receiver<Scene>,
        desk: FakeDesk,
        start: Instant,
    }

    /// In which the lines count.
    const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 280.0);
    const TALL: f64 = 480.0;

    impl World {
        /// Lines of the agent, whose numbers are points here.
        fn draw(&mut self, lines: &[&str]) {
            let area = Rect::new(0.0, 0.0, AREA.w, TALL);
            let picture = Mapping {
                width: area.w as u32,
                height: area.h as u32,
                display: 1,
                area,
            };
            for text in lines {
                let Some(Parsed::Command(line)) = parse_line(text, Some(420), Some(480), 0, None, false) else {
                    panic!("not a line: {text}")
                };
                let landing = Landing::find(&self.desk, &line, Some(picture), None, None, |_| Vec::new());
                self.stage
                    .draw(landing, self.start)
                    .unwrap_or_else(|error| panic!("{text}: {error}"));
            }
        }
    }

    /// What happens before the picture, and how many milliseconds later it is.
    type Story = (&'static str, u64, fn(&mut World));

    const COMPANION: [Story; 12] = [
        ("idle", 0, |_| {}),
        ("listening", 100, |world| {
            world.stage.microphone(true, world.start);
            world.stage.level(0.7);
            world.stage.transcript("Open the budget and", world.start);
        }),
        ("thinking", 100, |world| world.stage.label(Label::Thinking, world.start)),
        ("working", 2000, |world| {
            world.stage.label(Label::Working, world.start);
            world.stage.say("Opening the budget in Numbers.", world.start);
        }),
        ("typing", 300, |world| {
            world.stage.say("Opening the budget in Numbers.", world.start)
        }),
        ("long", 3000, |world| {
            let text = "I found three budgets. The newest one is from Monday, and its first sheet has the totals that \
                    you asked for, with the numbers of each team and a chart that nobody has looked at since.";
            world.stage.say(text, world.start);
        }),
        ("asking", 1300, |world| {
            world.stage.label(Label::Asking, world.start);
            world.stage.ask("Press Send", Duration::from_secs(5), world.start);
        }),
        ("paused", 100, |world| world.stage.label(Label::Paused, world.start)),
        ("error", 1000, |world| {
            world.stage.error("No connection to the brain", world.start)
        }),
        ("done", 200, |world| world.stage.done(world.start)),
        ("flying", 350, |world| {
            world.stage.fly(Point::new(300.0, 30.0), world.start)
        }),
        ("landed", 750, |world| {
            world.stage.fly(Point::new(300.0, 60.0), world.start)
        }),
    ];

    const LONG: &str = r###"answer "## Export the search results as a PDF\nYou can do it from this window in four steps:\n1. Type what you want in the **Search** field (it already says `invoice`).\n2. Click **Search**. The results list shows 3 invoices.\n3. Open the one you need, for example *invoice result 1*.\n4. Press `cmd+p`, then choose **Save as PDF** in the print dialog.\n## Good to know\n- The PDF keeps the result's links.\n- Nothing is sent until you click **Send**.\n```\nFile > Print... > PDF > Save as PDF\n```\n---\nIf you do not see **Save as PDF**, update macOS and try again. That is all there is to it, and it works in every other app too.""###;

    const ANSWERS: [Story; 4] = [
        ("answer", 1000, |world| {
            world.draw(&["answer 30 60 \"The **Search** box is at the top.\"", "step 1 300 300"]);
        }),
        ("answer-code", 1000, |world| {
            world.draw(&[r#"answer "Run this:\n```\ncargo test\n  --all\n```""#]);
        }),
        ("answer-long", 1000, |world| world.draw(&[LONG])),
        ("answer-scrolls", 1000, |world| {
            let text = LONG.replace("app too.", "app too.\\n1. One\\n2. Two\\n3. Three\\n4. Four\\n5. Five");
            world.draw(&[&text]);
        }),
    ];

    const DRAWINGS: [Story; 7] = [
        ("shapes", 1000, |world| {
            world.draw(&[
                "box 40 40 90 28 \"Search\"",
                "ellipse 40 102 90 36 \"This one\"",
                "arrow 260 60 380 130 \"Send it\"",
                "line 260 170 390 170",
                "highlight 40 170 90 24",
            ]);
        }),
        ("steps", 1000, |world| {
            world.draw(&[
                "step 1 60 40 \"Type the name\"",
                "step 2 300 90 \"Press Search\"",
                "step 12 300 140",
                "label 100 200 \"Drag this\" icon=hand.draw.fill",
                "label 300 200 \"Bright\" color=yellow",
                "text 40 250 \"Look here\"",
                "text 240 250 \"And here\" color=blue",
            ]);
        }),
        ("strokes", 7000, |world| {
            world.draw(&[
                "stroke 40 60 100 40 160 80 220 60 keep",
                "pen 40 140 40 -30 40 40 40 -40 40 40 keep",
                "marker 40 220 180 0 color=yellow keep",
            ]);
        }),
        ("notes", 1000, |world| {
            world.draw(&[
            "card 40 60 \"Sends to the whole team.\"",
            "card 400 130 \"The totals of this sheet come from the other three. Change them there and they follow.\"",
            "card 290 30 \"Dark\" icon=moon.fill color=purple",
        ]);
        }),
        ("halfway", 150, |world| {
            world.draw(&[
                "box 40 40 90 28 \"Search\"",
                "ellipse 40 102 90 36 \"This one\"",
                "arrow 260 60 380 130 \"Send it\"",
                "step 1 60 220 \"Type the name\"",
                "stroke 240 220 390 220",
            ]);
        }),
        ("hovered", 1000, |world| {
            world.draw(&["box 24 36 90 28 \"Search\"", "step 1 200 150 \"Type\""])
        }),
        ("looked", 400, |world| {
            world.desk.open_app(7, "Mail", "com.apple.mail");
            world.desk.open_window(1, 7, Rect::new(0.0, 200.0, 180.0, 80.0));
            let look =
                |shape: InkShape, area: Rect, only| Landing::of_look(&world.desk, shape, area, Duration::ZERO, only);
            let looks = [
                look(InkShape::Circle, Rect::new(40.0, 60.0, 90.0, 60.0), None),
                look(InkShape::Rect, Rect::new(200.0, 60.0, 120.0, 60.0), None),
                look(InkShape::Rect, Rect::new(100.0, 180.0, 120.0, 60.0), Some(7)),
            ];
            for look in looks {
                world.stage.draw(look, world.start).unwrap();
            }
        }),
    ];

    pub fn paint() -> std::io::Result<()> {
        let folder = std::env::args().nth(1).expect("the folder for the pictures");
        let companion = COMPANION.map(|story| (story, 160.0, Point::new(110.0, 40.0)));
        let drawings = DRAWINGS.map(|story| (story, AREA.h, Point::new(24.0, 50.0)));
        let answers = ANSWERS.map(|story| (story, TALL, Point::new(24.0, 50.0)));
        for ((name, later, tell), height, pointer) in companion.into_iter().chain(drawings).chain(answers) {
            let start = Instant::now();
            let hidden = Choices {
                companion: height < AREA.h,
                ..Choices::default()
            };
            let (stage, scene) = Stage::new(hidden, start);
            let desk = FakeDesk::new();
            let mut world = World {
                stage,
                scene,
                desk,
                start,
            };
            tell(&mut world);
            let strong = ["working", "asking", "shapes", "notes", "answer"]
                .contains(&name)
                .then_some((false, true, "strong"));
            for (is_dark, is_strong, look) in [(false, false, "light"), (true, false, "dark")]
                .into_iter()
                .chain(strong)
            {
                let shot = Shot {
                    area: Rect::new(0.0, 0.0, AREA.w, height),
                    pointer,
                    is_dark,
                    is_strong,
                };
                let picture = shot.paint(&world.scene.borrow(), start + Duration::from_millis(later));
                std::fs::write(Path::new(&folder).join(format!("{name}-{look}.png")), picture)?;
            }
        }
        Ok(())
    }
}
