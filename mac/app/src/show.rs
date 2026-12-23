//! What goes on is shown on the screen, and what the user does there is told.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_eyes::secure_fields;
use freefall_hands::Refusal;
use freefall_kernel::job::off_thread;
use freefall_protocol::brain::{DrawEvent, InkShape};
use freefall_stage::{Landing, Seen, Stage, Touch, Watch};
use freefall_system::{Desk, Rect};
use futures_util::future::LocalBoxFuture;
use futures_util::stream::FuturesUnordered;
use futures_util::{FutureExt, StreamExt};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;
use tokio::time::sleep;

use crate::session::Showing;
use crate::wait::{first_of, next_of, there};

pub struct Show {
    pub stage: Stage,
    touches: UnboundedReceiver<Touch>,
    desk: Arc<dyn Desk>,
    /// On their way to the screen.
    landings: FuturesUnordered<LocalBoxFuture<'static, Landed>>,
    following: Option<LocalBoxFuture<'static, Seen>>,
    /// What the brain has to hear.
    events: VecDeque<DrawEvent>,
}

type Done = oneshot::Sender<Result<(), Refusal>>;

struct Landed {
    landing: Landing,
    /// Whoever waits for it.
    done: Option<Done>,
}

#[derive(Debug, PartialEq)]
pub enum News {
    /// The user did this. What it changes on the screen has changed already.
    Touch(Touch),
    /// The brain has to hear it.
    Drawings(DrawEvent),
}

enum Next {
    Touch(Touch),
    Landed(Landed),
    Followed(Seen),
}

/// By the clock of the app, which a test can stop.
pub fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

impl Show {
    pub fn new(stage: Stage, touches: UnboundedReceiver<Touch>, desk: Arc<dyn Desk>) -> Show {
        Show {
            stage,
            touches,
            desk,
            landings: FuturesUnordered::new(),
            following: None,
            events: VecDeque::new(),
        }
    }

    /// What a line shows. `only`: the app that is shared when not everything
    /// is.
    pub fn draw(&mut self, Showing { line, on, done }: Showing, only: Option<String>) {
        self.land(Some(done), only, move |desk, only| {
            Landing::find(desk, &line, on.picture, on.element.as_ref(), only, secure_fields)
        });
    }

    /// Where the brain looked.
    pub fn look(&mut self, shape: InkShape, area: Rect, lasts: Duration, only: Option<String>) {
        self.land(None, only, move |desk, only| {
            Landing::of_look(desk, shape, area, lasts, only)
        });
    }

    /// What they asked for did not work.
    pub fn failed(&mut self, what: String, tried: Vec<String>) {
        self.land(None, None, move |desk, _| Landing::of_failure(desk, &what, &tried));
    }

    fn land(
        &mut self,
        done: Option<Done>,
        only: Option<String>,
        find: impl FnOnce(&dyn Desk, Option<i32>) -> Landing + Send + 'static,
    ) {
        let desk = self.desk.clone();
        let find = off_thread(move || {
            let only = only.and_then(|name| desk.app(&name));
            find(&*desk, only.map(|app| app.pid))
        });
        self.landings
            .push(find.map(|landing| Landed { landing, done }).boxed_local());
    }

    /// Every drawing goes.
    pub fn clear(&mut self) {
        self.events.extend(self.stage.clear(now()));
    }

    /// `paused`: nothing is drawn until the user wants it again.
    pub fn pause(&mut self, paused: bool) {
        self.events.extend(self.stage.pause(paused, now()));
    }

    /// Silence is an answer too: see [`Stage::in_silence`].
    pub async fn next(&mut self) -> News {
        loop {
            if let Some(event) = self.events.pop_front() {
                return News::Drawings(event);
            }
            if self.following.is_none() {
                let watch = self.stage.watch(now());
                self.following = watch.map(|watch| follow(watch, self.desk.clone()).boxed_local());
            }
            let too_late = self.stage.question_left(now()).map(sleep);
            let in_silence = self.stage.in_silence();
            let next = first_of([
                next_of(self.touches.recv()).map(Next::Touch).boxed_local(),
                there(too_late).map(move |()| Next::Touch(in_silence)).boxed_local(),
                next_of(self.landings.next()).map(Next::Landed).boxed_local(),
                there(self.following.as_mut()).map(Next::Followed).boxed_local(),
            ])
            .await;
            match next {
                Next::Touch(touch) => {
                    self.events.extend(self.stage.touched(&touch, now()));
                    return News::Touch(touch);
                }
                Next::Landed(Landed { landing, done }) => {
                    // The user stopped it meanwhile.
                    if done.as_ref().is_some_and(oneshot::Sender::is_closed) {
                        continue;
                    }
                    let drawn = self.stage.draw(landing, now());
                    if let Some(done) = done {
                        let _ = done.send(drawn.map_err(Refusal::new));
                    }
                }
                Next::Followed(seen) => {
                    self.following = None;
                    self.events.extend(self.stage.follow(seen, now()));
                }
            }
        }
    }
}

async fn follow(watch: Watch, desk: Arc<dyn Desk>) -> Seen {
    sleep(Watch::EVERY).await;
    off_thread(move || watch.look(&*desk)).await
}

#[cfg(test)]
mod tests {
    use freefall_kernel::job::unless;
    use freefall_lines::testing::line;
    use freefall_protocol::brain::{DrawBy, DrawKind};
    use freefall_system::Mapping;
    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

    use super::*;
    use crate::session::On;
    use crate::testing::{FakeMac, is_waiting, soon};

    const WINDOW: Rect = Rect::new(100.0, 50.0, 200.0, 100.0);

    struct World {
        show: Show,
        touch: UnboundedSender<Touch>,
        mac: FakeMac,
    }

    impl World {
        fn new() -> World {
            let mac = FakeMac::with_two_displays();
            mac.desk.open_window(9, 50, WINDOW);
            let (stage, _scene) = Stage::new(Default::default(), now());
            let (touch, touches) = unbounded_channel();
            World {
                show: Show::new(stage, touches, mac.desk.clone()),
                touch,
                mac,
            }
        }

        /// For whoever waits until it is there.
        fn draw(&mut self, text: &str) -> oneshot::Receiver<Result<(), Refusal>> {
            let (done, drawn) = oneshot::channel();
            let picture = Mapping {
                width: 200,
                height: 100,
                display: 1,
                area: WINDOW,
            };
            let on = On {
                picture: Some(picture),
                element: None,
            };
            let line = line(text);
            self.show.draw(Showing { line, on, done }, None);
            drawn
        }

        async fn drawn(&mut self, line: &str) -> Result<(), Refusal> {
            let drawn = self.draw(line);
            let goes_on = async {
                loop {
                    self.show.next().await;
                }
            };
            soon(async { unless(drawn, goes_on).await.unwrap_err() }).await.unwrap()
        }
    }

    fn told(kind: DrawKind, ids: &[&str], by: DrawBy) -> News {
        let ids = (!ids.is_empty()).then(|| ids.iter().map(|id| id.to_string()).collect());
        News::Drawings(DrawEvent {
            kind,
            ids,
            by: Some(by),
        })
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn whoever_draws_hears_when_it_is_there() {
        let mut world = World::new();
        assert_eq!(world.drawn("box 10 10 50 20 @a keep").await, Ok(()));
        world.show.pause(true);
        assert_eq!(soon(world.show.next()).await, told(DrawKind::Paused, &[], DrawBy::User));
        let refusal = world.drawn("box 10 10 50 20").await.unwrap_err();
        assert!(refusal.error.starts_with("draw_paused"), "{refusal:?}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nothing_is_drawn_that_nobody_waits_for() {
        let mut world = World::new();
        drop(world.draw("box 10 10 50 20 @a keep"));
        while !world.show.landings.is_empty() {
            let _ = unless(sleep(Duration::from_millis(1)), world.show.next()).await;
        }
        world.show.clear();
        assert!(is_waiting(world.show.next()).await, "there was none");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn drawings_go_with_what_they_were_drawn_on() {
        let mut world = World::new();
        world.drawn("box 10 10 50 20 @a keep").await.unwrap();
        world.mac.desk.close_window(9);
        let gone = soon(world.show.next()).await;
        assert!(
            matches!(&gone, News::Drawings(event) if event.ids == Some(vec!["a".into()])),
            "{gone:?}"
        );
        world.drawn("box 10 10 50 20 @b keep").await.unwrap();
        world.show.clear();
        assert_eq!(
            soon(world.show.next()).await,
            told(DrawKind::Cleared, &["b"], DrawBy::User)
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_question_waits_so_long_for_an_answer() {
        let mut world = World::new();
        world.show.stage.ask("Press Send", Duration::from_secs(3), now());
        let since = now();
        assert_eq!(soon(world.show.next()).await, News::Touch(Touch::No));
        assert_eq!((now() - since).as_secs(), 3);
        assert!(is_waiting(world.show.next()).await, "it is gone");
        world.show.stage.ask("Press Send", Duration::from_secs(3), now());
        world.touch.send(Touch::Yes).unwrap();
        assert_eq!(soon(world.show.next()).await, News::Touch(Touch::Yes));
        assert!(is_waiting(world.show.next()).await);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_goes_by_itself_goes_unless_they_say_no() {
        let mut world = World::new();
        let notice = |world: &mut World| {
            let lasts = Duration::from_secs(3);
            world
                .show
                .stage
                .notice("Press Send", "Say “cancel” to stop", lasts, now());
        };
        notice(&mut world);
        let since = now();
        assert_eq!(soon(world.show.next()).await, News::Touch(Touch::Yes));
        assert_eq!((now() - since).as_secs(), 3);
        notice(&mut world);
        world.touch.send(Touch::No).unwrap();
        assert_eq!(soon(world.show.next()).await, News::Touch(Touch::No));
        // They talk, perhaps to stop it.
        notice(&mut world);
        world.show.stage.hold(true, now());
        assert!(is_waiting(world.show.next()).await);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_user_turns_drawing_off() {
        let mut world = World::new();
        world.touch.send(Touch::Pause).unwrap();
        assert_eq!(soon(world.show.next()).await, News::Touch(Touch::Pause));
        assert_eq!(soon(world.show.next()).await, told(DrawKind::Paused, &[], DrawBy::User));
    }
}
