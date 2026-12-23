//! The other programs that use a microphone of this Mac, as Core Audio tells
//! it. None is opened for it, and macOS wants no permission.

use std::ffi::c_void;
use std::mem;
use std::path::Path;
use std::process;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use freefall_system::Process;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSBundle, NSString, ns_string};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::core_audio::{ANYTHING, INPUTS, Listener, Object, PID, PROGRAMS, Property, SYSTEM, USES_INPUT};
use crate::whom::whom;

/// It looks again after this when it cannot rely on news, then after twice
/// that, and so on.
const SOON: Duration = Duration::from_millis(50);
/// But not less often than this.
const SELDOM: Duration = Duration::from_secs(2);

/// They are followed for as long as this lives.
pub struct Others {
    news: Sender<News>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum News {
    Changed,
    /// Nobody wants to know any more.
    Over,
}

/// What Core Audio says at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Look {
    /// Whom the user talks to.
    names: Vec<String>,
    /// There will be news when that changes.
    sure: bool,
}

impl Others {
    /// Whom the user talks to: at once, and each time that they are others.
    pub fn watch() -> (Others, UnboundedReceiver<Vec<String>>) {
        Others::watch_as(whom_in)
    }

    /// `name`: what one that uses a microphone is called, if it counts.
    fn watch_as(name: impl Fn(Object) -> Option<String> + Send + 'static) -> (Others, UnboundedReceiver<Vec<String>>) {
        let (told, names) = unbounded_channel();
        let (news, changes) = channel();
        let bell = news.clone();
        let work = move || {
            let _list = listen(SYSTEM, &PROGRAMS, &bell);
            let mut programs = vec![];
            let look = || autoreleasepool(|_| look(&mut programs, &bell, &name));
            follow(look, |limit| next(&changes, limit), &told);
        };
        // Without a thread nobody tells of them, and everything else works.
        let _ = thread::Builder::new().name("others".into()).spawn(work);
        (Others { news }, names)
    }
}

impl Drop for Others {
    fn drop(&mut self) {
        let _ = self.news.send(News::Over);
    }
}

/// `news`: waits for some, for so long or for ever.
fn follow(
    mut look: impl FnMut() -> Look,
    mut news: impl FnMut(Option<Duration>) -> Option<News>,
    told: &UnboundedSender<Vec<String>>,
) {
    let (mut before, mut wait) = (None, SOON);
    loop {
        let Look { names, sure } = look();
        if before.as_ref() != Some(&names) {
            let _ = told.send(names.clone());
            before = Some(names);
        }
        wait = match news((!sure).then_some(wait)) {
            Some(News::Over) => return,
            Some(News::Changed) => SOON,
            None => (wait * 2).min(SELDOM),
        };
    }
}

/// Many come at once, and one look is enough for them.
fn next(changes: &Receiver<News>, limit: Option<Duration>) -> Option<News> {
    let first = match limit {
        Some(limit) => changes.recv_timeout(limit).ok(),
        None => changes.recv().ok(),
    };
    first.into_iter().chain(changes.try_iter()).max()
}

fn look(programs: &mut Vec<(Object, Listener)>, bell: &Sender<News>, name: impl Fn(Object) -> Option<String>) -> Look {
    let mut look = Look::nobody();
    let there = SYSTEM.list(&PROGRAMS);
    programs.retain(|(program, _)| there.contains(program));
    for program in there {
        if !programs.iter().any(|(known, _)| *known == program) {
            programs.push((program, listen(program, &ANYTHING, bell)));
            // What it does in this moment may be no news yet.
            look.sure = false;
        }
    }
    for (program, _) in programs {
        let uses_one = program.get(&USES_INPUT) == Some(1);
        look.add(uses_one, !program.list(&INPUTS).is_empty(), || name(*program));
    }
    look
}

impl Look {
    fn nobody() -> Self {
        Look {
            names: vec![],
            sure: true,
        }
    }

    /// `has_one`: a device with a microphone is among those of the program.
    ///
    /// Only of that is there news, on macOS 27, and of nothing else that has
    /// to do with microphones. It comes a moment before the microphone is in
    /// use, and there is none when a program begins to use that of a headset
    /// on which it plays something, nor when the second of two uses ends. In
    /// each of these cases the two do not agree.
    fn add(&mut self, uses_one: bool, has_one: bool, name: impl FnOnce() -> Option<String>) {
        if (uses_one || has_one)
            && let Some(name) = name()
        {
            self.sure &= uses_one == has_one;
            // An app may have several programs.
            if uses_one && !self.names.contains(&name) {
                self.names.push(name);
                self.names.sort();
            }
        }
    }
}

fn listen<T: ?Sized>(object: Object, property: &Property<T>, bell: &Sender<News>) -> Listener {
    let bell = bell.clone();
    Listener::new(object, property, move || {
        let _ = bell.send(News::Changed);
    })
}

/// `None`: it is this app itself, or nobody.
fn whom_in(program: Object) -> Option<String> {
    let pid = program.get(&PID)?;
    let owner = owner(pid).unwrap_or(pid);
    if [pid, owner].contains(&(process::id() as i32)) {
        return None;
    }
    // One that has ended may still be in the list.
    let file = Process::program(pid)?;
    let owner = Process::program(owner).unwrap_or_else(|| file.clone());
    whom(&file, &owner, name)
}

/// The program that one works for, as macOS itself counts it when it asks for
/// a permission: a page in Safari hears through a program of the system, whose
/// file says nothing of Safari. No header has this function. `None`: this
/// macOS has it no more, or it does not say.
fn owner(pid: i32) -> Option<i32> {
    type Owner = unsafe extern "C" fn(i32) -> i32;
    // SAFETY: a name goes in, and an address or nothing comes out.
    let found = unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_get_pid_responsible_for_pid".as_ptr(),
        )
    };
    // SAFETY: the function of that name takes the id of a process and gives
    // one.
    let owner = (!found.is_null()).then(|| unsafe { mem::transmute::<*mut c_void, Owner>(found)(pid) });
    owner.filter(|owner| *owner > 0)
}

/// What an app calls itself.
fn name(app: &Path) -> Option<String> {
    let app = NSBundle::bundleWithPath(&NSString::from_str(app.to_str()?))?;
    let keys = [ns_string!("CFBundleDisplayName"), ns_string!("CFBundleName")];
    let mut names = keys.into_iter().filter_map(|key| {
        let name = app.objectForInfoDictionaryKey(key)?;
        Some(name.downcast_ref::<NSString>()?.to_string())
    });
    names.find(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::{fs, iter};

    use super::*;

    const NOBODY: &[&str] = &[];
    const ZOOM: &[&str] = &["Zoom"];

    #[test]
    fn they_are_told_at_once_and_until_nobody_wants_to_know() {
        let (others, mut names) = Others::watch();
        let first = names.blocking_recv().unwrap();
        assert!(first.iter().all(|name| !name.is_empty()), "{first:?}");
        drop(others);
        while names.blocking_recv().is_some() {}
    }

    /// The looks that it takes, and what comes when it waits after each: how
    /// long it waits, and what it tells.
    fn follows(looks: &[(&[&str], bool)], news: &[Option<News>]) -> (Vec<Option<Duration>>, Vec<Vec<String>>) {
        let owned = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        let (mut looks, mut news, mut waits) = (looks.iter(), news.iter(), vec![]);
        let (told, mut names) = unbounded_channel();
        let look = || {
            let (names, sure) = looks.next().unwrap();
            Look {
                names: owned(names),
                sure: *sure,
            }
        };
        let wait = |limit| {
            waits.push(limit);
            *news.next().unwrap()
        };
        follow(look, wait, &told);
        (waits, iter::from_fn(|| names.try_recv().ok()).collect())
    }

    #[test]
    fn it_waits_for_news_and_tells_what_is_new() {
        let (changed, over) = (Some(News::Changed), Some(News::Over));
        let looks = [(NOBODY, true), (ZOOM, true), (ZOOM, true), (NOBODY, true)];
        let (waits, told) = follows(&looks, &[changed, changed, changed, over]);
        assert_eq!(waits, [None; 4], "it does not look by itself");
        assert_eq!(told, [vec![], vec!["Zoom".to_owned()], vec![]]);
    }

    /// The news of a call comes a moment before it hears.
    #[test]
    fn it_looks_again_by_itself_while_it_cannot_rely_on_news() {
        let (changed, over) = (Some(News::Changed), Some(News::Over));
        let looks = [(NOBODY, true), (NOBODY, false), (NOBODY, false), (ZOOM, true)];
        let (waits, told) = follows(&looks, &[changed, None, None, over]);
        let limit = |ms| Some(Duration::from_millis(ms));
        assert_eq!(waits, [None, limit(50), limit(100), None]);
        assert_eq!(told, [vec![], vec!["Zoom".to_owned()]]);

        // An app that plays something on a headset may do so for hours.
        let mut news = [None; 9];
        (news[7], news[8]) = (changed, over);
        let (waits, _) = follows(&[(NOBODY, false); 9], &news);
        assert_eq!(waits, [50, 100, 200, 400, 800, 1600, 2000, 2000, 50].map(limit));
    }

    #[test]
    fn only_of_the_devices_of_a_program_is_there_news() {
        for (uses_one, has_one, counts, names, sure) in [
            (false, false, true, vec![], true),
            (true, true, true, vec!["Zoom"], true),
            (false, true, true, vec![], false),
            (true, false, true, vec!["Zoom"], false),
            (true, true, false, vec![], true),
            (false, true, false, vec![], true),
        ] {
            let mut look = Look::nobody();
            look.add(uses_one, has_one, || counts.then(|| "Zoom".into()));
            assert_eq!(
                (look.names, look.sure),
                (names.iter().map(|name| name.to_string()).collect(), sure)
            );
        }
    }

    #[test]
    fn an_app_with_several_programs_is_one() {
        let mut look = Look::nobody();
        for name in ["Zoom", "FaceTime", "Zoom"] {
            look.add(true, true, || Some(name.into()));
        }
        assert_eq!(look.names, ["FaceTime", "Zoom"]);
    }

    #[test]
    fn many_news_are_one_and_the_end_is_not_missed() {
        let (news, changes) = channel();
        for one in [News::Changed, News::Changed] {
            news.send(one).unwrap();
        }
        assert_eq!(next(&changes, None), Some(News::Changed));
        assert_eq!(next(&changes, Some(Duration::ZERO)), None);
        for one in [News::Changed, News::Over, News::Changed] {
            news.send(one).unwrap();
        }
        assert_eq!(next(&changes, None), Some(News::Over));
    }

    #[test]
    fn who_starts_a_helper_is_asked_for_it() {
        let mut helper = Command::new("/bin/sleep").arg("9").spawn().unwrap();
        assert_eq!(owner(helper.id() as i32), owner(process::id() as i32));
        helper.kill().unwrap();
        helper.wait().unwrap();
        assert_eq!(owner(-1), None);
    }

    #[test]
    fn an_app_has_the_name_that_it_shows() {
        let folder = tempfile::tempdir().unwrap();
        let called = |file: &str, names: &str| {
            let app = folder.path().join(file);
            fs::create_dir_all(app.join("Contents")).unwrap();
            let info = format!("<plist version=\"1.0\"><dict>{names}</dict></plist>");
            fs::write(app.join("Contents/Info.plist"), info).unwrap();
            name(&app)
        };
        let file = "<key>CFBundleName</key><string>zoom.us</string>";
        let shown = "<key>CFBundleDisplayName</key><string>Zoom</string>";
        assert_eq!(called("a.app", &format!("{file}{shown}")).as_deref(), Some("Zoom"));
        assert_eq!(called("b.app", file).as_deref(), Some("zoom.us"));
        assert_eq!(called("c.app", ""), None);
        assert_eq!(name(&folder.path().join("none.app")), None);
    }

    /// Call somebody, dictate or record meanwhile. It tells the program of
    /// each, and what the user would read.
    #[test]
    #[ignore = "tells for as long as it is let who uses a microphone of this Mac"]
    fn who_uses_one_can_be_followed() {
        let file = |program: Object| Process::program(program.get(&PID)?);
        let (_others, mut names) = Others::watch_as(move |program| {
            let file = file(program).unwrap_or_default();
            Some(format!("{}: {:?}", file.display(), whom_in(program)))
        });
        while let Some(names) = names.blocking_recv() {
            println!("{names:#?}");
        }
    }
}
