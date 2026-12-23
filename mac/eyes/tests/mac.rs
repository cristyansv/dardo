//! The eyes on this Mac. They look at a window of their own and at nothing
//! else, and say how long things take.
//!
//! `FREEFALL_MAC=1 cargo test --release -p freefall-eyes --test mac`
//!
//! It needs the permissions of the app, for the terminal that runs it. With
//! `FREEFALL_PICTURES` set to a folder, a picture of the window stays there.

#[cfg(target_os = "macos")]
mod window;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|arg| arg == window::ARGUMENT) {
        window::show();
    } else {
        freefall_system::testing::on_this_mac("it opens a window and records it", eyes::try_all);
    }
}

#[cfg(target_os = "macos")]
mod eyes {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use freefall_eyes::{
        Eyes, Hold, Options, Scope, Seen, Shot, Sight, Table, focus, search, secure_fields, table, watch,
    };
    use freefall_picture::Picture;
    use freefall_protocol::brain::AxElement;
    use freefall_system::{Desk, Handle, Mac, Mapping, OwnWindows, Point, Rect};

    use crate::window::{SECRET, Window, uptime};

    /// More than anything here takes on any Mac.
    const LONG: Duration = Duration::from_secs(8);
    /// Of 255. What is black is still a little bright in a JPEG.
    const BLACK: u8 = 24;
    const BRIGHT: u8 = 200;

    struct World {
        window: Window,
        desk: Arc<dyn Desk>,
        app: Handle,
        eyes: Eyes,
        /// The hands are at work, as far as the eyes know.
        acts: Arc<AtomicBool>,
        since: Instant,
        /// With the moment when it came.
        seen: Receiver<(Instant, Seen)>,
    }

    pub fn try_all() {
        let window = Window::open();
        let desk: Arc<dyn Desk> = Arc::new(Mac);
        let start = Instant::now();
        while !desk.windows().iter().any(|shown| shown.pid == window.pid()) {
            assert!(start.elapsed() < LONG, "the window does not show");
            thread::sleep(Duration::from_millis(10));
        }
        let mut world = World::look_at(window, desk.clone());
        world.it_says_whose_windows_it_shows();
        world.the_password_is_black_and_so_is_everything_around_the_window();
        world.the_table_lists_what_can_be_used();
        world.a_window_that_is_still_comes_once_a_second();
        world.a_change_comes_soon();
        world.a_window_that_never_rests_comes_four_times_a_second();
        world.while_the_hands_act_every_picture_comes();
        world.the_picture_follows_the_window();
        world.an_app_that_does_not_answer_holds_the_pictures_while_somebody_types_a_password();
        let window = world.nothing_comes_once_it_is_closed();
        World::look_at(window, desk).it_ends_with_the_app();
        println!("all of it works");
    }

    impl World {
        fn look_at(window: Window, desk: Arc<dyn Desk>) -> World {
            let since = Instant::now();
            let sight = Sight::App(window.pid().to_string());
            let acts = Arc::new(AtomicBool::new(false));
            let hands = acts.clone();
            let acted = Box::new(move || hands.load(Ordering::Relaxed).then(Instant::now));
            let own = OwnWindows::default();
            let (eyes, mut coming) = watch(sight, Options::default(), desk.clone(), own, acted);
            let (told, seen) = channel();
            thread::spawn(move || {
                while let Some(seen) = coming.blocking_recv() {
                    let _ = told.send((Instant::now(), seen));
                }
            });
            World {
                app: desk.elements(window.pid()),
                window,
                desk,
                eyes,
                acts,
                since,
                seen,
            }
        }

        fn next(&self) -> (Instant, Seen) {
            let (when, seen) = self.seen.recv_timeout(LONG).expect("something is seen");
            if let Seen::Lost { why, .. } = &seen {
                panic!("{why}");
            }
            (when, seen)
        }

        /// The next picture for which that holds, and when it came.
        fn shot(&self, is_it: impl Fn(&Shot) -> bool) -> (Instant, Shot) {
            let start = Instant::now();
            while start.elapsed() < LONG {
                if let (when, Seen::Shot(shot)) = self.next()
                    && is_it(&shot)
                {
                    return (when, shot);
                }
            }
            panic!("no such picture came")
        }

        /// All that comes in that time.
        fn during(&self, time: Duration) -> Vec<Shot> {
            let end = Instant::now() + time;
            let mut shots = Vec::new();
            while let Ok((_, seen)) = self.seen.recv_timeout(end.saturating_duration_since(Instant::now())) {
                if let Seen::Shot(shot) = seen {
                    shots.push(shot);
                }
            }
            shots
        }

        /// What came in ten seconds, and how much of a core it took.
        fn cost(&self) -> (Vec<Shot>, f64) {
            let before = cpu();
            let shots = self.during(Duration::from_secs(10));
            (shots, (cpu() - before) * 10.0)
        }

        /// The same while something in the window moves all the time.
        fn cost_of_moving(&mut self) -> (Vec<Shot>, f64) {
            self.window.move_inside(true);
            self.during(Duration::from_secs(1));
            let cost = self.cost();
            self.window.move_inside(false);
            cost
        }

        /// A place in the window with nothing on it.
        fn empty(&self) -> Point {
            Point::new(self.window.area.x + 280.0, self.window.field.center().y)
        }

        fn table(&self, picture: Mapping) -> Table {
            table(&*self.desk, self.window.pid(), picture)
        }

        fn it_says_whose_windows_it_shows(&self) {
            let (_, Seen::Bound(app, process)) = self.next() else {
                panic!("that comes first")
            };
            assert_eq!((app.pid, process.pid), (self.window.pid(), self.window.pid()));
            assert_eq!(self.desk.process(process.pid), Some(process));
            let (when, shot) = self.shot(|_| true);
            println!("from the start to the first picture: {:.0?}", when - self.since);
            assert_eq!(shot.windows, Some(1));
            assert!(holds(shot.mapping.area, self.window.area), "all of the window is in it");
            assert!(shot.changed.is_some());
        }

        fn the_password_is_black_and_so_is_everything_around_the_window(&self) {
            // It is found while the first pictures leave.
            let Window {
                area, field, password, ..
            } = self.window;
            let (_, shot) = self.shot(|shot| light(shot, password.center()) < BLACK);
            if let Some(folder) = std::env::var_os("FREEFALL_PICTURES") {
                std::fs::write(Path::new(&folder).join("window.jpg"), &shot.jpeg).unwrap();
            }
            for share in (0..20).map(|step| (f64::from(step) + 0.5) / 20.0) {
                let on = |of: Rect, y| light(&shot, Point::new(of.x + of.w * share, y));
                for y in [password.y + 3.0, password.center().y, password.bottom() - 3.0] {
                    assert!(on(password, y) < BLACK, "a part of the password shows");
                }
                for y in [area.y - 5.0, area.bottom() + 5.0] {
                    assert!(on(area, y) < BLACK, "something beside the window shows");
                }
            }
            assert!(light(&shot, self.empty()) > BRIGHT, "the window shows");
            let after_the_name = Point::new(field.right() - 12.0, field.center().y);
            assert!(light(&shot, after_the_name) > BRIGHT, "a field with no secret shows");
            assert!(light(&shot, self.window.light.center()) > BRIGHT);
        }

        fn the_table_lists_what_can_be_used(&self) {
            let (_, shot) = self.shot(|_| true);
            let listed = self.table(shot.mapping);
            let is_named = |info: &AxElement, name: &str| {
                [&info.title, &info.label]
                    .iter()
                    .any(|has| has.as_deref() == Some(name))
            };
            let named = |name| -> Vec<_> {
                let all = listed.rows.iter().map(|row| &row.info);
                all.filter(|info| is_named(info, name)).collect()
            };
            for (name, role, area) in [
                ("Name", "AXTextField", self.window.field),
                ("Sign in", "AXButton", self.window.button),
            ] {
                let [info] = named(name)[..] else {
                    panic!("{name} is there once")
                };
                assert_eq!(info.role, role);
                let (x, y) = (info.x + info.w / 2, info.y + info.h / 2);
                let middle = shot.mapping.on_screen(x as f64, y as f64);
                assert!(
                    middle.distance(area.center()) < 6.0,
                    "{name} is where the picture has it"
                );
            }
            assert!(named("Password").is_empty());
            let numbers: Vec<_> = listed.rows.iter().filter_map(|row| row.info.n).collect();
            assert_eq!(numbers, (1..=listed.rows.len() as u32).collect::<Vec<_>>());
            let hidden = secure_fields(&self.app);
            assert_eq!(hidden.len(), 1);
            assert!(hidden[0].center().distance(self.window.password.center()) < 3.0);
            let rows: Vec<_> = listed.rows.iter().map(|row| &row.info).collect();
            let found = search(&*self.desk, Scope::App(self.window.pid()), shot.mapping);
            let told = format!("{rows:?} {found:?} {:?}", focus(&self.app));
            assert!(told.contains("Ada Lovelace") && !told.contains(SECRET));

            let time = median(|| drop(self.table(shot.mapping)));
            println!("the table of {} rows: {time:.2?}", rows.len());
            let at_once = median(|| listed.rows.iter().for_each(|row| drop(row.element.facts())));
            let one_by_one = median(|| {
                for row in &listed.rows {
                    for name in [
                        "AXRole",
                        "AXSubrole",
                        "AXTitle",
                        "AXDescription",
                        "AXHelp",
                        "AXPosition",
                        "AXSize",
                        "AXEnabled",
                        "AXIdentifier",
                    ] {
                        drop(row.element.read(&[name]));
                    }
                }
            });
            println!("what they are, in one message each: {at_once:.2?}, in nine: {one_by_one:.2?}");
        }

        fn a_window_that_is_still_comes_once_a_second(&self) {
            self.during(Duration::from_millis(1500));
            let (shots, used) = self.cost();
            println!("at rest: {} pictures in 10 s, {used:.2} % of a core", shots.len());
            assert!((8..=11).contains(&shots.len()));
            assert!(shots.iter().all(|shot| shot.changed.is_none()));
        }

        fn a_change_comes_soon(&mut self) {
            let mut took = Vec::new();
            for turn in 0..12 {
                let center = self.window.light.center();
                let is_on = |shot: &Shot| light(shot, center) > 128;
                let was_on = is_on(&self.shot(|_| true).1);
                // Not in step with the stream.
                self.during(Duration::from_millis(300 + 37 * turn));
                let flipped = self.window.flip();
                let (ticks, now) = (uptime(), Instant::now());
                let (came, shot) = self.shot(|shot| is_on(shot) != was_on);
                let flipped = now - Duration::from_nanos(ticks - flipped);
                let [x, y, w, h] = shot.changed.expect("it changed").map(|side| side as f64);
                let (corner, end) = (shot.mapping.on_screen(x, y), shot.mapping.on_screen(x + w, y + h));
                let changed = Rect::new(corner.x, corner.y, end.x - corner.x, end.y - corner.y);
                assert!(holds(changed.grown(8.0), self.window.light), "it says where");
                assert!(!holds(changed, self.window.field), "and only there");
                took.push((came - flipped, shot.captured.saturating_duration_since(flipped)));
            }
            took.sort();
            let ((usual, shown), (worst, _)) = (took[took.len() / 2], took[took.len() - 1]);
            println!(
                "from a change to its picture: {usual:.0?}, at worst {worst:.0?}; on the screen after {shown:.0?}"
            );
            // A debug build alone takes 60 ms to pack one.
            assert!(usual < Duration::from_millis(150));
        }

        fn a_window_that_never_rests_comes_four_times_a_second(&mut self) {
            let (shots, used) = self.cost_of_moving();
            let bytes: usize = shots.iter().map(|shot| shot.jpeg.len()).sum();
            let last = shots.last().expect("some came");
            println!(
                "without rest: {:.1} pictures a second of {} x {}, {} KB each, {used:.2} % of a core",
                shots.len() as f64 / 10.0,
                last.mapping.width,
                last.mapping.height,
                bytes / shots.len() / 1000
            );
            assert!((30..=42).contains(&shots.len()));
        }

        fn while_the_hands_act_every_picture_comes(&mut self) {
            self.acts.store(true, Ordering::Relaxed);
            let (shots, used) = self.cost_of_moving();
            self.acts.store(false, Ordering::Relaxed);
            let often = shots.len() as f64 / 10.0;
            println!("while the hands act: {often:.1} pictures a second, {used:.2} % of a core");
            assert!(often > 6.0, "it is 4 while they rest, and a debug build is slow");
        }

        fn the_picture_follows_the_window(&mut self) {
            self.window.slide(150.0);
            let start = Instant::now();
            let area = self.window.area;
            let (when, shot) = self.shot(|shot| holds(shot.mapping.area, area));
            println!("from a move to a picture of all of the window: {:.0?}", when - start);
            assert_eq!(shot.windows, Some(1));
            let (_, shot) = self.shot(|shot| light(shot, self.window.password.center()) < BLACK);
            assert!(light(&shot, self.empty()) > BRIGHT);
        }

        fn an_app_that_does_not_answer_holds_the_pictures_while_somebody_types_a_password(&self) {
            let (_, shot) = self.shot(|_| true);
            let password = SecretKeys::ask();
            self.window.sleep();
            let start = Instant::now();
            let mut on_their_way = 0;
            let (when, why) = loop {
                match self.next() {
                    (when, Seen::Held(why)) => break (when, why),
                    _ => on_their_way += 1,
                }
            };
            println!("an app that does not answer: told after {:.1?}", when - start);
            assert!(why == Hold::FocusUnknown && on_their_way <= 1);
            let start = Instant::now();
            assert!(self.table(shot.mapping).rows.is_empty());
            println!("its table is given up after {:.1?}", start.elapsed());
            assert!(self.during(Duration::from_secs(2)).is_empty());
            drop(password);
            let start = Instant::now();
            let (when, _) = self.shot(|_| true);
            println!("once nobody types a password: a picture after {:.0?}", when - start);
            self.window.wake();
        }

        fn nothing_comes_once_it_is_closed(self) -> Window {
            let World {
                mut window, eyes, seen, ..
            } = self;
            let start = Instant::now();
            eyes.close();
            println!("closed after {:.0?}", start.elapsed());
            let closed = Instant::now();
            window.flip();
            thread::sleep(Duration::from_millis(700));
            let on_its_way = Duration::from_millis(50);
            assert!(seen.try_iter().all(|(when, _)| when < closed + on_its_way));
            window
        }

        fn it_ends_with_the_app(mut self) {
            self.shot(|_| true);
            self.window.quit();
            let start = Instant::now();
            loop {
                let (when, seen) = self.seen.recv_timeout(LONG).expect("it is told");
                if let Seen::Lost { why, again } = seen {
                    println!("an app that ended is lost after {:.0?}", when - start);
                    assert_eq!((&*why, again), ("capture stopped: the target app exited", false));
                    return;
                }
                assert!(start.elapsed() < LONG);
            }
        }
    }

    /// As a password field does while it has the keys.
    struct SecretKeys;

    impl SecretKeys {
        fn ask() -> SecretKeys {
            // SAFETY: it counts who asks, and `drop` takes this one back.
            unsafe { EnableSecureEventInput() };
            SecretKeys
        }
    }

    impl Drop for SecretKeys {
        fn drop(&mut self) {
            // SAFETY: it was asked for once.
            unsafe { DisableSecureEventInput() };
        }
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }

    fn holds(outer: Rect, inner: Rect) -> bool {
        outer.x <= inner.x && outer.y <= inner.y && outer.right() >= inner.right() && outer.bottom() >= inner.bottom()
    }

    /// How bright a picture is at a place of the screen, of 255.
    fn light(shot: &Shot, at: Point) -> u8 {
        let (x, y) = shot.mapping.in_picture(at).expect("the picture shows that place");
        let picture = Picture::from_jpeg(&shot.jpeg).unwrap();
        let size = [picture.width, picture.height].map(|side| side as u32);
        assert_eq!(size, [shot.mapping.width, shot.mapping.height]);
        let pixel = &picture.rgb[(y as usize * picture.width + x as usize) * 3..][..3];
        pixel.iter().copied().max().unwrap()
    }

    /// Seconds of the processor this program has used.
    fn cpu() -> f64 {
        // SAFETY: a struct of numbers that outlives the call.
        let used = unsafe {
            let mut used: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &raw mut used);
            used
        };
        let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
        seconds(used.ru_utime) + seconds(used.ru_stime)
    }

    fn median(mut work: impl FnMut()) -> Duration {
        let mut took: Vec<_> = (0..31)
            .map(|_| {
                let start = Instant::now();
                work();
                start.elapsed()
            })
            .collect();
        took.sort();
        took[15]
    }
}
