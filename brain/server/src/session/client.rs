//! The app at the other end: the lines it runs and the questions it answers.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{Keyboard, Question, Reply, stops_nothing};
use freefall_instant::Last;
use freefall_kernel::SessionClock;
use freefall_lines::Element;
use freefall_live::NOT_UNDERSTOOD;
use freefall_planner::LineId;
use freefall_protocol::brain::{
    AxResult, CommandResult, CommandResults, ConfirmReply, DrawEvent, DrawKind, Speaker, Unread,
};
use freefall_protocol::{AxPlace, AxQuery, Commands, ConfirmRequest, Label, WireCommand, ev};
use serde_json::Value;
use tokio::time::{Instant, sleep};

use super::reported::{Reported, name};
use super::waiting::Waiting;
use super::wire::Wire;

const RUNS_WITHIN: Duration = Duration::from_secs(30);
/// How long the user may think about a line. No answer is a no.
const CONFIRMS_WITHIN: Duration = Duration::from_secs(60);
/// The app counts that, and stands still while they talk. When it says nothing by
/// then it is gone.
const ANSWERS_WITHIN: Duration = Duration::from_secs(120);
const LISTS_WITHIN: Duration = Duration::from_secs(2);
/// Of one element only. A line waits for it.
pub const TELLS_WITHIN: Duration = Duration::from_millis(300);
/// How long a program in a terminal may take to read a key, and how often
/// somebody looks. It mostly takes 15 to 75 ms.
const READS_WITHIN: Duration = Duration::from_millis(700);
const LOOK: Duration = Duration::from_millis(10);

pub struct Client {
    pub wire: Rc<Wire>,
    pub reported: Reported,
    /// What the lines hold down there.
    pub keyboard: Rc<Keyboard>,
    /// For "again", "a bit more" and "close it", whoever did it.
    pub last: RefCell<Option<Last>>,
    /// When the keys are where the last line put them, at the earliest.
    pub settles: Cell<f64>,
    /// How many lines began so far. The next one has the next number.
    lines: Cell<LineId>,
    questions: Cell<u64>,
    results: Waiting<CommandResult>,
    confirms: Waiting<Reply>,
    /// The line that waits for the user goes by itself.
    announced: Cell<bool>,
    /// A line sent a text to a program in a terminal, and nobody knows yet
    /// whether it was read.
    unread: Cell<bool>,
    found: Waiting<AxResult>,
}

impl Client {
    pub fn new(wire: Rc<Wire>) -> Client {
        Client {
            wire,
            reported: Reported::default(),
            keyboard: Rc::default(),
            last: RefCell::default(),
            settles: Cell::default(),
            lines: Cell::default(),
            questions: Cell::default(),
            results: Waiting::default(),
            confirms: Waiting::default(),
            announced: Cell::default(),
            unread: Cell::default(),
            found: Waiting::default(),
        }
    }

    /// The agent did or showed something, which the next words can be about.
    pub fn did(&self, last: Last) {
        let before = self.last.take();
        self.last.replace(Some(last.after(before)));
    }

    /// Whether that is all about what stays until they close it, which has no
    /// name. It is gone, and no words are about it.
    pub fn closed(&self, event: &DrawEvent) -> bool {
        let has_no_name = event.ids.iter().flatten().next().is_none();
        let goes = match event.kind {
            DrawKind::Cleared => true,
            DrawKind::Dismissed => has_no_name,
            _ => false,
        };
        let open = self.last.borrow_mut().take_if(|last| goes && last.is_open());
        open.is_some() && has_no_name
    }

    /// Nothing acts now. The app lets go of every key when it hears so.
    pub fn rest(&self, label: Label) {
        self.keyboard.restore_held(BTreeSet::new());
        self.wire.show(label);
    }

    pub fn ran(&self, CommandResults { results }: CommandResults) {
        for result in results {
            let observed = result.observed.as_ref().and_then(|seen| seen.get("unread"));
            if observed.and_then(Value::as_bool) == Some(true) {
                self.unread.set(true);
            }
            self.results.answer(&result.cmd_id.clone(), result);
        }
    }

    pub fn confirmed(&self, ConfirmReply { confirm_id, approved }: ConfirmReply) {
        self.confirms.answer(&confirm_id, approved.into());
    }

    /// A line that waits for the user, until they have answered.
    pub fn question(&self) -> Option<Question> {
        let name = self.confirms.open()?;
        let by_itself = self.announced.get();
        Some(Question { name, by_itself })
    }

    /// Whether they said that to a line that waits for them. `seen`: the one
    /// that was there when they began.
    pub fn hears(&self, words: &str, seen: Option<&Question>) -> bool {
        let question = self.question();
        let reply = question.as_ref().and_then(|question| question.reply(words, seen));
        match question.zip(reply) {
            Some((question, reply)) => {
                self.confirms.answer(&question.name, reply);
                true
            }
            // They clicked on it, too, or only say thanks.
            None => seen.is_some() && stops_nothing(words),
        }
    }

    /// Nobody will ever know what they said with the talk keys, and that is no
    /// yes.
    pub fn misheard(&self) {
        self.hears(NOT_UNDERSTOOD, None);
        self.wire.talks(Speaker::User, false);
    }

    pub fn listed(&self, result: AxResult) {
        self.found.answer(&result.query_id.clone(), result);
    }

    pub fn begin_line(&self) -> LineId {
        self.lines.set(self.lines.get() + 1);
        self.last_line()
    }

    pub fn last_line(&self) -> LineId {
        self.lines.get()
    }

    /// Have the app run a line. It is on its way when this returns; the
    /// answer is what the app says about it, or why it did not run.
    pub fn run(&self, cmd: WireCommand) -> impl Future<Output = Result<CommandResult, String>> {
        let answer = self.results.listen(&cmd.cmd_id);
        self.wire.tell(ev::COMMANDS, &Commands { cmds: vec![cmd] });
        async move {
            match answer.within(RUNS_WITHIN).await {
                Some(result) if result.ok => Ok(result),
                Some(CommandResult { error: Some(why), .. }) if !why.is_empty() => Err(why),
                _ => Err("no acknowledgement".into()),
            }
        }
    }

    /// What the user says to a line. `by_itself`: the app says yes for them,
    /// unless they say something while it counts down.
    pub async fn confirm(&self, line: LineId, summary: String, by_itself: bool) -> Reply {
        let id = self.next_question("ask");
        let answer = self.confirms.listen(&id);
        self.announced.set(by_itself);
        self.wire.show(Label::Asking);
        let request = ConfirmRequest {
            confirm_id: id,
            cmd_id: Some(name(line)),
            summary,
            countdown_s: CONFIRMS_WITHIN.as_secs_f64(),
            by_itself: by_itself.then_some(true),
        };
        self.wire.tell(ev::CONFIRM_REQUEST, &request);
        let reply = answer.within(ANSWERS_WITHIN).await;
        self.wire.show(Label::Working);
        reply.unwrap_or(Reply::Nothing)
    }

    /// What accessibility lists now, in frame pixels. `None`: no answer.
    pub async fn elements(&self) -> Option<Vec<Element>> {
        self.list(AxQuery::default(), LISTS_WITHIN).await
    }

    /// What a click there would press, of an app that can `ax.at`.
    pub async fn under(&self, at: AxPlace) -> Option<Element> {
        let query = AxQuery {
            at: Some(at),
            ..AxQuery::default()
        };
        self.list(query, TELLS_WITHIN).await?.pop()
    }

    /// Whether `open` would bring an app by that name, of an app that can
    /// `ax.app`.
    pub async fn has_app(&self, name: &str) -> bool {
        let query = AxQuery {
            opens: Some(name.into()),
            ..AxQuery::default()
        };
        let found = self.list(query, TELLS_WITHIN).await;
        found.is_some_and(|found| !found.is_empty())
    }

    /// What has the keys once they are where the last line put them, of an app
    /// that can `ax.focus`.
    pub async fn focused(&self, clock: SessionClock, within: Duration) -> Option<Element> {
        let settles_in = self.settles.get() - clock.now();
        sleep(Duration::from_secs_f64(settles_in.max(0.0))).await;
        let query = AxQuery {
            focus: Some(true),
            ..AxQuery::default()
        };
        self.list(query, within).await?.pop()
    }

    /// Why the text that a line sent last to a program in a terminal was not
    /// read. `None`: it was, or nobody can say. It is told once.
    pub async fn unread(&self) -> Option<Unread> {
        if !self.unread.get() {
            return None;
        }
        let until = Instant::now() + READS_WITHIN;
        let unread = loop {
            let query = AxQuery {
                unread: Some(true),
                ..AxQuery::default()
            };
            let found = self.ask(query, TELLS_WITHIN).await;
            let unread = found.and_then(|found| found.unread);
            if unread != Some(Unread::Sending) || Instant::now() >= until {
                break unread;
            }
            sleep(LOOK).await;
        };
        self.unread.set(false);
        unread
    }

    async fn list(&self, query: AxQuery, limit: Duration) -> Option<Vec<Element>> {
        let found = self.ask(query, limit).await?;
        Some(found.elements.into_iter().filter_map(Element::read).collect())
    }

    async fn ask(&self, query: AxQuery, limit: Duration) -> Option<AxResult> {
        let query_id = self.next_question("ax");
        let answer = self.found.listen(&query_id);
        self.wire.tell(ev::AX_QUERY, &AxQuery { query_id, ..query });
        answer.within(limit).await
    }

    fn next_question(&self, kind: &str) -> String {
        self.questions.set(self.questions.get() + 1);
        format!("{kind}_{}", self.questions.get())
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;
    use futures_util::future::join;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::Instant;

    use super::*;
    use crate::session::testing::event;
    use freefall_kernel::connection::Message;

    fn client() -> (Client, UnboundedReceiver<Message>) {
        let (out, app) = unbounded_channel();
        let wire = Wire::new("s".into(), SessionClock::start(), out);
        (Client::new(Rc::new(wire)), app)
    }

    fn next(app: &mut UnboundedReceiver<Message>) -> (String, Value) {
        event(app.try_recv().unwrap())
    }

    fn event_of(app: &mut UnboundedReceiver<Message>, kind: &str) -> Value {
        loop {
            let (event, data) = next(app);
            if event == kind {
                return data;
            }
        }
    }

    fn line(id: LineId) -> WireCommand {
        serde_json::from_value(json!({"cmd_id": name(id), "line": "press tab"})).unwrap()
    }

    fn results(results: Value) -> CommandResults {
        serde_json::from_value(json!({ "results": results })).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_ends_with_what_the_app_says_about_it() {
        let (client, mut app) = client();
        assert_eq!(
            (client.begin_line(), client.begin_line(), client.last_line()),
            (1, 2, 2)
        );
        let done = client.run(line(2));
        let (event, data) = next(&mut app);
        assert_eq!(
            (event.as_str(), &data["cmds"][0]["line"]),
            ("computer.commands", &json!("press tab"))
        );
        client.ran(results(json!([
            {"cmd_id": name(1), "ok": false, "at": 1.0},
            {"cmd_id": name(2), "ok": true, "at": 2.0},
        ])));
        assert_eq!(done.await.unwrap().at, 2.0);
        for (answer, why) in [
            (
                json!([{"cmd_id": name(2), "ok": false, "at": 1.0, "error": "stale_target"}]),
                "stale_target",
            ),
            (
                json!([{"cmd_id": name(2), "ok": false, "at": 1.0, "error": ""}]),
                "no acknowledgement",
            ),
            (json!([]), "no acknowledgement"),
        ] {
            let done = client.run(line(2));
            client.ran(results(answer));
            assert_eq!(done.await, Err(why.into()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_yes_is_a_yes() {
        let (client, mut app) = client();
        for approved in [true, false] {
            let (answer, ()) = join(client.confirm(7, "press cmd+q".into(), false), async {
                assert_eq!(next(&mut app).1["label"], "Waiting for you");
                let (event, request) = next(&mut app);
                assert_eq!(
                    (event.as_str(), &request["summary"]),
                    ("confirm.request", &json!("press cmd+q"))
                );
                assert_eq!(
                    (&request["cmd_id"], &request["countdown_s"]),
                    (&json!(name(7)), &json!(60.0))
                );
                let confirm_id = request["confirm_id"].as_str().unwrap().into();
                client.confirmed(ConfirmReply { confirm_id, approved });
            })
            .await;
            assert_eq!(answer, approved.into());
            assert_eq!(next(&mut app).1["label"], "Working");
        }
        // Also when it goes by itself: then it is the app that says yes.
        for by_itself in [false, true] {
            let start = Instant::now();
            assert_eq!(client.confirm(8, "press cmd+q".into(), by_itself).await, Reply::Nothing);
            assert_eq!(start.elapsed(), ANSWERS_WITHIN);
            let asked = event_of(&mut app, "confirm.request");
            assert_eq!(asked.get("by_itself"), by_itself.then_some(&json!(true)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_yes_that_is_said_is_for_one_question() {
        let (client, _app) = client();
        assert_eq!(client.question(), None);
        assert!(!client.hears("yes", None), "nothing waits");
        let (answer, first) = join(client.confirm(7, "press cmd+q".into(), false), async {
            let question = client.question();
            assert!(client.hears("yes", question.as_ref()));
            assert_eq!(client.question(), None);
            question
        })
        .await;
        assert_eq!(answer, Reply::Yes);
        for (by_itself, goes_on, other) in [
            (false, true, None),
            (true, false, Some(Reply::Else("save it first".into()))),
        ] {
            let (answer, ()) = join(client.confirm(8, "press cmd+q".into(), by_itself), async {
                assert!(
                    client
                        .question()
                        .is_some_and(|question| question.by_itself == by_itself)
                );
                // They began before it was there.
                assert!(!client.hears("yes", None));
                assert!(!client.hears("thanks", None));
                for words in ["yes", "go on", "thanks"] {
                    assert!(client.hears(words, first.as_ref()), "{words}: it was to the first one");
                }
                assert_eq!(client.hears("save it first", first.as_ref()), other.is_some());
                assert_eq!(client.question().is_some(), goes_on);
            })
            .await;
            assert_eq!(answer, other.unwrap_or(Reply::Nothing));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn asks_accessibility_and_does_not_wait_for_long() {
        let (client, mut app) = client();
        let (found, ()) = join(client.elements(), async {
            let (event, query) = next(&mut app);
            assert_eq!(event, "ax.query");
            let button = json!({"role": "AXButton", "x": 1, "y": 2, "w": 3, "h": 4});
            let result = json!({"query_id": query["query_id"], "elements": [button]});
            client.listed(serde_json::from_value(result).unwrap());
        })
        .await;
        assert_eq!(found.unwrap()[0].role, "AXButton");
        assert_eq!(client.elements().await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_sent_is_followed_until_it_was_read() {
        const SENDING: Option<Unread> = Some(Unread::Sending);
        let (queued, compacting) = (Some(Unread::Queued), Some(Unread::Compacting));
        for (answers, unread) in [
            (&[SENDING, SENDING, None][..], None),
            (&[SENDING, queued], queued),
            (&[compacting], compacting),
            // It takes its time, so somebody has to look.
            (&[SENDING; 71], SENDING),
        ] {
            let (client, mut app) = client();
            assert_eq!(client.unread().now_or_never(), Some(None), "no line said so");
            client.ran(results(
                json!([{"cmd_id": name(1), "ok": true, "at": 1.0, "observed": {"unread": true}}]),
            ));
            // Whoever asked was interrupted.
            assert_eq!(client.unread().now_or_never(), None);
            app.try_recv().unwrap();
            let answers = async {
                for unread in answers {
                    let query = event(app.recv().await.unwrap()).1;
                    assert_eq!(query["unread"], true);
                    client.listed(AxResult {
                        query_id: query["query_id"].as_str().unwrap().into(),
                        unread: *unread,
                        ..AxResult::default()
                    });
                }
                std::future::pending().await
            };
            let told = tokio::select! {
                told = client.unread() => told,
                () = answers => unreachable!(),
            };
            assert_eq!(told, unread);
            assert_eq!(client.unread().now_or_never(), Some(None), "it is told once");
        }
    }

    #[tokio::test]
    async fn an_answer_that_comes_too_late_is_nobodys() {
        let (client, _app) = client();
        assert!(client.run(line(1)).now_or_never().is_none());
        client.ran(results(json!([{"cmd_id": name(1), "ok": true, "at": 1.0}])));
        assert!(client.run(line(2)).now_or_never().is_none());
    }
}
