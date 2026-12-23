//! Paints what Freefall shows into picture files, to look at it. Nothing
//! comes on the screen and nothing of the screen is in them.
//!
//! `cargo run -p freefall-stage --features testing --example drawings -- <folder> [clear]`
//!
//! `clear`: they lie on nothing, to lay them on a wallpaper.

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

    use freefall_lines::testing::line;
    use freefall_protocol::Label;
    use freefall_protocol::brain::InkShape;
    use freefall_stage::keys::{Cap, Keys};
    use freefall_stage::testing::{Shot, to_do};
    use freefall_stage::{Choices, Landing, Scene, Stage, TextSize, WhatsNew};
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Mapping, Point, Rect};
    use tokio::sync::watch;

    struct World {
        stage: Stage,
        scene: watch::Receiver<Scene>,
        desk: FakeDesk,
        start: Instant,
    }

    fn control() -> Cap {
        Cap {
            sign: Some('⌃'),
            name: "control".into(),
        }
    }

    /// In which the lines count.
    const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 280.0);
    const TALL: f64 = 480.0;

    impl World {
        fn notice(&mut self, about: &str) {
            let stops = "Di “cancela” para cancelar";
            self.stage.notice(about, stops, Duration::from_secs(3), self.start);
        }

        fn offline(&mut self) {
            self.stage.offline(Some(OFFLINE), self.start);
        }

        fn muted(&mut self, called: &str, keys: Keys) {
            self.stage.mute(true);
            let text = ["Muted. Press ", called, " to unmute."];
            self.stage.say_keys(text, keys, self.start);
        }

        fn failed(&mut self, what: &str, tried: &[&str]) {
            let tried: Vec<String> = tried.iter().map(|&tried| tried.into()).collect();
            let landing = Landing::of_failure(&self.desk, what, &tried);
            self.stage.draw(landing, self.start).expect("it is always told");
        }

        fn read_in(&mut self, text_size: TextSize) {
            self.stage.choose(Choices {
                companion: false,
                text_size,
                ..Choices::default()
            });
        }

        /// So many of the parts are done.
        fn plan(&mut self, parts: &[&str], done: usize, text_size: TextSize) {
            self.read_in(text_size);
            self.stage.label(Label::Working, self.start);
            self.plan_at(parts, done, 0);
        }

        fn plan_at(&mut self, parts: &[&str], done: usize, later: u64) {
            let now = self.start + Duration::from_millis(later);
            self.stage.plan(&to_do(parts, done), now);
        }

        /// So much of it they have tried.
        fn whats_new(&mut self, [title, tries @ ..]: [&str; 3], tried: usize, text_size: TextSize) {
            self.read_in(text_size);
            let tries = tries.iter().enumerate();
            let new = WhatsNew {
                title: title.into(),
                tries: tries.map(|(n, &says)| (says.into(), n < tried)).collect(),
            };
            self.stage.whats_new(Some(&new), self.start);
        }

        /// Lines of the agent, whose numbers are points here.
        fn draw(&mut self, lines: &[&str]) {
            self.draw_at(lines, 0);
        }

        fn draw_at(&mut self, lines: &[&str], later: u64) {
            let area = Rect::new(0.0, 0.0, AREA.w, TALL);
            let picture = Mapping {
                width: area.w as u32,
                height: area.h as u32,
                display: 1,
                area,
            };
            for text in lines {
                let landing = Landing::find(&self.desk, &line(text), Some(picture), None, None, |_| Vec::new());
                self.stage
                    .draw(landing, self.start + Duration::from_millis(later))
                    .unwrap_or_else(|error| panic!("{text}: {error}"));
            }
        }
    }

    /// What happens before the picture, and how many milliseconds later it is.
    type Story<'a> = (&'a str, u64, Tell<'a>);
    type Tell<'a> = &'a dyn Fn(&mut World);

    const COMPANION: [Story; 30] = [
        ("idle", 0, &|_| {}),
        ("listening", 100, &|world| {
            world.stage.microphone(true, world.start);
            world.stage.level(0.7);
        }),
        ("heard", 520, &|world| {
            world.stage.microphone(true, world.start);
            world.stage.level(0.5);
            world.stage.transcript("Open the budget", world.start);
            let later = world.start + Duration::from_millis(400);
            world.stage.transcript("Open the budget and send it", later);
        }),
        ("question", 600, &|world| {
            world.stage.microphone(true, world.start);
            world.stage.level(0.5);
            world.stage.transcript("When is my next meeting?", world.start);
        }),
        ("reply", 2000, &|world| {
            let text = "At **four**, with the design team. It takes an hour.";
            world.stage.say(text, world.start);
        }),
        ("thinking", 100, &|world| {
            world.stage.label(Label::Thinking, world.start)
        }),
        ("working", 1600, &|world| {
            world.stage.label(Label::Working, world.start);
            world.stage.say("Opening the budget in Numbers.", world.start);
        }),
        ("said", 300, &|world| {
            world.stage.say("Opening the budget in Numbers.", world.start)
        }),
        ("two-lines", 560, &|world| {
            let text = "I found **three budgets**. The newest one is from **Monday**.";
            world.stage.say(text, world.start);
        }),
        ("long", 3000, &|world| {
            let text = "I found three budgets. The newest one is from **Monday**, and its first sheet has the totals that \
                    you asked for, with the numbers of each team and a chart that nobody has looked at since.";
            world.stage.say(text, world.start);
        }),
        ("asking", 1300, &|world| {
            world.stage.label(Label::Asking, world.start);
            world.stage.ask("Press Send", Duration::from_secs(5), world.start);
        }),
        ("asking-long", 200, &|world| {
            world.stage.label(Label::Asking, world.start);
            let about = "Move 214 messages from last year to the bin";
            world.stage.ask(about, Duration::from_secs(5), world.start);
        }),
        ("notice", 1000, &|world| {
            world.stage.label(Label::Working, world.start);
            let about = "Send \"I'll be late\" to Ana";
            world.notice(about);
        }),
        ("notice-long", 200, &|world| {
            world.stage.label(Label::Working, world.start);
            let about = "Send \"I'll be late, the train stands still and nobody knows for how long\" to Ana";
            world.notice(about);
        }),
        ("paused", 1000, &|world| world.stage.label(Label::Paused, world.start)),
        ("error", 1000, &|world| {
            world.stage.error("No connection to the brain", world.start)
        }),
        ("done", 160, &|world| world.stage.done(world.start)),
        ("flying", 90, &|world| {
            world.stage.fly(Point::new(320.0, 30.0), world.start)
        }),
        ("landed", 300, &|world| {
            world.stage.fly(Point::new(320.0, 60.0), world.start)
        }),
        ("hint", 1000, &|world| {
            world.stage.hint(Some("Say “open Notes”"), None, world.start)
        }),
        ("hint-of-the-switch", 1000, &|world| {
            world.stage.hint(Some("Turn on Dardo"), None, world.start)
        }),
        ("loading", 1000, &|world| {
            let icon = Some(Point::new(480.0, 24.0));
            world.stage.hint(Some("Loading, 61%"), icon, world.start);
            let next = world.start + Duration::from_millis(800);
            world.stage.hint(Some("Loading, 62%"), icon, next);
        }),
        ("no-internet", 1000, &|world| {
            world.offline();
            let icon = Some(Point::new(480.0, 24.0));
            world.stage.hint(Some(OFFLINE), icon, world.start);
        }),
        ("where-it-lives", 1000, &|world| {
            world.stage.point(Point::new(480.0, 24.0), world.start);
            let text = ["I live up here. ", "Control twice", " mutes me."];
            world.stage.say_keys(text, Keys::Twice(control()), world.start);
        }),
        ("muted", 1000, &|world| {
            world.muted("Control twice", Keys::Twice(control()))
        }),
        ("muted-comes", 310, &|world| {
            world.muted("Control twice", Keys::Twice(control()))
        }),
        ("muted-large", 1000, &|world| {
            world.stage.choose(Choices {
                text_size: TextSize::ExtraLarge,
                ..Choices::default()
            });
            world.muted("Control twice", Keys::Twice(control()));
        }),
        ("muted-by-keys", 1000, &|world| {
            let space = Cap {
                sign: None,
                name: "space".into(),
            };
            world.muted("⌃Space", Keys::Together(vec![control(), space]));
        }),
        ("muted-still", 1000, &|world| {
            world.stage.mute(true);
            let text = [
                "🎉 Updated to 1.2.3. Still muted: press ",
                "Control twice",
                " to unmute",
            ];
            world.stage.say_keys(text, Keys::Twice(control()), world.start);
        }),
        ("at-the-edge", 700, &|world| {
            world.stage.fly(Point::new(480.0, 60.0), world.start);
            world.stage.label(Label::Working, world.start);
            world.stage.say("It is in the other window.", world.start);
        }),
    ];

    const OFFLINE: &str = "No internet. I'll go on when it's back.";

    /// It says so for a moment, and then shows it whatever it does.
    const WITHOUT: [Story; 8] = [
        ("offline", 1000, &|world| world.offline()),
        ("offline-still", 9000, &|world| world.offline()),
        ("offline-heard", 9000, &|world| {
            world.offline();
            world.stage.microphone(true, world.start);
            world.stage.level(0.65);
        }),
        ("offline-thinking", 9000, &|world| {
            world.offline();
            world.stage.label(Label::Thinking, world.start);
        }),
        ("offline-working", 9000, &|world| {
            world.offline();
            world.stage.label(Label::Working, world.start);
        }),
        ("offline-muted", 9000, &|world| {
            world.offline();
            world.stage.mute(true);
        }),
        ("offline-paused", 9000, &|world| {
            world.offline();
            world.stage.label(Label::Paused, world.start);
        }),
        ("offline-at-the-bottom", 700, &|world| {
            world.offline();
            world.stage.label(Label::Thinking, world.start - Duration::from_secs(1));
            world.stage.point(Point::new(120.0, 150.0), world.start);
        }),
    ];

    /// A text as it is written, picture by picture.
    const TYPED: &str = "Hi Ana, the budget is attached. The totals are on the first sheet, and the numbers of each \
                         team follow. Tell me if anything is missing before Friday, and I will add it.";
    const FRAMES: [u64; 8] = [20, 60, 110, 170, 240, 330, 450, 700];

    /// Of all alphabets, with what reaches far up and down.
    const LETTERS: [&str; 11] = [
        "¿Envío el mensaje a Íñigo? ¡Él dijo que sí!",
        "ÁÉÍÓÚ Ñ Ü Ç À Ê Õ Å Š Ž gjpqy",
        "Naïve façade — “quotes” … 12,50 € 3½ ²",
        "Привет, как дела?",
        "你好，世界",
        "こんにちは",
        "안녕하세요",
        "नमस्ते दुनिया",
        "مرحبا بالعالم",
        "👩\u{200d}👩\u{200d}👧 🇪🇸 👍🏽 e\u{301}",
        "ÁÉÑ gjpqy ÁÉÑ gjpqy ÁÉÑ gjpqy ÁÉÑ gjpqy ÁÉÑ gjpqy ÁÉÑ gjpqy ÁÉÑ gjpqy",
    ];

    const LONG: &str = r###"answer "## Export the search results as a PDF\nYou can do it from this window in four steps:\n1. Type what you want in the **Search** field (it already says `invoice`).\n2. Click **Search**. The results list shows 3 invoices.\n3. Open the one you need, for example *invoice result 1*.\n4. Press `cmd+p`, then choose **Save as PDF** in the print dialog.\n## Good to know\n- The PDF keeps the result's links.\n- Nothing is sent until you click **Send**.\n```\nFile > Print... > PDF > Save as PDF\n```\n---\nIf you do not see **Save as PDF**, update macOS and try again. That is all there is to it, and it works in every other app too.""###;

    const TODAY: &str = r###"answer "## Today\n- **10:00** Review of the budget\n- **13:30** Lunch\n- **16:00** The design team, for an hour\n\nThe evening is free.""###;

    /// On all of a display: the second one takes the place of the first.
    const ROW: [Story; 2] = [
        ("row-first", 1000, &|world| world.draw(&[TODAY])),
        ("row-second", 3000, &|world| {
            world.draw(&[TODAY]);
            world.draw_at(
                &["answer 420 260 \"The **budget** is this file. It is from Monday.\""],
                2000,
            );
        }),
    ];

    const LINES: &str = "answer \"The **budget** is the file from Monday. Its first sheet has the totals of each team, \
                         and the second one says how they were counted. Design has **1,240 €**, less than in October.\"";

    /// These two are at the bottom, beside what they are about.
    const ABOUT: [Story; 2] = [
        ("answer", 1000, &|world| {
            world.draw(&["answer 30 60 \"The **Search** box is at the top.\"", "step 1 300 300"]);
        }),
        ("answer-beside", 1000, &|world| {
            let answer = "answer 40 60 \"It is **here**. Press `cmd+f`, or [click it](x).\"";
            world.draw(&["box 60 200 120 34 \"Search\"", "box 60 260 120 34 \"Send it\"", answer]);
        }),
    ];
    const ANSWERS: [Story; 7] = [
        ("answer-line", 1000, &|world| {
            world.draw(&["answer \"The total is **1,240 €**.\""])
        }),
        ("answer-lines", 1000, &|world| world.draw(&[LINES])),
        ("answer-today", 1000, &|world| world.draw(&[TODAY])),
        ("answer-steps", 1000, &|world| {
            world.draw(&[
                r#"answer "1. Open **Settings**, and there the page that says Sound.\n2. Choose *Speakers*.\n3. Say it again.""#,
            ]);
        }),
        ("answer-from-right", 1000, &|world| {
            world.draw(&[
                "answer \"الاجتماع القادم في الساعة **16:00** مع فريق التصميم، في الغرفة الكبيرة، ويستمر ساعة.\"",
            ]);
        }),
        ("answer-code", 1000, &|world| {
            world.draw(&[r#"answer "Run this:\n```\ncargo test\n  --all\n```""#]);
        }),
        ("answer-long", 1000, &|world| world.draw(&[LONG])),
    ];
    /// In larger letters.
    const LARGE: [Story; 4] = [
        ("answer-large", 1000, &|world| {
            world.read_in(TextSize::Large);
            world.draw(&[LINES]);
        }),
        ("answer-largest", 1000, &|world| {
            world.read_in(TextSize::ExtraLarge);
            world.draw(&[LINES]);
        }),
        ("answer-line-largest", 1000, &|world| {
            world.read_in(TextSize::ExtraLarge);
            world.draw(&["answer \"The total is **1,240 €**.\""]);
        }),
        ("failed-largest", 1000, &|world| {
            world.read_in(TextSize::ExtraLarge);
            world.failed("The total is not in the budget yet.", &["Open it: it is locked"]);
        }),
    ];
    const FAILED: [Story; 5] = [
        ("failed", 1000, &|world| {
            world.failed(
                "No he podido copiar los enlaces.",
                &[
                    "Abrir la colección Audio: Instagram dice que no está disponible",
                    "Cargarla otra vez: lo mismo",
                    "Ir desde tu perfil: no sale",
                ],
            );
        }),
        ("failed-english", 1000, &|world| {
            world.failed(
                "The invoice of March is in your downloads, but I could not send it to Ana.",
                &[
                    "Attach it in Mail: Send stays off",
                    "Drag it into the message: nothing happens",
                ],
            );
        }),
        ("failed-short", 1000, &|world| world.failed("No network.", &[])),
        ("failed-from-right", 1000, &|world| {
            world.failed(
                "لم أتمكن من نسخ المجموع إلى الميزانية.",
                &["فتح الميزانية: الملف مقفل", "فتح نسخة يوم الاثنين: لم يتغير شيء"],
            );
        }),
        ("failed-long", 1000, &|world| {
            world.failed(
                "He encontrado las tres facturas de noviembre y las he guardado en la carpeta de Hacienda, pero no he \
                 podido subirlas a la web de la gestoría, que no carga.",
                &[
                    "Abrir la web de la gestoría: el servidor no responde y la página se queda en blanco",
                    "Abrirla en Safari en lugar de en Chrome: tampoco carga",
                    "Entrar por el enlace del último correo de la gestoría: lleva a la misma página, que sigue en blanco",
                    "Subirlas desde la carpeta que compartes con ellos en Drive: no tienes permiso para añadir nada",
                    "Esperar un minuto y volver a cargarla: lo mismo",
                ],
            );
        }),
    ];

    /// In its middle, and at its end.
    const SCROLLED: [Story; 2] = [
        ("answer-middle", 1000, &|world| world.draw(&[LONG])),
        ("answer-end", 1000, &|world| world.draw(&[LONG])),
    ];

    /// What the agent goes through.
    const LISTS: [Story; 14] = [
        ("list", 1000, &|world| world.plan(&PARTS, 1, TextSize::Standard)),
        ("list-begins", 1000, &|world| world.plan(&PARTS, 0, TextSize::Standard)),
        ("list-done", 1000, &|world| world.plan(&PARTS, 3, TextSize::Standard)),
        ("list-one", 1000, &|world| {
            world.plan(&PARTS[..1], 0, TextSize::Standard)
        }),
        ("list-nine", 1000, &|world| {
            world.plan(&LONG_PARTS, 4, TextSize::Standard)
        }),
        ("list-large", 1000, &|world| world.plan(&PARTS, 1, TextSize::Large)),
        ("list-largest", 1000, &|world| {
            world.plan(&LONG_PARTS, 4, TextSize::ExtraLarge)
        }),
        ("list-from-right", 1000, &|world| {
            let parts = [
                "افتح الميزانية",
                "انسخ المجموع من الورقة الأولى إلى الرسالة",
                "أرسلها إلى Ana",
            ];
            world.plan(&parts, 1, TextSize::Standard);
        }),
        ("list-answer", 1000, &|world| {
            world.plan(&PARTS, 1, TextSize::Standard);
            world.draw(&["answer \"The total is **1,240 €**. It is on the second page.\""]);
        }),
        ("list-new", 1000, &|world| world.whats_new(NEW, 0, TextSize::Standard)),
        ("list-new-tried", 1000, &|world| {
            world.whats_new(NEW, 1, TextSize::Standard)
        }),
        ("list-new-spanish", 1000, &|world| {
            world.whats_new(NEW_IN_SPANISH, 1, TextSize::Standard)
        }),
        ("list-new-largest", 1000, &|world| {
            world.whats_new(NEW_IN_SPANISH, 1, TextSize::ExtraLarge)
        }),
        ("list-failed", 1000, &|world| {
            world.plan(&PARTS, 1, TextSize::Standard);
            world.failed(
                "I found the invoice, but I could not copy its total.",
                &[
                    "Open the budget: Numbers says that it is damaged",
                    "Open the copy of Monday: the same",
                ],
            );
        }),
    ];
    /// What they ask for while the agent is at something else.
    const WAITS: [Story; 10] = [
        ("waits", 1000, &|world| world.plan(&COURT, 0, TextSize::Standard)),
        ("waits-two", 1000, &|world| {
            let parts = [&COURT[..], &["+Buscar la factura de marzo"]].concat();
            world.plan(&parts, 0, TextSize::Standard);
        }),
        ("waits-now", 1000, &|world| world.plan(&COURT, 1, TextSize::Standard)),
        ("waits-one-done", 1000, &|world| {
            let parts = [&COURT[..], &["+Buscar la factura de marzo"]].concat();
            world.plan(&parts, 2, TextSize::Standard);
        }),
        ("waits-done", 1000, &|world| world.plan(&COURT, 2, TextSize::Standard)),
        ("waits-long", 1000, &|world| {
            let long = "+Buscar en el correo la factura de la luz de noviembre y apuntar el total en la hoja";
            world.plan(&[COURT[0], long, COURT[1]], 0, TextSize::Standard);
        }),
        ("waits-largest", 1000, &|world| {
            world.plan(&COURT, 0, TextSize::ExtraLarge)
        }),
        ("waits-from-right", 1000, &|world| {
            world.plan(&["افتح الميزانية", "+أرسلها إلى Ana"], 0, TextSize::Standard);
        }),
        ("waits-answer", 1000, &|world| {
            world.plan(&COURT, 0, TextSize::Standard);
            world.draw(&["answer \"Escrito a Ana, **sin enviar**. ¿Lo envío?\""]);
        }),
        ("waits-on-a-list", 1000, &|world| {
            let parts = ["Buscar el presupuesto", "Escribir a Ana", "Enviar el correo", COURT[1]];
            world.plan(&parts, 1, TextSize::Standard);
        }),
    ];
    const COURT: [&str; 2] = ["Escribir a Ana", "+Reservar la pista de las siete"];
    /// A part is crossed off, picture by picture.
    const CROSSED: [u64; 9] = [0, 40, 80, 125, 170, 210, 250, 310, 375];
    const PARTS: [&str; 3] = [
        "Find the invoice of November",
        "Copy the total to the budget",
        "Write it to Ana",
    ];
    const NEW: [&str; 3] = [
        "New: the tabs of your terminal have numbers",
        "Say “one” in any app to go to the first",
        "Say “two” to go to the second",
    ];
    const NEW_IN_SPANISH: [&str; 3] = [
        "Nuevo: las pestañas de tu terminal tienen número",
        "Di «uno» en cualquier app y vas a la primera",
        "Di «dos» y vas a la segunda",
    ];
    const LONG_PARTS: [&str; 9] = [
        "Find the invoice of November",
        "Look for the mails that Ana has sent since Monday, and open the newest one",
        "Save its attachment to the folder of the project",
        "Open the budget in Numbers",
        "Copy the total of the invoice to the second sheet, below the one of October",
        "Check that the sum at the end is still right",
        "Export the first sheet as a PDF",
        "Write to Ana that all of it is done, with the PDF and the new sum in the mail",
        "Close Numbers",
    ];

    const DRAWINGS: [Story; 7] = [
        ("shapes", 1000, &|world| {
            world.draw(&[
                "box 40 40 90 28 \"Search\"",
                "ellipse 40 102 90 36 \"This one\"",
                "arrow 260 60 380 130 \"Send it\"",
                "line 260 170 390 170",
                "highlight 40 170 90 24",
            ]);
        }),
        ("steps", 1000, &|world| {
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
        ("strokes", 7000, &|world| {
            world.draw(&[
                "stroke 40 60 100 40 160 80 220 60 keep",
                "pen 40 140 40 -30 40 40 40 -40 40 40 keep",
                "marker 40 220 180 0 color=yellow keep",
            ]);
        }),
        ("notes", 1000, &|world| {
            world.draw(&[
            "card 40 60 \"Sends to the whole team.\"",
            "card 400 130 \"The totals of this sheet come from the other three. Change them there and they follow.\"",
            "card 290 30 \"Dark\" icon=moon.fill color=purple",
        ]);
        }),
        ("halfway", 150, &|world| {
            world.draw(&[
                "box 40 40 90 28 \"Search\"",
                "ellipse 40 102 90 36 \"This one\"",
                "arrow 260 60 380 130 \"Send it\"",
                "step 1 60 220 \"Type the name\"",
                "stroke 240 220 390 220",
            ]);
        }),
        ("hovered", 1000, &|world| {
            world.draw(&["box 24 36 90 28 \"Search\"", "step 1 200 150 \"Type\""])
        }),
        ("looked", 400, &|world| {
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

    /// Stories in an area of that size, with the pointer there.
    struct Scenes<'a> {
        stories: &'a [Story<'a>],
        /// After the names of their pictures.
        ending: &'a str,
        area: Rect,
        pointer: Point,
        /// How much of a long answer is above what shows.
        scrolled: f64,
        /// Without the companion one sees the drawings better.
        companion: bool,
    }

    pub fn paint() -> std::io::Result<()> {
        let folder = std::env::args().nth(1).expect("the folder for the pictures");
        let typing = |world: &mut World| world.stage.typing(TYPED, world.start);
        let names = FRAMES.map(|later| format!("typing-{later:03}"));
        let frames: Vec<Story> = FRAMES
            .iter()
            .zip(&names)
            .map(|(later, name)| (&**name, *later, &typing as Tell))
            .collect();
        let crossing = |world: &mut World| {
            world.plan(&PARTS, 1, TextSize::Standard);
            world.plan_at(&PARTS, 2, 1000);
        };
        let names = CROSSED.map(|later| format!("list-crossed-{later:03}"));
        let crossed: Vec<Story> = CROSSED
            .iter()
            .zip(&names)
            .map(|(later, name)| (&**name, 1000 + *later, &crossing as Tell))
            .collect();
        let drawn = |stories, area| Scenes {
            stories,
            ending: "",
            area,
            pointer: Point::new(24.0, 50.0),
            scrolled: 0.0,
            companion: false,
        };
        let told = |stories| Scenes {
            stories,
            ending: "",
            area: Rect::new(0.0, 0.0, 540.0, 232.0),
            pointer: Point::new(10.0, 10.0),
            scrolled: 0.0,
            companion: true,
        };
        let whole = |stories| Scenes {
            area: Rect::new(0.0, 0.0, 960.0, 600.0),
            pointer: Point::new(380.0, 300.0),
            ..told(stories)
        };
        let tall = Rect::new(0.0, 0.0, AREA.w, TALL);
        let large = Rect::new(0.0, 0.0, 640.0, 560.0);
        // Cards, which have buttons only while the pointer is on them.
        let read = |stories, area| Scenes {
            pointer: Point::new(8.0, 470.0),
            ..drawn(stories, area)
        };
        let pointed = |stories, area| Scenes {
            ending: "-pointed",
            pointer: Point::new(300.0, 60.0),
            ..drawn(stories, area)
        };
        for (n, text) in LETTERS.iter().enumerate() {
            let typed = |world: &mut World| world.stage.typing(text, world.start);
            let said = |world: &mut World| world.stage.say(text, world.start);
            let asked = |world: &mut World| {
                world.stage.label(Label::Asking, world.start);
                world.stage.ask(text, Duration::from_secs(5), world.start);
            };
            let ways: [Story; 4] = [
                ("typed", 900, &typed),
                ("coming", 180, &typed),
                ("said", 1300, &said),
                ("asked", 900, &asked),
            ];
            for (how, later, tell) in ways {
                let name = format!("letters-{how}-{n:02}");
                told(&[]).paint(Path::new(&folder), &(&name, later, tell))?;
            }
        }
        // A line that draws takes neither a quote nor what joins people.
        let letters = LETTERS.map(|text| text.replace(['“', '”', '\u{200d}'], ""));
        let answer = format!("answer \"## {}\\n{}\"", letters[0], letters[1..10].join("\\n"));
        let list = format!("answer \"1. {}\"", letters[..10].join("\\n- "));
        let answered = |world: &mut World| world.draw(&[&answer]);
        let listed = |world: &mut World| world.draw(&[&list]);
        for scenes in [
            told(&frames),
            told(&COMPANION),
            told(&WITHOUT),
            whole(&ROW),
            drawn(&DRAWINGS, AREA),
            read(&ABOUT, tall),
            read(&ANSWERS, tall),
            pointed(&ANSWERS, tall),
            read(&LARGE, large),
            pointed(&LARGE, large),
            read(&FAILED, tall),
            pointed(&FAILED, tall),
            read(&LISTS, large),
            pointed(&LISTS, large),
            read(&WAITS, tall),
            pointed(&WAITS, tall),
            read(&crossed, Rect::new(0.0, 0.0, 440.0, 170.0)),
            Scenes {
                scrolled: 90.0,
                ..pointed(&SCROLLED[..1], tall)
            },
            Scenes {
                scrolled: 9000.0,
                ..read(&SCROLLED[1..], tall)
            },
            read(
                &[("letters-card", 1000, &answered), ("letters-list", 1000, &listed)],
                tall,
            ),
        ] {
            for story in scenes.stories {
                scenes.paint(Path::new(&folder), story)?;
            }
        }
        Ok(())
    }

    impl Scenes<'_> {
        fn paint(&self, folder: &Path, (name, later, tell): &Story) -> std::io::Result<()> {
            let start = Instant::now();
            let choices = Choices {
                companion: self.companion,
                ..Choices::default()
            };
            let (stage, scene) = Stage::new(choices, start);
            let mut world = World {
                stage,
                scene,
                desk: FakeDesk::new(),
                start,
            };
            tell(&mut world);
            let is_strong = [
                "working", "asking", "muted", "shapes", "notes", "answer", "failed", "list",
            ]
            .contains(name);
            let looks = [("light", false, false), ("dark", true, false), ("strong", false, true)];
            for (look, is_dark, is_strong) in &looks[..if is_strong { 3 } else { 2 }] {
                // As on a screen of today, and as on one with larger pixels.
                for (scale, pixels) in [(2.0, ""), (1.0, "-1x")] {
                    let shot = Shot {
                        area: self.area,
                        pointer: self.pointer,
                        is_dark: *is_dark,
                        is_strong: *is_strong,
                        scale,
                        scrolled: self.scrolled,
                        has_desk: std::env::args().nth(2).is_none(),
                    };
                    let picture = shot.paint(&world.scene.borrow(), start + Duration::from_millis(*later));
                    let ending = self.ending;
                    std::fs::write(folder.join(format!("{name}{ending}-{look}{pixels}.png")), picture)?;
                }
            }
            Ok(())
        }
    }
}
