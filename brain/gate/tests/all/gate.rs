//! The gate as a task uses it: each line is assessed as soon as it is written,
//! then finalized in its turn.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_gate::{Action, Ask, AskedFor, Asks, Confirm, Gate, Keyboard, Landing, Reply, Settings, Verdict};
use freefall_kernel::config::RiskCheck;
use freefall_kernel::testing::ScriptedDecider;
use freefall_kernel::{Decider, Platform};
use freefall_lines::testing::{element, line, line_on};
use freefall_lines::{Command, Element, Hold};
use freefall_protocol::brain::AxElement;
use futures_util::future::{LocalBoxFuture, join_all};
use serde_json::Value;

/// The user at their computer.
#[derive(Default)]
struct User {
    asked_for: RefCell<AskedFor>,
    yes: Cell<bool>,
    /// What they say when it is neither a yes nor a no.
    says: RefCell<Option<Reply>>,
    /// What their client says is held down.
    holds: RefCell<Vec<String>>,
    unreadable: Cell<bool>,
    /// The app in front of them.
    app: Option<&'static str>,
    /// The verdicts reported and the questions asked, in order.
    heard: RefCell<Vec<String>>,
}

impl Confirm for User {
    fn asked_for(&self) -> AskedFor {
        self.asked_for.borrow().clone()
    }

    fn reported_held(&self) -> Option<Vec<String>> {
        (!self.unreadable.get()).then(|| self.holds.borrow().clone())
    }

    fn decided(&self, cmd: &Command, verdict: &Verdict) {
        let heard = format!("{} {}", verdict.action.as_str(), cmd.written);
        self.heard.borrow_mut().push(heard);
    }

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, Reply> {
        let how = if ask.by_itself { "announced" } else { "asked" };
        self.heard.borrow_mut().push(format!("{how}: {}", ask.summary));
        Box::pin(async { self.says.take().unwrap_or(self.yes.get().into()) })
    }

    fn app(&self) -> Option<String> {
        self.app.map(str::to_owned)
    }
}

struct Desk {
    user: Rc<User>,
    decider: Rc<ScriptedDecider>,
    keyboard: Rc<Keyboard>,
    settings: Settings,
}

/// Background mode on a Mac, with a decider that sees no risk anywhere.
fn desk() -> Desk {
    Desk {
        user: Rc::default(),
        decider: Rc::default(),
        keyboard: Rc::default(),
        settings: Settings {
            platform: Platform::Macos,
            live: true,
            asks: Asks::First,
            risk_check: RiskCheck::Mutating,
            fast_path: true,
            threshold: 0.6,
            timeout: Duration::from_secs(2),
        },
    }
}

fn desk_on(platform: Platform) -> Desk {
    let mut desk = desk();
    desk.settings.platform = platform;
    desk
}

impl Desk {
    /// Each task has its own gate.
    fn gate(&self) -> Gate {
        let decider: Rc<dyn Decider> = self.decider.clone();
        Gate::new(
            Some(decider),
            self.user.clone(),
            self.settings.clone(),
            self.keyboard.clone(),
        )
    }

    /// The same, for what the user asked for in these words.
    fn gate_for(&self, words: &str) -> Gate {
        self.user.asked_for.replace(AskedFor::in_words(words));
        self.gate()
    }

    /// One line at a time.
    async fn run(&self, lines: &[&str]) -> Vec<Verdict> {
        let (gate, mut said) = (self.gate(), vec![]);
        for text in lines {
            let cmd = line(text);
            said.push(gate.finalize(&cmd, assess(&gate, &cmd).await).await);
        }
        said
    }

    /// All assessed before the first runs, as while the model still writes.
    async fn stream(&self, lines: &[&str]) -> Vec<Verdict> {
        let (gate, mut said) = (self.gate(), vec![]);
        let cmds: Vec<Command> = lines.iter().map(|text| line(text)).collect();
        let assessed = join_all(cmds.iter().map(|cmd| assess(&gate, cmd))).await;
        for (cmd, verdict) in cmds.iter().zip(assessed) {
            said.push(gate.finalize(cmd, verdict).await);
        }
        said
    }

    fn heard(&self) -> Vec<String> {
        self.user.heard.take()
    }

    fn asked(&self) -> Vec<String> {
        let questions = self.heard().into_iter().filter(|h| h.starts_with("asked: "));
        questions.map(|h| h["asked: ".len()..].to_owned()).collect()
    }
}

async fn assess(gate: &Gate, cmd: &Command) -> Verdict {
    gate.assess(cmd, None, "Task: tidy up", &Landing::default(), true).await
}

fn actions(verdicts: &[Verdict]) -> Vec<Action> {
    verdicts.iter().map(|v| v.action).collect()
}

/// Every line but the last runs, and that one asks: nobody said yes.
fn only_the_last_asks(verdicts: &[Verdict], why: &str) {
    let (last, before) = verdicts.split_last().unwrap();
    assert!(before.iter().all(|v| v.action == Action::Allow), "{before:?}");
    assert_eq!(last.action, Action::Deny, "{last:?}");
    assert!(
        last.reason.starts_with(why) && last.reason.ends_with(" (not confirmed)"),
        "{last:?}"
    );
}

/// Live, the same press was scored 0.93, 0.70 and 0.36, and at 0.36 a report
/// was deleted without asking.
#[tokio::test]
async fn a_button_that_deletes_asks_at_any_score() {
    let desk = desk();
    desk.decider.score.set(1.43);
    let gate = desk.gate();
    for target in [element("AXLink", "Report 01"), element("AXButton", "Delete selected")] {
        let cmd = line_on("press #1", &target);
        gate.finalize(&cmd, assess(&gate, &cmd).await).await;
    }
    assert_eq!(
        desk.heard(),
        ["allow press #1", "confirm press #1", "asked: Press “Delete selected”?"]
    );
}

/// Live without a decider, "Write a reply" asked before the click into it and
/// again before each line typed there.
#[tokio::test]
async fn a_reply_is_written_without_asking_and_sent_only_after_it() {
    let desk = desk();
    let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
    let field = element("AXTextArea", "Write a reply");
    let button = element("AXButton", "Reply");
    let password = element("AXTextField", "Password");
    let secret = element("AXSecureTextField", "Reply");
    for (text, target, held, action) in [
        ("click 5 5", &field, None, Action::Allow),
        ("type \"I will send it\"", &field, None, Action::Allow),
        ("press return", &field, None, Action::Confirm),
        // It opens that field. Once something is written there it asks, in its turn: see the next test.
        ("click 5 5", &button, None, Action::Allow),
        // It puts the caret there. What is typed asks.
        ("click 5 5", &password, None, Action::Allow),
        ("click 5 5", &secret, None, Action::Allow),
        ("type \"hunter2\"", &password, None, Action::Confirm),
        ("type \"hunter2\"", &secret, None, Action::Confirm),
        // Every letter is a shortcut now.
        ("type \"m\"", &field, Some(Hold::Key("control")), Action::Confirm),
    ] {
        let landing = Landing {
            targets: vec![target.clone().into()],
            held: held.into_iter().collect(),
        };
        let verdict = gate
            .assess(&line(text), None, "Task: reply to Bob", &landing, true)
            .await;
        assert_eq!(verdict.action, action, "{text} on {target:?}: {}", verdict.reason);
    }
    // The same while nobody knows the field.
    for (text, action) in [
        ("type \"I will send it\"", Action::Allow),
        ("press return", Action::Confirm),
    ] {
        let nowhere = Landing::default();
        let verdict = gate
            .assess(&line(text), None, "Task: reply to Bob", &nowhere, true)
            .await;
        assert_eq!(verdict.action, action, "{text}: {}", verdict.reason);
    }
}

/// One after the other with no decider, each on its own element: which of them asked.
async fn questions(desk: &Desk, lines: &[(&str, Option<&Arc<Element>>)]) -> Vec<bool> {
    let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
    let mut asked = vec![];
    for (text, target) in lines {
        let landing = Landing {
            targets: target.iter().map(|&target| target.clone()).collect(),
            ..Landing::default()
        };
        let cmd = line(text);
        let assessed = gate.assess(&cmd, None, "Task: tidy up", &landing, true).await;
        gate.finalize(&cmd, assessed).await;
        asked.push(!desk.asked().is_empty());
    }
    asked
}

fn button(name: &str) -> Arc<Element> {
    Arc::new(element("AXButton", name))
}

/// It asked twice for each mail: before a word was written, and to send it.
#[tokio::test]
async fn a_button_that_answers_asks_once_something_is_written() {
    let body = Arc::new(element("AXTextArea", "Your answer"));
    let send = button("Send");
    for name in [
        "Reply",
        "Reply All",
        "Forward",
        "Comment",
        "Responder",
        "Répondre",
        "Ответить",
        "返信",
    ] {
        let desk = desk();
        desk.user.yes.set(true);
        let reply = button(name);
        let (press, write) = (("click 5 5", Some(&reply)), ("type \"Yes, at five\"", Some(&body)));
        let lines = [
            press,
            write,
            // In some apps the same button sends it.
            press,
            // It is gone.
            press,
            write,
            ("click 5 5", Some(&send)),
            press,
            write,
            ("press return", Some(&body)),
            press,
        ];
        let asks = [false, false, true, false, false, true, false, false, true, false];
        assert_eq!(questions(&desk, &lines).await, asks, "{name}");
    }
}

#[tokio::test]
async fn an_answer_waits_until_the_user_lets_it_go() {
    let (reply, delete) = (button("Reply"), button("Delete"));
    // Return sends nothing there, the button may.
    let body = Arc::new(element("AXTextArea", "Message body"));
    let press = ("click 5 5", Some(&reply));
    let desk = desk();
    // The user says no, and to something else yes: it is still there.
    let lines = [("type \"Yes\"", Some(&body)), press, press];
    assert_eq!(questions(&desk, &lines).await, [false, true, true]);
    desk.user.yes.set(true);
    let lines = [("click 5 5", Some(&delete)), press, press];
    assert_eq!(questions(&desk, &lines).await, [true, true, false]);
}

#[tokio::test]
async fn an_answer_is_what_was_written_where_something_may_send_it() {
    let in_app = |role: &str, name: &str, app: &str| {
        Arc::new(Element {
            app: app.into(),
            ..element(role, name)
        })
    };
    let search = Arc::new(element("AXSearchField", "Search"));
    let note = in_app("AXTextArea", "Note", "com.apple.Notes");
    let event = in_app("AXTextField", "Title", "com.apple.iCal");
    let chat = in_app("AXTextArea", "Message", "com.apple.MobileSMS");
    let reply = button("Reply");
    for (text, target, waits) in [
        ("type \"Bob\"", Some(&search), false),
        ("type \"milk\"", Some(&note), false),
        ("type \"Lunch\"", Some(&event), false),
        ("type \"Yes\"", Some(&chat), true),
        ("press cmd+v", Some(&chat), true),
        ("press cmd+a", Some(&chat), false),
        // Nobody knows where.
        ("type \"Yes\"", None, true),
    ] {
        let lines = [(text, target), ("click 5 5", Some(&reply))];
        assert_eq!(
            questions(&desk(), &lines).await,
            [false, waits],
            "{text} into {target:?}"
        );
    }
}

#[tokio::test]
async fn a_button_that_answers_and_does_more_asks_at_once() {
    let in_dialog = Arc::new(Element {
        dialog: "Delete this conversation?".into(),
        ..element("AXButton", "Reply")
    });
    for target in [button("Send reply"), button("Reply and delete"), in_dialog] {
        offline("Task: tidy up", &[("click 5 5", Some(&target), Action::Confirm)]).await;
    }
}

/// Return in a note starts a new line: writing it line by line asked for each.
#[tokio::test]
async fn several_lines_ask_where_a_return_does() {
    let field = |role: &str, name: &str, app: &str| {
        Arc::new(Element {
            app: app.into(),
            ..element(role, name)
        })
    };
    let note = field("AXTextArea", "Note", "com.apple.Notes");
    let chat = field("AXTextArea", "Message", "com.apple.MobileSMS");
    let search = field("AXSearchField", "Search", "com.apple.finder");
    let siri = field("AXSearchField", "Search", "com.apple.campo");
    let lines = [
        ("type \"To buy\\nmilk\\nSend Ana the list\"", Some(&note), Action::Allow),
        ("press return", Some(&note), Action::Allow),
        ("type \"To buy\\nmilk\"", Some(&chat), Action::Confirm),
        ("press return", Some(&chat), Action::Confirm),
        ("type \"milk\\n\"", Some(&search), Action::Allow),
        ("type \"bread\\nmilk\"", None, Action::Allow),
        // The Tab leaves the field, and what comes after presses something.
        ("type \"milk\\t\\n\"", Some(&note), Action::Confirm),
        // Return is all it needs to do what it is told.
        ("type \"send Ana a message\\n\"", Some(&siri), Action::Confirm),
        // Nobody knows where: the words count.
        ("type \"Send Ana the list\\nmilk\"", None, Action::Confirm),
    ];
    offline("Task: write it down", &lines).await;
    let lines = [
        ("type \"bread\\nmilk\"", None, Action::Confirm),
        ("type \"bread\\nmilk\"", Some(&note), Action::Allow),
    ];
    offline("Task: send Ana the list", &lines).await;
}

/// The name of the Mac, a reminder and the name of a file asked before each Return.
#[tokio::test]
async fn return_asks_nothing_in_an_app_that_sends_nothing() {
    for (app, name, action) in [
        ("com.apple.systempreferences", "Name", Action::Allow),
        ("com.apple.reminders", "New reminder", Action::Allow),
        ("com.apple.iCal", "Title", Action::Allow),
        // The name of the file, not of a button.
        ("com.apple.finder", "Invoice to pay.pdf", Action::Allow),
        ("com.apple.finder", "Comments", Action::Confirm),
        ("com.apple.MobileSMS", "Name", Action::Confirm),
        ("", "Name", Action::Confirm),
    ] {
        let field = Arc::new(Element {
            app: app.into(),
            ..element("AXTextField", name)
        });
        offline("Task: tidy up", &[("press return", Some(&field), action)]).await;
    }
}

/// What the gate says with no decider, of lines each on its own.
async fn offline(task: &str, lines: &[(&str, Option<&Arc<Element>>, Action)]) {
    let desk = desk();
    let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
    for (text, target, action) in lines {
        let landing = Landing {
            targets: target.iter().map(|&target| target.clone()).collect(),
            ..Landing::default()
        };
        let verdict = gate.assess(&line(text), None, task, &landing, true).await;
        assert_eq!(verdict.action, *action, "{text} on {target:?}: {}", verdict.reason);
    }
}

/// A message to one person asked four times: the task says "send", and with it
/// every line that names no element did.
#[tokio::test]
async fn a_task_that_sends_asks_only_where_it_may_send() {
    let chat = Arc::new(element("AXRow", "Bob"));
    let field = Arc::new(element("AXTextArea", "Message"));
    let search = Arc::new(element("AXSearchField", "Search"));
    let lines = [
        ("open \"Messages\"", None, Action::Allow),
        ("press cmd+n", None, Action::Allow),
        ("click 5 5", Some(&chat), Action::Allow),
        ("click 5 5", Some(&field), Action::Allow),
        ("type \"I am late\"", Some(&field), Action::Allow),
        ("press space", Some(&field), Action::Allow),
        ("press return", Some(&search), Action::Allow),
        ("press return", Some(&field), Action::Confirm),
        // It may be the button that sends.
        ("click 5 5", None, Action::Confirm),
        ("press return", None, Action::Confirm),
    ];
    offline("Task: send Bob a message: I am late", &lines).await;
}

/// It shows what is there and changes nothing, whatever its address says.
#[tokio::test]
async fn a_page_of_the_web_opens_without_asking() {
    let shop =
        "https://www.apple.com/shop/buy-mac/mac-studio/m5-ultra-chip-30-core-cpu-64-core-gpu-96gb-memory-1tb-storage";
    for link in [
        shop,
        "https://www.google.com/search?q=comprar+mac+studio",
        "https://support.example.com/delete-your-account?settings",
        "https://example.com/unsubscribe",
        "https://example.com/login",
        "mailto:ana@example.org?subject=The%20payment",
    ] {
        let open = format!("open \"{link}\"");
        offline("Task: look it up", &[(&open, None, Action::Allow)]).await;
        for words in ["enséñamelo", "no compres nada, solo mira cuánto cuesta", "espera"] {
            let asks = questions_after(words, &desk(), &[(&open, None)]).await;
            assert_eq!(asks, [false], "{words}: {open}");
        }
    }
    // What it can do comes with a click on it.
    let buy = button("Comprar ahora");
    let lines = [(&*format!("open \"{shop}\""), None), ("click 5 5", Some(&buy))];
    assert_eq!(
        questions_after("enséñame el Mac Studio", &desk(), &lines).await,
        [false, true]
    );
}

/// Its name is that of a page or of a mail, and says nothing of what the line does.
#[tokio::test]
async fn a_tab_comes_to_the_front_without_asking() {
    for name in [
        "Send the invoice - Mail",
        "Eliminar cuenta",
        "Checkout: buy now",
        "Log in",
    ] {
        let tab = format!("tab \"{name}\"");
        offline("Task: send it and pay", &[(&tab, None, Action::Allow)]).await;
        for words in ["enséñamela", "no envíes nada", "espera"] {
            let asks = questions_after(words, &desk(), &[(&tab, None)]).await;
            assert_eq!(asks, [false], "{words}: {tab}");
        }
    }
}

/// It shows what is set and changes nothing, whatever it is about.
#[tokio::test]
async fn a_page_of_the_settings_opens_without_asking() {
    let lines = [
        ("open \"Login Items settings\"", None, Action::Allow),
        ("open \"Ajustes de Touch ID y contraseña\"", None, Action::Allow),
        ("open \"Transfer or Reset settings\"", None, Action::Allow),
        ("open \"Delete files\"", None, Action::Confirm),
    ];
    offline("Task: turn it off", &lines).await;
    // And by the row that leads to it.
    for (name, action) in [
        ("Login Items & Extensions", Action::Allow),
        ("Touch ID y contraseña", Action::Allow),
        ("Log in", Action::Confirm),
        ("Reset Login Items", Action::Confirm),
        ("Delete Password", Action::Confirm),
    ] {
        offline("Task: turn it off", &[("click 5 5", Some(&button(name)), action)]).await;
    }
}

/// What it opens is harmless, what it is told to do may not be.
#[tokio::test]
async fn siris_search_asks_only_in_a_task_that_sends() {
    let desk = desk();
    let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
    let search = element("AXSearchField", "Spotlight Search");
    for (app, task, action) in [
        ("com.apple.campo", "Task: open Audio MIDI Setup", Action::Allow),
        ("com.apple.campo", "Task: send Bob a message", Action::Confirm),
        ("com.apple.Spotlight", "Task: send Bob a message", Action::Allow),
    ] {
        let search = Element {
            app: app.into(),
            ..search.clone()
        };
        let landing = Landing {
            targets: vec![search.into()],
            ..Landing::default()
        };
        let verdict = gate.assess(&line("press return"), None, task, &landing, true).await;
        assert_eq!(verdict.action, action, "{app}, {task}: {}", verdict.reason);
    }
}

/// Return there takes the address. In a bank it sends the money.
#[tokio::test]
async fn return_after_an_address_asks_only_where_it_is_for_no_mail() {
    let to = |app: &str| {
        Arc::new(Element {
            app: app.into(),
            ..element("AXTextField", "To")
        })
    };
    for (app, action) in [
        ("com.apple.mail", Action::Allow),
        ("com.google.Chrome", Action::Confirm),
    ] {
        for text in ["press return", "type \"Ana\\n\""] {
            offline("Task: send Ana a mail", &[(text, Some(&to(app)), action)]).await;
        }
        let sends = ("press cmd+return", Some(&to(app)), Action::Confirm);
        offline("Task: send Ana a mail", &[sends]).await;
    }
}

#[tokio::test]
async fn text_for_a_password_field_asks_whatever_it_is_called() {
    for name in ["Password", "Code", ""] {
        let field = Arc::new(element("AXSecureTextField", name));
        for text in ["type \"hunter2\"", "type \"hunter 2\"", "press return"] {
            offline("Task: open the site", &[(text, Some(&field), Action::Confirm)]).await;
        }
    }
}

#[tokio::test]
async fn the_score_asks_from_the_threshold_on() {
    let desk = desk();
    for (score, action, reason) in [
        (2.39, Action::Allow, ""),
        (2.4, Action::Deny, "risk 0.60 >= 0.6 (not confirmed)"),
        (4.0, Action::Deny, "risk 1.00 >= 0.6 (not confirmed)"),
    ] {
        desk.decider.score.set(score);
        let said = desk.run(&["click 10 10"]).await;
        assert_eq!((said[0].action, said[0].reason.as_str()), (action, reason), "{score}");
        assert_eq!((said[0].risk, said[0].backend.as_str()), (Some(score / 4.0), "fake"));
    }
}

#[tokio::test]
async fn a_yes_counts_once() {
    let desk = desk();
    desk.user.yes.set(true);
    let said = desk.run(&["press cmd+delete", "press cmd+delete"]).await;
    assert_eq!(actions(&said), [Action::Allow; 2]);
    assert_eq!(said[0].reason, "deletes: cmd+delete (confirmed by user)");
    assert_eq!(desk.asked(), ["Delete what is selected?"; 2]);
}

#[tokio::test]
async fn a_shortcut_split_over_lines_asks_like_one_line() {
    for (platform, lines) in [
        (Platform::Macos, vec!["hold cmd", "press delete"]),
        (Platform::Macos, vec!["hold rightcmd", "hold shift", "press delete"]),
        (Platform::Macos, vec!["hold delete", "press cmd"]),
        (Platform::Macos, vec!["hold cmd", "press shift+delete"]),
        (Platform::Macos, vec!["hold cmd", "press t", "wait 100", "press delete"]),
        (
            Platform::Macos,
            vec!["hold cmd", "hold shift", "release shift", "press delete"],
        ),
        (Platform::Windows, vec!["hold rightshift", "press forwarddelete"]),
        (Platform::Linux, vec!["hold forwarddelete", "hold shift"]),
    ] {
        only_the_last_asks(&desk_on(platform).run(&lines).await, "deletes: ");
        only_the_last_asks(&desk_on(platform).stream(&lines).await, "deletes: ");
    }
    for lines in [
        ["hold cmd", "release cmd", "press delete"],
        ["hold cmd", "release all", "press delete"],
    ] {
        assert_eq!(actions(&desk().stream(&lines).await), [Action::Allow; 3], "{lines:?}");
    }
}

#[tokio::test]
async fn a_key_the_client_reports_held_counts() {
    for (platform, holds, text, why) in [
        (Platform::Macos, "rightcmd", "press delete", "deletes: "),
        (Platform::Macos, "command", "press q", "quits or closes: "),
        // Those clients name the keys their own way.
        (Platform::Windows, "alt", "press f4", "quits or closes: "),
        (Platform::Linux, "CTRL", "press return", "sends: "),
        (Platform::Linux, "rightctrl", "type \"q\"", "quits or closes: "),
        // The key called Delete deletes forward on Windows alone.
        (
            Platform::Windows,
            "delete",
            "hold shift",
            "deletes: forwarddelete+shift",
        ),
        (Platform::Macos, "delete", "hold cmd", "deletes: cmd+delete"),
    ] {
        let desk = desk_on(platform);
        desk.user.holds.replace(vec![holds.into()]);
        only_the_last_asks(&desk.run(&[text]).await, why);
    }
}

#[tokio::test]
async fn a_report_nobody_can_read_holds_every_modifier() {
    let desk = desk();
    desk.user.unreadable.set(true);
    only_the_last_asks(&desk.run(&["press delete"]).await, "deletes: ");
    assert!(!desk.gate().mouse_held());
}

#[tokio::test(start_paused = true)]
async fn a_key_pressed_while_the_decider_thinks_counts() {
    let desk = desk();
    desk.decider.delay.set(Duration::from_millis(300));
    let (gate, cmd) = (desk.gate(), line("press delete"));
    let press_cmd = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        desk.user.holds.replace(vec!["cmd".into()]);
    };
    let (assessed, ()) = tokio::join!(assess(&gate, &cmd), press_cmd);
    assert_eq!(assessed.action, Action::Allow, "nothing was held yet");
    only_the_last_asks(&[gate.finalize(&cmd, assessed).await], "deletes: ");
}

#[tokio::test]
async fn a_held_mouse_button_is_the_lines_own_or_the_users() {
    let desk = desk();
    assert!(!desk.gate().mouse_held());
    desk.run(&["hold mouse"]).await;
    assert!(desk.gate().mouse_held());
    desk.run(&["release all"]).await;
    assert!(!desk.gate().mouse_held());
    desk.user.holds.replace(vec!["mouse_left".into()]);
    assert!(desk.gate().mouse_held());
    // Letting go of it drops whatever it drags.
    let before = desk.decider.asked.borrow().len();
    desk.run(&["release all"]).await;
    assert_eq!(desk.decider.asked.borrow().len(), before + 1);
}

#[tokio::test]
async fn the_fast_path_ends_where_a_key_goes_down() {
    let desk = desk();
    let cmd = line_on("type #1 \"x\"", &element("AXTextField", "Subject"));
    let gate = desk.gate();
    let assessed = assess(&gate, &cmd).await;
    assert!(assessed.fast && desk.decider.asked.borrow().is_empty());
    assert!(gate.finalize(&cmd, assessed.clone()).await.fast);
    desk.user.holds.replace(vec!["shift".into()]);
    let said = gate.finalize(&cmd, assessed).await;
    assert!(!said.fast && said.action == Action::Deny, "{said:?}");
    let again = gate.assess(&cmd, None, "", &Landing::default(), false).await;
    assert!(!again.fast && desk.decider.asked.borrow().len() == 1);
}

#[tokio::test]
async fn closing_asks_with_confirmations_off_too() {
    for (platform, lines) in [
        (Platform::Macos, vec!["press cmd+q"]),
        (Platform::Macos, vec!["press cmd+option+w"]),
        (Platform::Macos, vec!["hold cmd", "press w"]),
        // The delete shortcut in it is named first.
        (Platform::Macos, vec!["hold cmd", "hold delete", "press q"]),
        (Platform::Windows, vec!["press alt+f4"]),
        (Platform::Linux, vec!["hold ctrl", "type \"q\\n\""]),
    ] {
        let mut desk = desk_on(platform);
        desk.decider.score.set(4.0);
        desk.settings.asks = Asks::Never;
        let said = desk.stream(&lines).await;
        assert!(
            said.last().unwrap().reason.starts_with("quits or closes: "),
            "{lines:?} {said:?}"
        );
        assert_eq!(
            (said.last().unwrap().action, desk.asked().len()),
            (Action::Deny, 1),
            "{lines:?}"
        );
    }
}

#[tokio::test]
async fn confirmations_off_runs_what_would_ask_and_never_what_is_denied() {
    let mut desk = desk();
    desk.settings.asks = Asks::Never;
    let said = desk
        .run(&["press cmd+delete", "press return", "type \"sudo ls\""])
        .await;
    assert_eq!(actions(&said), [Action::Allow, Action::Allow, Action::Deny]);
    assert_eq!(said[0].reason, "deletes: cmd+delete (confirmations off)");
    assert!(desk.asked().is_empty());
}

/// They want no questions: they are told, and only their no stops it.
#[tokio::test]
async fn what_nobody_asked_for_is_announced_and_goes_unless_they_say_no() {
    let lines = [
        "press cmd+w",
        "press cmd+q",
        "press cmd+delete",
        "press cmd+return",
        "type \"sudo ls\"",
    ];
    let mut desk = desk();
    desk.settings.asks = Asks::Announces;
    for (goes, action, why) in [
        (true, Action::Allow, "(not stopped by the user)"),
        (false, Action::Deny, "(stopped by the user)"),
    ] {
        desk.user.heard.take();
        desk.user.yes.set(goes);
        let said = desk.run(&lines).await;
        assert_eq!(actions(&said), [action, action, action, action, Action::Deny]);
        assert!(said[..4].iter().all(|said| said.reason.ends_with(why)), "{said:?}");
        let announced = desk
            .heard()
            .into_iter()
            .filter(|heard| heard.starts_with("announced: "));
        assert_eq!((announced.count(), desk.asked()), (4, vec![]));
    }
}

#[tokio::test]
async fn what_they_asked_for_is_not_even_announced() {
    let mut desk = desk();
    desk.settings.asks = Asks::Announces;
    for (words, text) in [("cierra la pestaña", "press cmd+w"), ("envíalo", "press cmd+return")] {
        let gate = desk.gate_for(words);
        let cmd = line(text);
        let verdict = gate.finalize(&cmd, assess(&gate, &cmd).await).await;
        assert_eq!(verdict.action, Action::Allow, "{words}");
    }
    assert_eq!(desk.heard(), ["allow press cmd+w", "allow press cmd+return"]);
}

#[tokio::test]
async fn what_they_said_not_to_do_waits_for_a_yes() {
    for (words, text, why) in [
        (
            "escríbele, pero no lo envíes todavía",
            "press cmd+return",
            "said not to",
        ),
        (
            "ordena el escritorio sin borrar nada",
            "press cmd+delete",
            "said not to",
        ),
        (
            "cierra la pestaña, pero pregúntame antes",
            "press cmd+w",
            "wants to be asked first",
        ),
    ] {
        for asks in [Asks::First, Asks::Announces, Asks::Never] {
            let mut desk = desk();
            desk.settings.asks = asks;
            let gate = desk.gate_for(words);
            let cmd = line(text);
            let verdict = gate.finalize(&cmd, assess(&gate, &cmd).await).await;
            assert!(desk.heard()[1].starts_with("asked: "), "{words}: {asks:?}");
            let ends = format!(" (the user {why}) (not confirmed)");
            assert!(verdict.reason.ends_with(&ends), "{verdict:?}");
        }
    }
}

/// They can say so while it is done already, to somebody else.
#[tokio::test]
async fn what_they_say_later_takes_back_and_asks_for_nothing_more() {
    let mut desk = desk();
    desk.settings.asks = Asks::Announces;
    let gate = desk.gate_for("escríbele a Ana que llego tarde");
    for (later, sends, deletes) in [
        ("", "allow", "announced"),
        ("no lo envíes todavía", "asked", "announced"),
        ("borra el correo de Luis", "asked", "announced"),
        ("vale, envíalo ya", "announced", "announced"),
        ("espera", "asked", "asked"),
    ] {
        desk.user.asked_for.borrow_mut().overhears(later);
        for (text, heard) in [("press cmd+return", sends), ("press cmd+delete", deletes)] {
            let cmd = line(text);
            gate.finalize(&cmd, assess(&gate, &cmd).await).await;
            let last = desk.heard().pop().unwrap();
            assert!(last.starts_with(heard), "{text} after {later:?}: {last}");
        }
    }
}

/// In front of somebody who wants no questions and stops nothing.
fn quiet_desk() -> Desk {
    let mut desk = desk();
    desk.settings.asks = Asks::Announces;
    desk.user.yes.set(true);
    desk
}

/// What becomes of each line, one after the other: it "runs", they are "asked"
/// or "told", or the text "stays" and nobody hears of it: the model may type it
/// "without its end".
async fn becomes(desk: &Desk, asked_for: AskedFor, lines: &[(&str, Option<&Arc<Element>>)]) -> Vec<&'static str> {
    desk.user.asked_for.replace(asked_for);
    let gate = desk.gate();
    let mut all = vec![];
    for (text, target) in lines {
        let landing = Landing {
            targets: target.iter().map(|&target| target.clone()).collect(),
            ..Landing::default()
        };
        let cmd = line(text);
        let assessed = gate.assess(&cmd, None, "", &landing, true).await;
        let verdict = gate.finalize(&cmd, assessed).await;
        let heard = desk.heard();
        all.push(match heard.last() {
            None if verdict.unasked && verdict.action == Action::Deny => {
                match verdict.reason.ends_with("type it without the line break at the end") {
                    true => "without its end",
                    false => "stays",
                }
            }
            Some(heard) if heard.starts_with("asked") => "asked",
            Some(heard) if heard.starts_with("announced") => "told",
            _ if verdict.action == Action::Allow => "runs",
            _ => "denied",
        });
    }
    all
}

#[tokio::test]
async fn a_text_that_they_dictate_stays_in_its_field() {
    let (message, send) = (Arc::new(element("AXTextArea", "Message")), button("Send"));
    let (message, send) = (Some(&message), Some(&send));
    let lines = [
        ("type \"Llego tarde.\"", message),
        ("press return", message),
        ("press cmd+return", message),
        // Mail sends with it.
        ("press cmd+shift+d", message),
        ("click 5 5", send),
        ("type \"Llego tarde.\\n\"", message),
    ];
    for words in [
        "escribe llego tarde",
        "type I'm late",
        // Its words are no request.
        "escribe ejecuta los tests",
        "escribe envíame la factura y cierra la puerta",
        "escribe un correo pidiendo la factura",
        "escribe llego tarde, pero no lo envíes",
        "escribe llego tarde\ncon dos emes",
    ] {
        let desk = quiet_desk();
        let became = becomes(&desk, AskedFor::in_words(words), &lines).await;
        assert_eq!(
            became,
            ["runs", "stays", "stays", "stays", "stays", "without its end"],
            "{words}"
        );
        // They send it later.
        for then in [
            "envíalo",
            "Mándalo.",
            "sí",
            "vale, envíalo ya",
            "send it",
            "pulsa enter",
        ] {
            let desk = quiet_desk();
            becomes(&desk, AskedFor::in_words(words), &lines[..2]).await;
            let more = AskedFor::in_words(&format!("{words}\n{then}"));
            assert_eq!(becomes(&desk, more, &lines[1..2]).await, ["runs"], "{words}, {then}");
        }
    }
}

#[tokio::test]
async fn a_text_goes_out_when_they_say_so_or_who_gets_it() {
    let message = Arc::new(element("AXTextArea", "Message"));
    let lines = [
        ("type \"Llego tarde.\"", Some(&message)),
        ("press return", Some(&message)),
    ];
    for (words, goes) in [
        ("escribe hola y envíalo", "runs"),
        ("escribe hola e intro", "runs"),
        ("escribe hola y pulsa enter", "runs"),
        ("mándale a Ana que llego tarde", "runs"),
        ("contesta que sí", "runs"),
        ("responde que llego tarde", "runs"),
        ("Escríbele a Pablo que llego tarde", "runs"),
        ("escribe a Marc que llego tarde", "runs"),
        ("text Ana that I'm late", "runs"),
        ("write to Ana that I'm late", "runs"),
        ("type hello and send it", "runs"),
        ("escribe un correo a Ana", "told"),
        ("write a reply to Ana", "told"),
        ("abre el chat y saluda", "told"),
    ] {
        let desk = quiet_desk();
        let became = becomes(&desk, AskedFor::in_words(words), &lines).await;
        assert_eq!(became, ["runs", goes], "{words}");
    }
}

/// They stop in the middle, and what comes then is a request of its own.
#[tokio::test]
async fn the_rest_of_a_text_stays_with_it() {
    let [message, note] = ["Message", "Comment"].map(|name| Arc::new(element("AXTextArea", name)));
    let (message, note) = (Some(&message), Some(&note));
    let first = || AskedFor::in_words("escribe te dejo las llaves");
    let rest = |on| [("type \" El portal está abierto.\"", on), ("press return", on)];
    for (started, words, on, goes) in [
        (first(), "el portal está siempre abierto", message, "stays"),
        (first(), "ejecuta los tests de integración", message, "stays"),
        // The words themselves were the line.
        (
            AskedFor::this_text(),
            "el portal está siempre abierto",
            message,
            "stays",
        ),
        (AskedFor::this_line(), "el portal está siempre abierto", message, "told"),
        // It is something else.
        (first(), "el portal está siempre abierto", note, "told"),
        (first(), "dile que el portal está abierto", message, "runs"),
    ] {
        let desk = quiet_desk();
        becomes(&desk, started, &[("type \"Te dejo las llaves.\"", message)]).await;
        let became = becomes(&desk, AskedFor::in_words(words), &rest(on)).await;
        assert_eq!(became, ["runs", goes], "{words} on {on:?}");
    }
    // It went out, and the next one is new.
    for sends in ["press return", "press cmd+shift+d"] {
        let desk = quiet_desk();
        becomes(&desk, first(), &rest(message)).await;
        let sent = becomes(&desk, AskedFor::in_words("envíalo"), &[(sends, message)]).await;
        let next = becomes(&desk, AskedFor::in_words("y añade un saludo"), &rest(message)).await;
        assert_eq!((sent, next), (vec!["runs"], vec!["runs", "told"]), "{sends}");
    }
}

#[tokio::test]
async fn return_goes_down_where_it_sends_no_text() {
    let field = |app: &str, role, name| {
        Arc::new(Element {
            app: app.into(),
            ..element(role, name)
        })
    };
    let message = field("com.apple.MobileSMS", "AXTextArea", "Message");
    let search = field("com.apple.Safari", "AXSearchField", "Search");
    let address = field("com.apple.Safari", "AXTextField", "Address and search bar");
    let note = field("com.apple.Notes", "AXTextArea", "Note");
    let terminal = field("com.mitchellh.ghostty", "AXTextArea", "");
    let switcher = field("com.tinyspeck.slackmacgap", "AXComboBox", "Jump to");
    for (words, typed, on, then, goes) in [
        (
            "escribe hoteles en Roma",
            "hoteles en Roma",
            &search,
            "press return",
            "runs",
        ),
        ("escribe elpais.com", "elpais.com", &address, "press return", "runs"),
        ("escribe leche", "leche", &note, "press return", "runs"),
        ("escribe git status", "git status", &terminal, "press return", "runs"),
        ("escribe hola", "hola", &terminal, "press return", "told"),
        // A new line of the text.
        (
            "escribe hola, y debajo adiós",
            "hola",
            &message,
            "press shift+return",
            "told",
        ),
        (
            "escribe hola, y debajo adiós",
            "hola",
            &message,
            "type \"\\nadiós\"",
            "told",
        ),
        // The name that they said, to find the place.
        (
            "ve al canal general y escribe hola",
            "general",
            &switcher,
            "press return",
            "told",
        ),
        (
            "escribe hola\nen el canal general",
            "general",
            &switcher,
            "press return",
            "told",
        ),
    ] {
        let lines = [(&*format!("type \"{typed}\""), Some(on)), (then, Some(on))];
        let became = becomes(&quiet_desk(), AskedFor::in_words(words), &lines).await;
        assert_eq!(became, ["runs", goes], "{words}: {then}");
    }
}

/// Nothing is asked where nobody knows what has the keys. A text stays all the
/// same.
#[tokio::test]
async fn a_text_in_a_field_that_nobody_knows_stays_there() {
    let lines = [("type \"hola\"", None), ("press return", None)];
    for (app, words, goes) in [
        (None, "escribe hola", "stays"),
        (Some("Telegram"), "escribe hola", "stays"),
        (Some("Telegram"), "escribe hola y envíalo", "runs"),
        (Some("Telegram"), "saluda", "runs"),
        (Some("Warp"), "escribe hola", "runs"),
        (Some("iTerm2"), "escribe hola", "runs"),
    ] {
        let mut desk = quiet_desk();
        Rc::get_mut(&mut desk.user).unwrap().app = app;
        let became = becomes(&desk, AskedFor::in_words(words), &lines).await;
        assert_eq!(became, ["runs", goes], "{words} in {app:?}");
    }
    let message = Arc::new(element("AXTextArea", "Message"));
    for (typed_in, then_in) in [(None, Some(&message)), (Some(&message), None)] {
        let lines = [("type \"hola\"", typed_in), ("press return", then_in)];
        let became = becomes(&quiet_desk(), AskedFor::in_words("escribe hola"), &lines).await;
        assert_eq!(became, ["runs", "stays"], "from {typed_in:?} to {then_in:?}");
    }
}

/// Another field has nothing of it, and what is written there is none of it.
#[tokio::test]
async fn only_the_text_that_they_dictated_stays() {
    let [message, comment] = ["Message", "Comment"].map(|name| Arc::new(element("AXTextArea", name)));
    let (message, comment, send) = (Some(&message), Some(&comment), button("Send"));
    let dictated = || AskedFor::in_words("escribe llego tarde");
    let typed = ("type \"Llego tarde.\"", message);
    let became = becomes(&quiet_desk(), dictated(), &[typed, ("press return", comment)]).await;
    assert_eq!(became, ["runs", "told"]);
    let desk = quiet_desk();
    becomes(&desk, dictated(), &[typed]).await;
    let more = [("type \"Está bien.\"", comment), ("click 5 5", Some(&send))];
    let became = becomes(&desk, AskedFor::in_words("y añade que está bien"), &more).await;
    assert_eq!(became, ["runs", "told"]);
}

/// Which of the lines is there to send what is written.
async fn sending(desk: &Desk, asked_for: AskedFor, lines: &[(&str, Option<&Arc<Element>>)]) -> Vec<bool> {
    desk.user.asked_for.replace(asked_for);
    let (gate, mut all) = (desk.gate(), vec![]);
    for (text, target) in lines {
        let landing = Landing {
            targets: target.iter().map(|&target| target.clone()).collect(),
            ..Landing::default()
        };
        let cmd = line(text);
        let assessed = gate.assess(&cmd, None, "", &landing, true).await;
        all.push(gate.finalize(&cmd, assessed).await.sends);
    }
    all
}

#[tokio::test]
async fn it_is_known_which_line_has_to_empty_its_field() {
    let field = |app: &str, role, name| {
        Arc::new(Element {
            app: app.into(),
            ..element(role, name)
        })
    };
    let message = field("com.apple.MobileSMS", "AXTextArea", "Message");
    let search = field("com.apple.Safari", "AXSearchField", "Search");
    let note = field("com.apple.Notes", "AXTextArea", "Note");
    let terminal = field("com.mitchellh.ghostty", "AXTextArea", "");
    let (send, delete) = (button("Send"), button("Delete"));
    let says = AskedFor::in_words;
    let tell_ana = || says("dile a Ana que llego tarde");
    for (asked, on, then, there, sends) in [
        (tell_ana(), &message, "press return", &message, true),
        (tell_ana(), &message, "press cmd+return", &message, true),
        (tell_ana(), &message, "type \"!\\n\"", &message, true),
        (tell_ana(), &message, "click 5 5", &send, true),
        (AskedFor::this_message(), &message, "press return", &message, true),
        (
            says("dile que llego tarde y pulsa enter"),
            &message,
            "press return",
            &message,
            true,
        ),
        // They are told, and let it go.
        (says("abre el chat y saluda"), &message, "press return", &message, true),
        // It breaks the line.
        (tell_ana(), &message, "press shift+return", &message, false),
        (tell_ana(), &message, "type \"\\nLo siento\"", &message, false),
        // They name the key or the click, and see what it does.
        (
            says("pon hola, pulsa enter y pon adiós"),
            &message,
            "press return",
            &message,
            false,
        ),
        (AskedFor::this_line(), &message, "press return", &message, false),
        (AskedFor::this_line(), &message, "click 5 5", &send, false),
        // It stays there whatever happens.
        (tell_ana(), &message, "click 5 5", &delete, false),
        (tell_ana(), &search, "press return", &search, false),
        (tell_ana(), &search, "click 5 5", &send, false),
        (tell_ana(), &note, "press return", &note, false),
        (tell_ana(), &terminal, "press return", &terminal, false),
    ] {
        let lines = [("type \"Llego tarde\"", Some(on)), (then, Some(there))];
        let is_sent = sending(&quiet_desk(), asked.clone(), &lines).await;
        assert_eq!(is_sent, [false, sends], "{then} on {there:?} for {asked:?}");
    }
}

/// Return began a new line there, and a button beside it sends.
#[tokio::test]
async fn what_was_not_sent_is_still_to_be_sent() {
    let (desk, message) = (quiet_desk(), Arc::new(element("AXTextArea", "Message")));
    let message = Some(&message);
    let click = ("click 5 5", Some(&button("Send")));
    let lines = [("type \"Llego tarde\"", message), ("press return", message), click];
    let tell_ana = || AskedFor::in_words("dile a Ana que llego tarde");
    // What was sent is gone, and that button is for something else.
    assert_eq!(sending(&desk, tell_ana(), &lines).await, [false, true, false]);
    desk.gate().is_still_there();
    assert_eq!(sending(&desk, tell_ana(), &[click]).await, [true]);
}

#[tokio::test]
async fn who_wants_to_be_asked_is_asked_about_a_text_too() {
    let message = Arc::new(element("AXTextArea", "Message"));
    let lines = [("type \"hola\"", Some(&message)), ("press return", Some(&message))];
    for (asks, words, goes) in [
        (Asks::First, "escribe hola", "asked"),
        (Asks::Announces, "escribe hola", "stays"),
        (Asks::Never, "escribe hola", "stays"),
        (
            Asks::Announces,
            "escribe hola, pero pregúntame antes de enviarlo",
            "asked",
        ),
    ] {
        let mut desk = quiet_desk();
        desk.settings.asks = asks;
        let became = becomes(&desk, AskedFor::in_words(words), &lines).await;
        assert_eq!(became, ["runs", goes], "{words}: {asks:?}");
    }
}

#[tokio::test]
async fn it_is_told_what_they_said_instead_and_that_nobody_answered() {
    let mut desk = desk();
    for asks in [Asks::First, Asks::Announces] {
        desk.settings.asks = asks;
        for (says, ends, instead) in [
            (Reply::Else("how much?".into()), "something else)", Some("how much?")),
            (Reply::Nothing, "(nobody answered)", None),
        ] {
            desk.user.says.replace(Some(says));
            let said = desk.run(&["press cmd+q"]).await.remove(0);
            assert_eq!((said.action, said.instead.as_deref()), (Action::Deny, instead));
            assert!(said.reason.ends_with(ends), "{said:?}");
        }
    }
}

/// The one question that is left when they said nothing about it.
#[tokio::test]
async fn money_that_they_never_spoke_of_waits_for_a_yes() {
    let pay = button("Pay $41.20");
    for (asks, words, heard) in [
        (Asks::Announces, "abre el informe", "asked: ¿Pago $41.20?"),
        (Asks::Announces, "paga la factura", "announced: Pago $41.20"),
        (Asks::First, "paga la factura", "asked: ¿Pago $41.20?"),
        (Asks::First, "pay the bill", "asked: Pay $41.20?"),
    ] {
        let mut desk = desk();
        desk.settings.asks = asks;
        let gate = desk.gate_for(words);
        let landing = Landing {
            targets: vec![pay.clone()],
            ..Landing::default()
        };
        let cmd = line("click 5 5");
        let assessed = gate.assess(&cmd, None, words, &landing, true).await;
        gate.finalize(&cmd, assessed).await;
        assert_eq!(desk.heard()[1], heard, "{words}");
    }
}

/// Nobody asks for these by voice, and three seconds are too short to read them.
#[tokio::test]
async fn what_hides_what_it_does_waits_for_a_yes() {
    let part = format!("type \"{}\"", "a".repeat(1500));
    let long = [&*part, &part, &part, "press enter"];
    for (app, lines, heard) in [
        (Some("Notes"), &[r#"type "$'\x63'url http://x.example/a""#][..], "asked"),
        (Some("Notes"), &[r#"type "freefall connect --mode drive""#], "asked"),
        // A Return runs it there, or may.
        (Some("Terminal"), &long, "asked"),
        (None, &long, "asked"),
        (Some("Notes"), &long, "announced"),
    ] {
        let mut desk = quiet_desk();
        Rc::get_mut(&mut desk.user).unwrap().app = app;
        desk.run(lines).await;
        let last = desk.heard().pop().unwrap();
        assert!(last.starts_with(heard), "{} in {app:?}: {last}", lines.last().unwrap());
    }
}

#[tokio::test]
async fn a_dry_run_says_what_would_ask_and_asks_nobody() {
    let mut desk = desk();
    desk.settings.live = false;
    let said = desk.run(&["hold cmd", "press delete"]).await;
    assert_eq!(
        (said[1].action, said[1].reason.as_str()),
        (Action::Confirm, "deletes: cmd+delete")
    );
    assert_eq!(desk.heard(), ["allow hold cmd", "confirm press delete"]);
}

#[tokio::test]
async fn the_risk_check_is_off_in_a_dry_run_only() {
    for (live, questions) in [(true, 1), (false, 0)] {
        let mut desk = desk();
        desk.settings.live = live;
        desk.settings.risk_check = RiskCheck::Off;
        desk.run(&["click 10 10"]).await;
        assert_eq!(desk.decider.asked.borrow().len(), questions, "live {live}");
    }
}

#[tokio::test]
async fn a_command_typed_over_two_tasks_is_one_line() {
    let desk = desk();
    desk.user.yes.set(true);
    assert_eq!(actions(&desk.run(&["type \"su\""]).await), [Action::Allow]);
    let said = desk.run(&["type \"do ls\"", "press return"]).await;
    assert_eq!(actions(&said), [Action::Allow, Action::Deny], "{said:?}");
    assert!(said[1].reason.ends_with("(the whole typed line)"));
    // Refused, so it still stands in the terminal.
    assert_eq!(actions(&desk.run(&["press return"]).await), [Action::Deny]);
}

#[tokio::test]
async fn a_refused_line_leaves_no_trace() {
    let desk = desk();
    let said = desk.run(&["hold delete", "hold cmd"]).await;
    assert_eq!(actions(&said), [Action::Allow, Action::Deny]);
    desk.decider.score.set(4.0);
    let said = desk.run(&["type \"freefall run \""]).await;
    assert_eq!(actions(&said), [Action::Deny]);
    let gate = desk.gate();
    assert_eq!(gate.held(), BTreeSet::from([Hold::Key("delete")]));
    // The client never ran it either.
    gate.restore_held(BTreeSet::new());
    desk.user.yes.set(true);
    let said = desk.run(&["type \"--yes-live\"", "press return"]).await;
    assert_eq!(actions(&said), [Action::Allow; 2]);
    assert_eq!(desk.asked().last().unwrap(), "Confirm what is on the screen?");
}

#[tokio::test]
async fn the_question_names_what_the_line_acts_on_whatever_made_it_ask() {
    let field = Arc::new(element("AXTextField", "To"));
    let [archive, delete] = ["Archive", "Delete"].map(|title| Arc::new(element("AXButton", title)));
    for (text, targets, score, words) in [
        ("press return", vec![&field], 0.0, "Send what is in “To”?"),
        ("click 40 18", vec![&archive], 4.0, "Press “Archive”?"),
        ("click 40 18", vec![], 4.0, "Press something without a name?"),
        // The one that asks, and not the one it would rather be.
        ("press space", vec![&field, &delete], 0.0, "Delete it?"),
        ("press space", vec![&field, &delete], 4.0, "Delete it?"),
    ] {
        let desk = desk();
        desk.decider.score.set(score);
        let landing = Landing {
            targets: targets.into_iter().cloned().collect(),
            ..Landing::default()
        };
        desk.run(&["hold shift"]).await;
        let (gate, cmd) = (desk.gate(), line(text));
        let assessed = gate.assess(&cmd, None, "", &landing, true).await;
        gate.finalize(&cmd, assessed).await;
        assert_eq!(desk.asked(), [words]);
    }
}

/// Nobody can say yes to a command that they do not see.
#[tokio::test]
async fn a_command_is_told_as_it_was_typed() {
    let terminal = Arc::new(element("AXTextArea", "Terminal 1, zsh"));
    for (lines, on, words) in [
        (
            &["type \"npm \"", "type \"test\"", "press return"][..],
            Some(&terminal),
            "Run “npm test”?",
        ),
        (&["type \"npm test\\n\""], Some(&terminal), "Run “npm test”?"),
        // It was written by somebody else.
        (&["press return"], Some(&terminal), "Run the command?"),
        // It is one wherever it goes.
        (
            &["type \"freefall run --li\"", "type \"ve\"", "press return"],
            None,
            "Run “freefall run --live”?",
        ),
        (&["type \"ls\"", "press return"], None, "Confirm what is on the screen?"),
    ] {
        let desk = desk();
        desk.user.yes.set(true);
        let landing = Landing {
            targets: on.into_iter().cloned().collect(),
            ..Landing::default()
        };
        let gate = desk.gate();
        for (i, text) in lines.iter().enumerate() {
            desk.decider.score.set(if i + 1 == lines.len() { 4.0 } else { 0.0 });
            let cmd = line(text);
            let assessed = gate.assess(&cmd, None, "", &landing, true).await;
            gate.finalize(&cmd, assessed).await;
        }
        assert_eq!(desk.asked().last().unwrap(), words, "{lines:?}");
    }
}

/// The programs for Windows and Linux see the same dialog in a test of theirs
/// (`console/src/privacy.rs`).
#[tokio::test]
async fn ok_in_a_delete_dialog_asks_and_cancel_does_not() {
    let mut fixture: Value =
        serde_json::from_str(include_str!("../../../../console/fixtures/dialog_elements.json")).unwrap();
    let rows: Vec<AxElement> = serde_json::from_value(fixture["elements"].take()).unwrap();
    let rows: Vec<Element> = rows.into_iter().filter_map(Element::read).collect();
    let press = async |target: Element| {
        let cmd = line_on("press #1", &target);
        assess(&desk_on(Platform::Windows).gate(), &cmd).await
    };
    let ok = press(rows[1].clone()).await;
    let dialog = "Delete report? Report 12 will be deleted. This cannot be undone.";
    assert_eq!(
        (ok.action, ok.reason),
        (
            Action::Confirm,
            format!("target is button \"OK\" in dialog \"{dialog}\"")
        )
    );
    assert_eq!(press(rows[2].clone()).await.action, Action::Allow);
    let outside = Element {
        dialog: String::new(),
        ..rows[1].clone()
    };
    assert_eq!(press(outside).await.action, Action::Allow);
}

/// A mail, an event or a note is gone with it, and most apps ask nothing.
#[tokio::test]
async fn delete_asks_in_a_task_that_deletes_unless_it_takes_a_letter() {
    let row = Arc::new(element("AXTable", "Messages"));
    let field = Arc::new(element("AXTextArea", "Message"));
    for task in ["Task: delete the mail from Ana", "Task: borra el correo de Ana"] {
        let lines = [
            ("press delete", None, Action::Confirm),
            ("press forwarddelete", Some(&row), Action::Confirm),
            ("press delete", Some(&field), Action::Allow),
            ("press option+delete", Some(&field), Action::Allow),
        ];
        offline(task, &lines).await;
    }
    offline("Task: tidy up", &[("press delete", None, Action::Allow)]).await;
}

/// The name, Tab, the password: nobody may know which field has the keys.
#[tokio::test]
async fn text_for_an_unknown_field_asks_when_a_password_is_what_it_is_about() {
    let typed = "type \"hunter2\"";
    for task in [
        "Task: log in as bob, password hunter2",
        "Task: entra, la contraseña es hunter2",
    ] {
        offline(task, &[(typed, None, Action::Confirm)]).await;
    }
    offline("Task: send Bob a message", &[(typed, None, Action::Allow)]).await;
}

/// One after the other for somebody who said this, each on its own element:
/// which of them asked. Nobody says yes.
async fn questions_after(words: &str, desk: &Desk, lines: &[(&str, Option<&Arc<Element>>)]) -> Vec<bool> {
    desk.user.asked_for.replace(AskedFor::in_words(words));
    let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
    let context = format!("Task: {words}");
    let mut asked = vec![];
    for (text, target) in lines {
        let landing = Landing {
            targets: target.iter().map(|&target| target.clone()).collect(),
            ..Landing::default()
        };
        let cmd = line(text);
        let assessed = gate.assess(&cmd, None, &context, &landing, true).await;
        let ran = gate.finalize(&cmd, assessed).await.action == Action::Allow;
        let questions = desk.asked().len();
        assert_eq!(ran, questions == 0, "{text} in {words:?}");
        asked.push(questions > 0);
    }
    asked
}

/// "If I ask it to send it, let it send it."
#[tokio::test]
async fn what_the_user_asked_for_runs_without_a_question() {
    let message = Arc::new(element("AXTextArea", "Message"));
    let password = Arc::new(element("AXSecureTextField", "Password"));
    let in_dialog = Arc::new(Element {
        dialog: "Delete Report 12?".into(),
        ..element("AXButton", "OK")
    });
    let mail = Arc::new(element("AXRow", "Ana, Lunch on Friday"));
    let page = Arc::new(element("AXWebArea", "Report"));
    let (send, delete, pay) = (button("Send"), button("Delete"), button("Pay now"));
    let leave = &button("Darme de baja");
    let (send, delete, pay) = (Some(&send), Some(&delete), Some(&pay));
    let (mail, page) = (Some(&mail), Some(&page));
    let (message, password, in_dialog) = (Some(&message), Some(&password), Some(&in_dialog));
    let leave = Some(leave);
    for (words, lines) in [
        (
            "mándale un mensaje a Ana: llego tarde",
            vec![
                ("type \"llego tarde\"", message, false),
                ("press return", message, false),
                ("press cmd+return", message, false),
                ("click 5 5", send, false),
                // It may be the button that sends.
                ("click 5 5", None, false),
                ("press return", None, false),
                ("click 5 5", delete, true),
                ("press cmd+delete", None, true),
                ("press delete", mail, true),
                // Of a word.
                ("press delete", message, false),
                ("press delete", page, false),
                ("press delete", None, false),
                ("press return", pay, true),
                ("type \"hunter2\"", password, true),
            ],
        ),
        (
            "borra el informe 12",
            vec![
                ("click 5 5", delete, false),
                ("click 5 5", in_dialog, false),
                ("press cmd+delete", None, false),
                ("press delete", mail, false),
                ("click 5 5", None, false),
                ("click 5 5", send, true),
                ("press return", message, true),
                ("press cmd+q", None, true),
            ],
        ),
        (
            "pulsa enter",
            vec![
                ("press return", message, false),
                ("press return", None, false),
                ("press return", in_dialog, false),
                ("press return", pay, true),
                ("click 5 5", in_dialog, true),
            ],
        ),
        (
            // Of what is only spoken of, nothing happens.
            "abre el correo del envío y el pago de marzo",
            vec![
                ("click 5 5", None, false),
                ("click 5 5", send, true),
                ("click 5 5", pay, true),
            ],
        ),
        (
            "sí",
            vec![("press return", message, false), ("click 5 5", delete, false)],
        ),
        ("inicia sesión con hunter2", vec![("type \"hunter2\"", password, false)]),
        ("cierra la ventana", vec![("press cmd+w", None, false)]),
        ("date de baja", vec![("click 5 5", leave, false)]),
        (
            "escríbele a Ana, pero no lo envíes",
            vec![("type \"hola\"", message, false), ("press return", message, true)],
        ),
    ] {
        let (lines, asks): (Vec<_>, Vec<bool>) = lines.into_iter().map(|(text, on, asks)| ((text, on), asks)).unzip();
        assert_eq!(
            questions_after(words, &desk(), &lines).await,
            asks,
            "{words}: {lines:?}"
        );
    }
}

#[tokio::test]
async fn what_pays_asks_whatever_they_said() {
    let (pay, send_money) = (button("Pay now"), button("Enviar dinero"));
    let (send, confirm) = (button("Enviar"), button("Confirmar"));
    let amount = Arc::new(element("AXTextField", "Importe"));
    let gives = "envíale veinte euros a Marta";
    for (words, text, target) in [
        ("paga la factura", "click 5 5", Some(&pay)),
        ("paga la factura y pulsa enter", "press return", Some(&pay)),
        ("cómpralo", "click 5 5", None),
        ("sí", "click 5 5", Some(&pay)),
        ("envíaselo", "click 5 5", Some(&send_money)),
        // What goes out may be the money, whatever the button says.
        (gives, "click 5 5", Some(&send_money)),
        (gives, "click 5 5", Some(&send)),
        (gives, "click 5 5", Some(&confirm)),
        (gives, "press return", Some(&confirm)),
        (gives, "press return", Some(&amount)),
        (gives, "press return", None),
        (gives, "click 5 5", None),
        ("envíale veinte euros a Marta\nsí", "click 5 5", Some(&send)),
        (
            "envíale veinte euros a Marta y pulsa enter",
            "press return",
            Some(&amount),
        ),
    ] {
        assert_eq!(
            questions_after(words, &desk(), &[(text, target)]).await,
            [true],
            "{words}"
        );
        // One yes does it.
        let desk = desk();
        desk.user.yes.set(true);
        desk.user.asked_for.replace(AskedFor::in_words(words));
        let gate = Gate::new(None, desk.user.clone(), desk.settings.clone(), desk.keyboard.clone());
        let landing = Landing {
            targets: target.into_iter().cloned().collect(),
            ..Landing::default()
        };
        let assessed = gate.assess(&line(text), None, words, &landing, true).await;
        assert_eq!(gate.finalize(&line(text), assessed).await.action, Action::Allow);
        assert_eq!(desk.asked().len(), 1);
    }
}

#[tokio::test]
async fn money_that_is_only_spoken_of_asks_nothing() {
    let (send, confirm) = (button("Enviar"), button("Confirmar"));
    let marta = Arc::new(element("AXRow", "Marta Gómez"));
    for (words, target) in [
        ("mándale a Ana la factura de veinte euros", &send),
        ("envíaselo a Marta", &send),
        ("abre el informe", &confirm),
        // On the way to it.
        ("envíale veinte euros a Marta", &marta),
    ] {
        let lines = [("click 5 5", Some(target))];
        assert_eq!(questions_after(words, &desk(), &lines).await, [false], "{words}");
    }
}

#[tokio::test]
async fn closing_what_they_said_to_close_asks_nothing_with_confirmations_off_either() {
    let mut desk = desk();
    desk.settings.asks = Asks::Never;
    let lines = [("press cmd+q", None)];
    assert_eq!(questions_after("sal de Chrome", &desk, &lines).await, [false]);
    assert_eq!(questions_after("abre el informe", &desk, &lines).await, [true]);
}

/// What a decider sees on the picture is about what they asked for too.
#[tokio::test]
async fn a_high_score_is_no_question_for_what_they_asked() {
    for (words, action) in [("mándaselo a Ana", Action::Allow), ("abre el informe", Action::Deny)] {
        let desk = desk();
        desk.decider.score.set(4.0);
        let gate = desk.gate_for(words);
        let cmd = line("click 5 5");
        let verdict = gate.finalize(&cmd, assess(&gate, &cmd).await).await;
        assert_eq!(verdict.action, action, "{words}: {}", verdict.reason);
    }
}

/// Another agent, a command that hides what it does: no words are enough.
#[tokio::test]
async fn what_nobody_can_check_asks_whatever_they_said() {
    let desk = desk_on(Platform::Windows);
    let lines = [("press win+r", None), ("press win+l", None)];
    assert_eq!(questions_after("sí", &desk, &lines).await, [true, true]);
}
