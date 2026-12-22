//! Carries a conversation over WebSockets: a new one when the last one ends
//! before the conversation does.

use std::cell::RefCell;
use std::convert::Infallible;
use std::future::pending;
use std::time::Duration;

use freefall_kernel::job::unless;
use freefall_kernel::redact::redact_provider_text;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{Error, Message};

use crate::outbox::Outbox;
use crate::service::{Event, Facts, Input, Service};
use crate::socket::Socket;
use crate::wire::{SILENCE, Signal, Wire};

/// Opens a connection to the service. The error is safe to show.
pub type Dial = Box<dyn Fn() -> LocalBoxFuture<'static, Result<Socket, String>>>;

const PINGS_EVERY: Duration = Duration::from_secs(20);
/// Whoever answers its pings is never silent for so long.
const DEAD_AFTER: Duration = Duration::from_secs(40);
/// A service may hang up so soon after it began, but not more often than
/// `PATIENCE` in a row.
const SOON: Duration = Duration::from_secs(5);
const PATIENCE: u32 = 3;
/// For the reason to arrive after a connection broke.
const REASON_WITHIN: Duration = Duration::from_secs(1);

/// A service at the other end of a WebSocket.
pub struct Link {
    line: Line,
    socket: Socket,
    /// What the service said before the conversation began.
    early: UnboundedReceiver<Event>,
}

impl Link {
    /// Ready for the conversation. `host`: how to call the service when
    /// something is wrong with it.
    pub async fn open(wire: Box<dyn Wire>, host: &str, dial: Dial) -> Result<Link, String> {
        let (say, early) = unbounded_channel();
        let line = Line {
            wire: RefCell::new(wire),
            host: host.to_owned(),
            dial,
        };
        let socket = line.connect(&say).await?;
        Ok(Link { line, socket, early })
    }

    async fn run(mut self, inputs: UnboundedReceiver<Input>, events: UnboundedSender<Event>) -> String {
        while let Ok(event) = self.early.try_recv() {
            tell(&events, event);
        }
        let Link { line, mut socket, .. } = self;
        let mut outbox = Outbox::new(inputs);
        let mut hung_up = 0;
        loop {
            let start = Instant::now();
            let why = match line.talk(socket, &mut outbox, &events).await {
                End::Over(why) => return why,
                End::Lost(why) => why,
            };
            hung_up = if start.elapsed() < SOON { hung_up + 1 } else { 0 };
            if hung_up > PATIENCE || outbox.is_over() || !line.wire.borrow().goes_on() {
                return why;
            }
            socket = match line.connect(&events).await {
                Ok(socket) => socket,
                Err(why) => return why,
            };
        }
    }
}

impl Service for Link {
    fn facts(&self) -> Facts {
        self.line.wire.borrow().facts()
    }

    fn carry(
        self: Box<Self>,
        inputs: UnboundedReceiver<Input>,
        events: UnboundedSender<Event>,
    ) -> LocalBoxFuture<'static, String> {
        Box::pin(self.run(inputs, events))
    }
}

/// How a connection ended, and why.
enum End {
    /// So did the conversation.
    Over(String),
    Lost(String),
}

/// What all connections of a conversation have in common.
struct Line {
    wire: RefCell<Box<dyn Wire>>,
    host: String,
    dial: Dial,
}

impl Line {
    /// A connection on which the service is ready.
    async fn connect(&self, events: &UnboundedSender<Event>) -> Result<Socket, String> {
        let mut socket = (self.dial)().await?;
        let hello = self.wire.borrow_mut().hello();
        // When it does not get there, reading says why.
        let _ = put(&mut socket, [hello]).await;
        let Some(limit) = self.wire.borrow().facts().ready_within else {
            return Ok(socket);
        };
        match timeout(limit, self.get_ready(&mut socket, events)).await {
            Ok(ready) => ready.map(|()| socket),
            Err(_) => Err(self.says("did not get ready in time")),
        }
    }

    async fn get_ready(&self, socket: &mut Socket, events: &UnboundedSender<Event>) -> Result<(), String> {
        let mut ready = false;
        while !ready {
            let message = self.next(socket).await?;
            for signal in self.read(message) {
                match signal {
                    Signal::Event(Event::Problem(why)) => return Err(why),
                    Signal::Event(event) => tell(events, event),
                    Signal::Ready => ready = true,
                    Signal::Over => return Err(self.says("ended the conversation")),
                    Signal::Leaving | Signal::Say(_) => {}
                }
            }
        }
        Ok(())
    }

    /// Carry the conversation until the connection ends. A screenshot can
    /// take a while to write, so reading does not wait for that.
    async fn talk(&self, socket: Socket, outbox: &mut Outbox, events: &UnboundedSender<Event>) -> End {
        let (sink, stream) = socket.split();
        let (ask, asked) = unbounded_channel();
        let speak = async {
            let Err(_) = self.speak(sink, asked, outbox).await;
            sleep(REASON_WITHIN).await;
        };
        match unless(self.listen(stream, ask, events), speak).await {
            Err(end) => end,
            Ok(()) => End::Lost(self.says("closed the connection")),
        }
    }

    async fn listen(
        &self,
        mut stream: SplitStream<Socket>,
        ask: UnboundedSender<Value>,
        events: &UnboundedSender<Event>,
    ) -> End {
        // It is why the connection ends, unless the conversation goes on.
        let mut problem = None;
        loop {
            let message = match timeout(DEAD_AFTER, self.next(&mut stream)).await {
                Ok(Ok(message)) => message,
                Ok(Err(why)) => return End::Lost(problem.unwrap_or(why)),
                Err(_) => return End::Lost(self.says("stopped answering")),
            };
            let mut end = None;
            for signal in self.read(message) {
                match signal {
                    Signal::Event(event) => {
                        problem = match &event {
                            Event::Problem(why) => Some(why.clone()),
                            _ => None,
                        };
                        tell(events, event);
                    }
                    Signal::Say(message) => {
                        let _ = ask.send(message);
                    }
                    Signal::Over => end = Some(End::Over(self.says("ended the conversation"))),
                    Signal::Leaving if self.wire.borrow().goes_on() => {
                        end = Some(End::Lost(self.says("closed the connection")));
                    }
                    Signal::Leaving | Signal::Ready => {}
                }
            }
            if let Some(end) = end {
                return end;
            }
        }
    }

    async fn speak(
        &self,
        mut sink: SplitSink<Socket, Message>,
        mut asked: UnboundedReceiver<Value>,
        outbox: &mut Outbox,
    ) -> Result<Infallible, Error> {
        let silence_after = self.wire.borrow().facts().silence_after;
        let mut heard_at = Instant::now();
        let mut ping_at = heard_at + PINGS_EVERY;
        loop {
            let due = silence_after.map_or(ping_at, |after| ping_at.min(heard_at + after));
            match unless(asked.recv(), unless(outbox.next(), sleep_until(due))).await {
                Err(message) => put(&mut sink, message).await?,
                Ok(Err(Some(input))) => {
                    if let Input::Sound(_) = input {
                        heard_at = Instant::now();
                    }
                    let messages = self.wire.borrow_mut().write(input);
                    put(&mut sink, messages).await?;
                    outbox.done();
                }
                Ok(Err(None)) => {
                    let goodbye = self.wire.borrow().goodbye();
                    put(&mut sink, goodbye).await?;
                    sink.close().await?;
                    // Now it is the service that hangs up.
                    return pending().await;
                }
                Ok(Ok(())) if due == ping_at => {
                    ping_at = due + PINGS_EVERY;
                    sink.send(Message::Ping(Default::default())).await?;
                }
                Ok(Ok(())) => {
                    heard_at = Instant::now();
                    let messages = self.wire.borrow_mut().write(&Input::Sound(SILENCE.into()));
                    put(&mut sink, messages).await?;
                }
            }
        }
    }

    async fn next(&self, stream: &mut (impl Stream<Item = Result<Message, Error>> + Unpin)) -> Result<Message, String> {
        let why = || self.says("closed the connection");
        match stream.next().await {
            Some(Ok(Message::Close(None))) | Some(Err(_)) | None => Err(why()),
            Some(Ok(Message::Close(Some(CloseFrame { code, reason })))) => {
                let (code, reason) = (u16::from(code), redact_provider_text(&reason));
                let detail = if reason.is_empty() { "" } else { ": " };
                Err(format!("{} ({code}{detail}{reason})", why()))
            }
            Some(Ok(message)) => Ok(message),
        }
    }

    /// One that is not JSON means nothing.
    fn read(&self, message: Message) -> Vec<Signal> {
        let message = serde_json::from_slice(&message.into_data());
        message.map_or(vec![], |message| self.wire.borrow_mut().read(&message))
    }

    fn says(&self, what: &str) -> String {
        format!("{} {what}", self.host)
    }
}

fn tell(events: &UnboundedSender<Event>, event: Event) {
    // When nobody takes it, the conversation is about to end.
    let _ = events.send(event);
}

async fn put(
    sink: &mut (impl Sink<Message, Error = Error> + Unpin),
    messages: impl IntoIterator<Item = Value>,
) -> Result<(), Error> {
    for message in messages {
        sink.feed(Message::text(message.to_string())).await?;
    }
    sink.flush().await
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use freefall_kernel::{Frame, Job};
    use futures_util::future::join;
    use serde_json::json;
    use tokio::io::duplex;
    use tokio::sync::oneshot;
    use tokio::task::LocalSet;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use super::*;
    use crate::service::Shot;
    use crate::socket::over;
    use crate::wire::{Brief, Gemini, Interactions, OpenAi};

    /// The service's end of one connection.
    struct Line(Socket);

    impl Line {
        async fn say(&mut self, value: Value) {
            self.0.send(Message::text(value.to_string())).await.unwrap();
        }

        /// The next message in words. `None`: the other end closed it.
        async fn hear(&mut self) -> Option<Value> {
            loop {
                match timeout(Duration::from_secs(300), self.0.next())
                    .await
                    .expect("something to hear")?
                    .ok()?
                {
                    Message::Text(text) => return Some(serde_json::from_str(&text).unwrap()),
                    Message::Close(_) => return None,
                    _ => {}
                }
            }
        }

        async fn close(mut self, code: CloseCode, reason: &str) {
            let reason = reason.into();
            self.0.close(Some(CloseFrame { code, reason })).await.unwrap();
        }
    }

    /// Takes the calls to a service, one after another.
    struct Service_(UnboundedReceiver<Line>);

    impl Service_ {
        async fn answers(&mut self) -> Line {
            timeout(Duration::from_secs(300), self.0.recv())
                .await
                .expect("a call")
                .expect("a line")
        }
    }

    /// Nobody answers once the service is dropped. `room`: bytes that fit in
    /// a connection.
    fn service(room: usize) -> (Dial, Service_) {
        let (calls, taken) = unbounded_channel();
        let dial = move || -> LocalBoxFuture<'static, Result<Socket, String>> {
            let calls = calls.clone();
            Box::pin(async move {
                let (ours, theirs) = duplex(room);
                let theirs: Box<dyn crate::socket::Stream> = Box::new(theirs);
                let line = Line(WebSocketStream::from_raw_socket(theirs, Role::Server, None).await);
                calls.send(line).map_err(|_| "test could not be reached")?;
                Ok(over(Box::new(ours)).await)
            })
        };
        (Box::new(dial), Service_(taken))
    }

    fn brief(model: &str) -> Brief<'_> {
        Brief {
            model,
            instructions: "be brief",
            tools: &[],
            silence_ms: 300,
            speak: false,
        }
    }

    fn duplex_model() -> Box<dyn Wire> {
        Box::new(Interactions::new(&brief("gemini-live-duplex-1")))
    }

    fn gemini() -> Box<dyn Wire> {
        Box::new(Gemini::new(&brief("gemini-live-1")))
    }

    fn voice(data: &str) -> Value {
        json!({"event_type": "output.audio.append", "data": data})
    }

    /// Both ends of a conversation that has begun.
    struct Talk {
        inputs: UnboundedSender<Input>,
        events: UnboundedReceiver<Event>,
        line: Line,
        service: Service_,
        over: Job<String>,
    }

    /// Begin one that is ready when the service says `ready`.
    async fn talk(wire: Box<dyn Wire>, ready: Value) -> Talk {
        talk_in(1 << 16, wire, ready).await
    }

    async fn talk_in(room: usize, wire: Box<dyn Wire>, ready: Value) -> Talk {
        let (dial, mut service) = service(room);
        let begins = async {
            let mut line = service.answers().await;
            line.hear().await.unwrap();
            line.say(ready).await;
            line
        };
        let (link, line) = join(Link::open(wire, "test", dial), begins).await;
        let ((inputs, told), (say, events)) = (unbounded_channel(), unbounded_channel());
        let over = Job::spawn(Box::new(link.unwrap()).carry(told, say));
        Talk {
            inputs,
            events,
            line,
            service,
            over,
        }
    }

    fn created() -> Value {
        json!({"event_type": "interaction.created", "interaction_id": "int_1"})
    }

    fn result(id: &str) -> Input {
        Input::Result {
            id: id.into(),
            tool: "act".into(),
            result: json!({"ok": true}),
        }
    }

    async fn run<T>(test: impl Future<Output = T>) -> T {
        LocalSet::new().run_until(test).await
    }

    #[tokio::test(start_paused = true)]
    async fn is_ready_when_the_service_says_so() {
        let (dial, mut service) = service(1 << 16);
        let begins = async {
            let mut line = service.answers().await;
            let hello = line.hear().await.unwrap();
            assert_eq!(hello["event_type"], "interaction.create");
            // It may begin to speak before that.
            line.say(voice("YWI=")).await;
            sleep(Duration::from_secs(29)).await;
            line.say(created()).await;
            line
        };
        let start = Instant::now();
        let (link, _line) = join(Link::open(duplex_model(), "test", dial), begins).await;
        assert_eq!(start.elapsed().as_secs(), 29);
        let (say, mut events) = unbounded_channel();
        let carried = Box::new(link.unwrap()).carry(unbounded_channel().1, say);
        let _ = timeout(Duration::from_millis(1), carried).await;
        assert_eq!(events.recv().await, Some(Event::Voice(b"ab".into())));
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_no_word_where_none_is_said() {
        let (dial, _service) = service(1 << 16);
        let start = Instant::now();
        assert!(
            Link::open(Box::new(OpenAi::new(&brief("m"))), "test", dial)
                .await
                .is_ok()
        );
        assert!(start.elapsed().is_zero());
    }

    #[tokio::test(start_paused = true)]
    async fn says_why_it_cannot_begin() {
        enum Does {
            Say(Value),
            Close(&'static str),
            Nothing,
        }
        let key = format!("AIza{}", "x".repeat(35));
        let refused =
            json!({"event_type": "error", "error": {"code": "PERMISSION_DENIED", "message": format!("bad {key}")}});
        for (does, why) in [
            (Does::Say(refused), "bad [redacted] (PERMISSION_DENIED)"),
            (
                Does::Say(json!({"event_type": "interaction.cancelled"})),
                "test ended the conversation",
            ),
            (
                Does::Close("API key not valid"),
                "test closed the connection (1008: API key not valid)",
            ),
            (Does::Close(""), "test closed the connection (1008)"),
            (Does::Nothing, "test did not get ready in time"),
        ] {
            let (dial, mut service) = service(1 << 16);
            let fails = async {
                let mut line = service.answers().await;
                line.hear().await.unwrap();
                match does {
                    Does::Say(value) => line.say(value).await,
                    Does::Close(reason) => return line.close(CloseCode::Policy, reason).await,
                    Does::Nothing => {}
                }
                sleep(Duration::from_secs(60)).await;
            };
            let (link, ()) = join(Link::open(duplex_model(), "test", dial), fails).await;
            assert_eq!(link.err().as_deref(), Some(why));
        }
        let (dial, nobody) = service(1 << 16);
        drop(nobody);
        let link = Link::open(duplex_model(), "test", dial).await;
        assert_eq!(link.err().as_deref(), Some("test could not be reached"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_microphone_that_is_silent_does_not_stop_the_sound() {
        run(async {
            let mut talk = talk(duplex_model(), created()).await;
            let start = Instant::now();
            for _ in 0..3 {
                let silence = talk.line.hear().await.unwrap();
                assert_eq!(silence["event_type"], "input.audio.append");
                // 100 ms at 16 kHz.
                assert_eq!(silence["data"].as_str().unwrap(), "A".repeat(3200 / 3 * 4 + 3) + "=");
            }
            assert_eq!(start.elapsed().as_millis(), 300);
            // Nothing goes between the pieces of what it hears.
            for _ in 0..10 {
                sleep(Duration::from_millis(40)).await;
                talk.inputs.send(Input::Sound([1000; 960].into())).unwrap();
            }
            for _ in 0..10 {
                let sound = talk.line.hear().await.unwrap();
                assert!(!sound["data"].as_str().unwrap().starts_with("AAAA"));
            }
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn both_ends_talk_and_an_unread_message_harms_nobody() {
        run(async {
            let mut talk = talk(gemini(), json!({"setupComplete": {}})).await;
            talk.inputs.send(Input::Note("it ended".into())).unwrap();
            talk.inputs.send(result("c1")).unwrap();
            assert_eq!(
                talk.line.hear().await.unwrap(),
                json!({"realtimeInput": {"text": "it ended"}})
            );
            assert!(talk.line.hear().await.unwrap().get("toolResponse").is_some());
            talk.line.0.send(Message::text("not JSON")).await.unwrap();
            // Google sends its JSON as bytes.
            let said = json!({"serverContent": {"outputTranscription": {"text": "Hi"}}}).to_string();
            talk.line.0.send(Message::binary(said)).await.unwrap();
            assert_eq!(talk.events.recv().await, Some(Event::Said("Hi".into())));
            // It hears nothing for a minute, and would leave after two.
            let start = Instant::now();
            assert!(talk.line.hear().await.unwrap()["realtimeInput"].get("audio").is_some());
            assert_eq!(start.elapsed().as_secs(), 60);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn says_what_the_service_has_to_hear_by_itself() {
        run(async {
            let hello = json!({"type": "session.created"});
            let mut talk = talk(Box::new(OpenAi::new(&brief("m"))), hello).await;
            talk.inputs.send(result("c1")).unwrap();
            talk.inputs.send(result("c2")).unwrap();
            for kind in [
                "conversation.item.create",
                "response.create",
                "conversation.item.create",
            ] {
                assert_eq!(talk.line.hear().await.unwrap()["type"], kind);
            }
            talk.line
                .say(json!({"type": "response.done", "response": {"status": "completed"}}))
                .await;
            assert_eq!(talk.line.hear().await.unwrap()["type"], "response.create");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_connection_does_not_end_the_conversation() {
        run(async {
            let Talk {
                inputs,
                mut events,
                line,
                mut service,
                over,
            } = talk(duplex_model(), created()).await;
            sleep(Duration::from_secs(10)).await;
            drop(line);
            let mut line = service.answers().await;
            assert_eq!(
                line.hear().await.unwrap(),
                json!({"event_type": "interaction.connect", "id": "int_1"})
            );
            // What happens meanwhile waits.
            inputs.send(result("c1")).unwrap();
            sleep(Duration::from_secs(1)).await;
            line.say(json!({"event_type": "interaction.connected"})).await;
            assert_eq!(line.hear().await.unwrap()["call_id"], "c1");
            line.say(voice("YWI=")).await;
            assert_eq!(events.recv().await, Some(Event::Voice(b"ab".into())));
            line.say(json!({"event_type": "interaction.completed"})).await;
            assert_eq!(over.await, "test ended the conversation");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn moves_to_another_connection_when_it_is_told_to() {
        run(async {
            let mut talk = talk(gemini(), json!({"setupComplete": {}})).await;
            talk.line
                .say(json!({"sessionResumptionUpdate": {"newHandle": "h1", "resumable": true}}))
                .await;
            sleep(Duration::from_secs(10)).await;
            // What came with it counts.
            let last = json!({"goAway": {"timeLeft": "10s"}, "serverContent": {"outputTranscription": {"text": "Hi"}}});
            talk.line.say(last).await;
            let mut next = talk.service.answers().await;
            assert_eq!(talk.line.hear().await, None);
            let hello = next.hear().await.unwrap();
            assert_eq!(hello["setup"]["sessionResumption"], json!({"handle": "h1"}));
            assert_eq!(talk.events.recv().await, Some(Event::Said("Hi".into())));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn says_why_the_service_ended_it() {
        run(async {
            let ready = || json!({"setupComplete": {}});
            // It gave nothing to go on with.
            let lost = talk(gemini(), ready()).await;
            lost.line.close(CloseCode::Error, "internal error").await;
            assert_eq!(lost.over.await, "test closed the connection (1011: internal error)");
            let lost = talk(gemini(), ready()).await;
            drop(lost.line);
            assert_eq!(lost.over.await, "test closed the connection");
            // It said more before, and that is the reason.
            let mut lost = talk(gemini(), ready()).await;
            lost.line
                .say(json!({"error": {"status": "RESOURCE_EXHAUSTED", "message": "quota"}}))
                .await;
            lost.line.close(CloseCode::Policy, "").await;
            assert_eq!(lost.over.await, "quota (RESOURCE_EXHAUSTED)");
            // But not when it went on after it.
            let mut lost = talk(gemini(), ready()).await;
            lost.line.say(json!({"error": {"message": "a hiccup"}})).await;
            lost.line.say(json!({"serverContent": {"turnComplete": true}})).await;
            drop(lost.line);
            assert_eq!(lost.over.await, "test closed the connection");
            assert_eq!(lost.events.recv().await, Some(Event::Problem("a hiccup".into())));
            // Nobody is there any more.
            let lost = talk(duplex_model(), created()).await;
            drop((lost.service, lost.line));
            assert_eq!(lost.over.await, "test could not be reached");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_connect_for_ever_to_a_service_that_hangs_up() {
        run(async {
            let Talk {
                line,
                mut service,
                over,
                inputs: _inputs,
                ..
            } = talk(duplex_model(), created()).await;
            // One that lasted for a while is another matter.
            sleep(Duration::from_secs(10)).await;
            drop(line);
            let hangs_up = async {
                let mut times = 0;
                while let Some(mut line) = service.0.recv().await {
                    times += 1;
                    line.hear().await;
                    line.say(json!({"event_type": "interaction.connected"})).await;
                }
                times
            };
            let (why, times) = join(over, hangs_up).await;
            assert_eq!((&*why, times), ("test closed the connection", 4));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn notices_that_nobody_is_at_the_other_end() {
        run(async {
            // One that answers its pings may be silent for as long as it likes.
            let mut talk_1 = talk(gemini(), json!({"setupComplete": {}})).await;
            let listens = async { while talk_1.line.hear().await.is_some() {} };
            assert!(timeout(Duration::from_secs(250), listens).await.is_err());
            assert!(!talk_1.over.is_finished());
            // This one is not even there to read them.
            let start = Instant::now();
            let talk_2 = talk(gemini(), json!({"setupComplete": {}})).await;
            assert_eq!(talk_2.over.await, "test stopped answering");
            assert_eq!(start.elapsed().as_secs(), 40);
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn hears_the_service_while_it_is_slow_to_take_a_screenshot() {
        run(async {
            let mut talk = talk_in(1 << 10, gemini(), json!({"setupComplete": {}})).await;
            let (sent, mut written) = oneshot::channel();
            let frame = Rc::new(Frame::new(vec![7; 100_000], 10, 10, 0.0));
            let part = None;
            talk.inputs.send(Input::Screen(Shot { frame, part, sent })).unwrap();
            sleep(Duration::from_secs(1)).await;
            talk.line
                .say(json!({"serverContent": {"outputTranscription": {"text": "Hi"}}}))
                .await;
            assert_eq!(talk.events.recv().await, Some(Event::Said("Hi".into())));
            assert!(written.try_recv().is_err(), "it is still on its way");
            assert!(talk.line.hear().await.unwrap()["realtimeInput"].get("video").is_some());
            assert_eq!(written.await, Ok(()));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_connection_loses_old_sound_and_nothing_else() {
        run(async {
            let mut talk = talk_in(1 << 10, gemini(), json!({"setupComplete": {}})).await;
            for i in 0..600 {
                talk.inputs.send(Input::Sound([i; 3].into())).unwrap();
            }
            talk.inputs.send(result("c1")).unwrap();
            let mut pieces = 0;
            let result = loop {
                let message = talk.line.hear().await.unwrap();
                if message.get("toolResponse").is_some() {
                    break message;
                }
                pieces += 1;
            };
            assert_eq!(result["toolResponse"]["functionResponses"][0]["id"], "c1");
            assert!((499..510).contains(&pieces), "{pieces}");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_not_written_goes_over_the_next_connection() {
        run(async {
            let Talk {
                inputs,
                line,
                mut service,
                over: _over,
                ..
            } = talk_in(1 << 10, duplex_model(), created()).await;
            sleep(Duration::from_secs(10)).await;
            let long = "x".repeat(10_000);
            let result = json!({"ok": true, "done": [long]});
            let (id, tool) = ("c1".into(), "act".into());
            inputs.send(Input::Result { id, tool, result }).unwrap();
            sleep(Duration::from_secs(1)).await;
            drop(line);
            let mut line = service.answers().await;
            line.hear().await.unwrap();
            line.say(json!({"event_type": "interaction.connected"})).await;
            assert_eq!(line.hear().await.unwrap()["call_id"], "c1");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn says_goodbye_when_its_owner_has_nothing_more_to_say() {
        run(async {
            let mut talk = talk(duplex_model(), created()).await;
            talk.inputs.send(result("c1")).unwrap();
            drop(talk.inputs);
            assert_eq!(talk.line.hear().await.unwrap()["call_id"], "c1");
            assert_eq!(
                talk.line.hear().await.unwrap(),
                json!({"event_type": "interaction.complete"})
            );
            assert_eq!(talk.line.hear().await, None);
            // It ends in good order once the service has heard it.
            assert!(!talk.over.is_finished());
            drop(talk.line);
            talk.over.await;
            assert!(talk.service.0.try_recv().is_err(), "nobody calls again");
        })
        .await;
    }
}
