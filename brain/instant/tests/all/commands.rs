//! What the user can say, and what comes of it.

use freefall_instant::{Dictation, InstantError, Intent, Last, Situation, did_not_run, pixel_at, recognize};
use freefall_kernel::{Frame, Platform};
use freefall_lines::testing::line as command;
use freefall_protocol::NotDone;
use freefall_protocol::brain::{FrameMeta, Point};

const MAC: Situation = Situation {
    platform: Platform::Macos,
    app: Some("Safari"),
    now: 100.0,
    last: None,
    overheard: false,
    open: &[],
    apps: &[],
};
const WINDOWS: Situation = Situation {
    platform: Platform::Windows,
    app: Some("chrome.exe"),
    ..MAC
};

fn frame(width: u32, height: u32) -> Frame {
    Frame::new([], width, height, 0.0)
}

/// The line on a frame of 1280 x 800, with nobody pointing.
fn line_in(situation: Situation, text: &str) -> Option<String> {
    let intent = recognize(text, &situation)?;
    let lines = intent.lines(&frame(1280, 800), None);
    Some(lines.map_or_else(|e| e.to_string(), |lines| lines.join("\n")))
}

fn line(text: &str) -> Option<String> {
    line_in(MAC, text)
}

fn assert_lines(situation: Situation, table: &[(&str, &str)]) {
    for (text, expected) in table {
        assert_eq!(line_in(situation.clone(), text).as_deref(), Some(*expected), "{text:?}");
    }
}

fn assert_for_the_model(situation: Situation, texts: &[&str]) {
    for text in texts {
        assert_eq!(recognize(text, &situation), None, "{text:?} in {:?}", situation.app);
    }
}

#[test]
fn scrolls_at_the_centre_of_the_frame() {
    assert_lines(
        MAC,
        &[
            ("scroll down", "scroll 640 400 down"),
            ("scroll down 3 times", "scroll 640 400 down 3"),
            ("Scroll up 5", "scroll 640 400 0 -600"),
            ("scroll down by 2 notches", "scroll 640 400 0 240"),
            ("scroll down a bit", "scroll 640 400 down 0.33"),
            ("scroll up a lot", "scroll 640 400 up 3"),
            // The app sees how much a page is there.
            ("Scroll down a full page", "scroll 640 400 down"),
            ("scroll up one whole screen", "scroll 640 400 up"),
            ("go down 2 pages", "scroll 640 400 down 2"),
            ("scroll down three pages", "scroll 640 400 down 3"),
            ("scroll up half a page", "scroll 640 400 up 0.5"),
            ("page down", "scroll 640 400 down"),
            ("Page up.", "scroll 640 400 up"),
        ],
    );
    assert_for_the_model(
        MAC,
        &[
            "scroll down 500",
            "scroll down 0",
            "scroll down 40 pages",
            "scroll down by",
            "scroll down and click buy",
            "scroll down a page and click the link",
        ],
    );
}

#[test]
fn again_means_the_scroll_of_the_last_seconds() {
    let after = |ago, far: &str| Situation {
        last: Last::of(&command(&format!("scroll 0 0 {far}")), MAC.now - ago),
        ..MAC
    };
    assert_lines(
        after(14.9, "0 360"),
        &[
            ("again", "scroll 640 400 0 360"),
            ("keep scrolling", "scroll 640 400 0 360"),
            ("another one", "scroll 640 400 0 360"),
            ("a little more", "scroll 640 400 down 0.33"),
            ("another page", "scroll 640 400 down"),
        ],
    );
    assert_lines(
        after(1.0, "up 2"),
        &[
            ("again", "scroll 640 400 up 2"),
            ("Another page, please", "scroll 640 400 up"),
            ("a bit more", "scroll 640 400 up 0.33"),
        ],
    );
    // To the side there are no pages.
    assert_lines(after(1.0, "-200 0"), &[("a bit more", "scroll 640 400 -200 0")]);

    let too_late = || after(15.1, "up");
    assert_for_the_model(too_late(), &["again", "a little more", "another one"]);
    assert_for_the_model(after(1.0, "0 0"), &["again"]);
    // It still names what to scroll by.
    assert_lines(too_late(), &[("another page", "scroll 640 400 down")]);
    assert_lines(MAC, &[("one more page", "scroll 640 400 down")]);
    assert_for_the_model(
        MAC,
        &[
            "again",
            "a little more",
            "another",
            "another one",
            "another tab",
            "next page",
        ],
    );
}

#[test]
fn presses_keys() {
    assert_lines(
        MAC,
        &[
            ("next tab", "press control+tab"),
            ("go to the previous tab", "press control+shift+tab"),
            ("zoom in", "press cmd+="),
            ("zoom out", "press cmd+-"),
            ("press cmd+t", "press cmd+t"),
            ("press command shift t", "press cmd+shift+t"),
            ("press the return key", "press return"),
            ("press\u{a0}cmd+t", "press cmd+t"),
            ("press delete", "press backspace"),
            ("press comma", "press comma"),
            ("press command comma", "press cmd+comma"),
            ("press plus", "press plus"),
            ("press the backtick key", "press backtick"),
        ],
    );
    // There, Delete deletes what comes after the cursor.
    assert_lines(
        WINDOWS,
        &[
            ("zoom in", "press control+="),
            ("next tab", "press control+tab"),
            ("press delete", "press forwarddelete"),
        ],
    );
    assert_for_the_model(MAC, &["press the blue button", "press", "press a b c d e f"]);
}

#[test]
fn clicks_only_where_the_user_points() {
    let pointed = |text| {
        let intent = recognize(text, &MAC).unwrap();
        intent.lines(&frame(640, 400), Some((10, 20))).unwrap()
    };
    for (text, line) in [
        ("click", "click 10 20"),
        ("double click", "double 10 20"),
        ("right-click here", "click 10 20 right"),
        ("right \t\u{a0} click", "click 10 20 right"),
        ("scroll up", "scroll 10 20 up"),
    ] {
        assert_eq!(pointed(text), [line], "{text:?}");
    }
    for pointer in [None, Some((640, 20)), Some((10, -1))] {
        let refused = Intent::Click.lines(&frame(640, 400), pointer).unwrap_err();
        assert_eq!(refused, InstantError::NoPointer);
        assert!(refused.to_string().starts_with("Point at what to click"));
    }
    assert_for_the_model(MAC, &["click the Send button", "left click", "double"]);
}

/// To say it stops everything, and whoever does that comes here afterwards.
#[test]
fn no_words_only_cancel_what_an_app_asks() {
    for (any, line) in [(false, "cancel"), (true, "cancel any")] {
        let intent = Intent::Cancel { any };
        assert_eq!(intent.lines(&frame(640, 400), None).unwrap(), [line]);
        assert!(!intent.needs_the_screen() && !intent.is_harmless());
    }
    assert_for_the_model(MAC, &["cancel", "cancel that", "cancela"]);
}

#[test]
fn opens_apps_and_folders_by_name() {
    assert_lines(
        MAC,
        &[
            ("open Safari", "open \"Safari\""),
            ("open\u{a0}Safari", "open \"Safari\""),
            // An app may have the same name.
            ("open the Downloads folder", "open \"Downloads folder\""),
            ("open my music folder", "open \"music folder\""),
            ("open music", "open \"music\""),
            ("open System Settings", "open \"System Settings\""),
            ("open ~/Projects", "open \"~/Projects\""),
            ("Open Notes.", "open \"Notes\""),
            ("open Notes.app.", "open \"Notes.app\""),
            ("open com.apple.Safari", "open \"com.apple.Safari\""),
            ("open README.md", "open \"README.md\""),
            ("open budget.csv", "open \"budget.csv\""),
            // Whoever writes to the agent may leave the capital letter out.
            ("abre slack", "open \"slack\""),
            ("abre la calculadora", "open \"calculadora\""),
            ("open /tmp/example.org", "open \"/tmp/example.org\""),
        ],
    );
    assert_for_the_model(
        MAC,
        &[
            "open",
            "open it",
            "open settings and turn on dark mode",
            // Of the Mac, or of the app in front?
            "open settings",
            "open the preview",
            "abre los ajustes",
            "abre los ajustes y activa el modo oscuro",
            "abre el correo de Ana",
            "abre una nueva factura",
            "open the file in Preview",
            "open one two three four five",
        ],
    );
}

#[test]
fn opens_web_pages_and_mail_drafts() {
    assert_lines(
        MAC,
        &[
            ("open example.com", "open \"https://example.com\""),
            ("Open github.com/trending", "open \"https://github.com/trending\""),
            // The full stop of a sentence, unless a path may end in it.
            ("Open Amazon.com.", "open \"https://Amazon.com\""),
            ("please open example.org:8443.", "open \"https://example.org:8443\""),
            ("open news.bbc.co.uk.", "open \"https://news.bbc.co.uk\""),
            ("open example.com/path.", "open \"https://example.com/path.\""),
            ("open http://example.com.", "open \"http://example.com.\""),
            ("open https://example.org/a!", "open \"https://example.org/a!\""),
            ("open HTTPS://example.org", "open \"HTTPS://example.org\""),
            (
                "please open \"example.com/path?q=one&sort=two#top\"",
                "open \"https://example.com/path?q=one&sort=two#top\"",
            ),
            (
                "open mailto:me@example.org?subject=Hi%20there&body=Hello",
                "open \"mailto:me@example.org?subject=Hi%20there&body=Hello\"",
            ),
        ],
    );
    assert_for_the_model(MAC, &["open \"example.com.\"", "open example.com and find the docs"]);
}

/// The model is never asked to try such an address some other way.
#[test]
fn an_address_it_does_not_open_is_refused_at_once() {
    let (scheme, address) = (
        "only HTTP, HTTPS and mailto drafts are supported",
        "check the link or mail address",
    );
    for (link, why) in [
        ("file:///Applications/Calculator.app", scheme),
        ("javascript:alert(1)", scheme),
        ("custom-app:run", scheme),
        ("https://user:secret@example.org", address),
        ("mailto:a@example.org?bcc=b@example.org", address),
    ] {
        for text in [format!("open {link}"), format!("open \"{link}\"")] {
            assert_eq!(line(&text).as_deref(), Some(why), "{text}");
        }
    }
    let long = format!("open example.com/{}", "a".repeat(200));
    assert_eq!(line(&long).unwrap(), "open address exceeds 200 characters");
}

#[test]
fn the_shortcuts_of_a_browser_in_two_languages() {
    let table = [
        ("find", "cmd+f", "control+f"),
        ("Open the find bar.", "cmd+f", "control+f"),
        ("search this page", "cmd+f", "control+f"),
        ("Abre la barra de búsqueda", "cmd+f", "control+f"),
        ("buscar en esta pagina", "cmd+f", "control+f"),
        ("Go back", "cmd+[", "alt+left"),
        ("Atrás", "cmd+[", "alt+left"),
        ("atra\u{301}s", "cmd+[", "alt+left"),
        ("volver atras", "cmd+[", "alt+left"),
        ("¿Puedes volver atrás?", "cmd+[", "alt+left"),
        ("go forward", "cmd+]", "alt+right"),
        ("Reload the page", "cmd+r", "control+r"),
        ("recarga la página", "cmd+r", "control+r"),
        ("open a new tab", "cmd+t", "control+t"),
        ("Nueva pestaña", "cmd+t", "control+t"),
        ("Undo that, please", "cmd+z", "control+z"),
        ("Deshacer", "cmd+z", "control+z"),
    ];
    let linux = Situation {
        platform: Platform::Linux,
        app: Some("Firefox"),
        ..MAC
    };
    for (text, mac, other) in table {
        assert_lines(MAC, &[(text, &format!("press {mac}"))]);
        assert_lines(WINDOWS, &[(text, &format!("press {other}"))]);
        assert_lines(linux.clone(), &[(text, &format!("press {other}"))]);
    }
    assert_for_the_model(
        MAC,
        &[
            "find Jev on this page",
            "go back to the inbox",
            "go back and close it",
            "undo the last three edits",
            "forward",
            "¡adelante!",
            "volver",
            "reload the app",
            "new tab with gmail",
            "busca Jev en esta página",
            // Words to act on, not a wish.
            "\"undo\"",
            "“go back”",
            "search 'this page'",
        ],
    );
}

/// cmd+r is Run in Xcode and Reply in Mail.
#[test]
fn elsewhere_the_model_decides_about_them() {
    for app in [
        None,
        Some(""),
        Some("Xcode"),
        Some("Mail"),
        Some("code.exe"),
        Some("Arcade"),
        Some("Mullvad VPN"),
    ] {
        let there = Situation { app, ..MAC };
        assert_for_the_model(
            there.clone(),
            &[
                "Open the find bar.",
                "go back",
                "go forward",
                "reload",
                "open a new tab",
                "atrás",
            ],
        );
        assert_lines(there, &[("undo", "press cmd+z")]);
    }
    for app in [
        "Safari Technology Preview",
        "Google Chrome Canary",
        "Firefox Developer Edition",
        "Brave Browser",
        "msedge.exe",
        " Mullvad Browser.EXE ",
        "Arc",
    ] {
        let there = Situation { app: Some(app), ..MAC };
        assert_lines(there, &[("reload", "press cmd+r")]);
    }
}

#[test]
fn takes_requests_as_people_make_them() {
    assert_lines(
        MAC,
        &[
            ("  please scroll down. ", "scroll 640 400 down"),
            ("Hey Freefall, could you scroll down please!", "scroll 640 400 down"),
            ("freefall,scroll down", "scroll 640 400 down"),
            ("SCROLL DOWN, PLEASE", "scroll 640 400 down"),
            ("Please, scroll down", "scroll 640 400 down"),
            ("Hey,\u{a0} freefall, scroll down", "scroll 640 400 down"),
        ],
    );
    assert_for_the_model(
        MAC,
        &[
            "",
            "   ",
            "please",
            "freefall,",
            "scroll down,,please!",
            "scroll\ndown",
            "find the cheapest flight",
        ],
    );
}

#[test]
fn for_the_music_and_stop_the_music_are_the_same_words_in_spanish() {
    let orders = ["Para la música.", "¿Me paras la canción?", "Para el vídeo"];
    assert_lines(MAC, &orders.map(|text| (text, "press playpause")));
    let overheard = Situation { overheard: true, ..MAC };
    assert_for_the_model(overheard, &orders);
}

/// Pasted columns hold long runs of spaces.
#[test]
fn spaces_between_words_do_not_matter() {
    for gap in [" \t\u{a0}", &" ".repeat(600)] {
        for (text, intent) in [
            (
                format!("open my Rain  Notes{gap}APP,{gap}Please.!"),
                Intent::Open("Rain  Notes".into()),
            ),
            (
                format!("open the Downloads{gap}folder{gap}application"),
                Intent::Open("Downloads".into()),
            ),
            (
                format!("press the ctrl+t{gap}keys{gap}please"),
                Intent::Press("control+t".into()),
            ),
            (
                format!("type \"hello  there\"{gap}please"),
                Intent::Type(Dictation {
                    text: "hello  there".into(),
                    is_sent: false,
                }),
            ),
        ] {
            assert_eq!(recognize(&text, &MAC), Some(intent), "{text:?}");
        }
        assert_eq!(recognize(&format!("scroll down,,{gap}please!"), &MAC), None);
        assert_eq!(recognize(&format!("open Notes{gap}and type hello"), &MAC), None);
    }
}

#[test]
fn the_pointer_is_found_in_what_the_frame_shows() {
    let shows = |region| {
        let frame = frame(128, 96);
        frame.describe(FrameMeta {
            seq: 1,
            region,
            ..FrameMeta::default()
        });
        frame
    };
    let at = |x, y, frame: &Frame| pixel_at(&Point { x, y }, frame);
    let screen = shows(Some([100.0, 50.0, 64.0, 48.0]));
    assert_eq!(at(110.0, 60.0, &screen), Some((20, 20)));
    assert_eq!(at(99.0, 60.0, &screen), None);
    assert_eq!(at(f64::NAN, 60.0, &screen), None);
    assert_eq!(at(1.0, 1.0, &shows(Some([0.0; 4]))), None);
    // Nobody says what it shows.
    assert_eq!(at(110.0, 60.0, &shows(None)), None);
    assert_eq!(at(110.0, 60.0, &frame(128, 96)), None);
}

#[test]
fn says_why_nothing_happened() {
    for (why, words) in [
        ("open_not_found", "no app or folder by that name"),
        ("no_tab: Mail: \"The divorce\"", "no tab or window by that name"),
        ("off_target_app: Notes", "this session only acts in its target app"),
        ("stale_target", "the screen changed; try again"),
        ("no_echo: Return was not pressed", "the terminal does not show the text"),
        (
            "guide_mode: Guide never acts",
            "Guide mode never acts; switch to Background or Drive to run it",
        ),
        ("bad_command: that key is never sent", "that key is never sent"),
        ("blocked by the safety gate", "blocked by the safety gate"),
        ("set OPENAI_API_KEY", "set OPENAI_API_KEY"),
        // An app of another version.
        ("app_not_ready", "app not ready"),
        ("file_locked: a_b.txt is in use", "file locked: a_b.txt is in use"),
    ] {
        assert_eq!(did_not_run("open Foo", why), format!("“open Foo” did not run: {words}"));
    }
    let long = did_not_run(&"x".repeat(90), &"y".repeat(400));
    assert_eq!(long.chars().count(), 300);
    assert!(long.starts_with(&format!("“{}” did", "x".repeat(80))));
}

#[test]
fn the_user_reads_no_code_of_an_app() {
    for code in NotDone::ALL {
        for why in [code.as_str().to_owned(), code.saying("look again")] {
            let told = did_not_run("open Foo", &why);
            let words = told.strip_prefix("“open Foo” did not run: ").unwrap();
            assert!(!words.is_empty() && !words.contains('_'), "{why}: {words}");
        }
    }
}
