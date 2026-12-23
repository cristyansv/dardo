//! The other programs that use a microphone of this Mac, as Core Audio tells
//! it. None is opened for it, and macOS wants no permission.

use std::ffi::c_void;
use std::mem;
use std::path::Path;
use std::process;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use freefall_system::Process;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSBundle, NSString, ns_string};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::core_audio::{Listener, Object, PID, PROGRAMS, Property, SYSTEM, USES_INPUT};
use crate::whom::whom;

/// They are followed for as long as this lives.
pub struct Others {
    news: Sender<News>,
}

enum News {
    Changed,
    /// Nobody wants to know any more.
    Over,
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
        let work = move || follow(name, &bell, &changes, &told);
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

fn follow(
    name: impl Fn(Object) -> Option<String>,
    bell: &Sender<News>,
    changes: &Receiver<News>,
    told: &UnboundedSender<Vec<String>>,
) {
    let _list = listen(SYSTEM, &PROGRAMS, bell);
    let mut programs: Vec<(Object, Listener)> = vec![];
    let mut before = None;
    loop {
        let there = SYSTEM.list(&PROGRAMS);
        programs.retain(|(program, _)| there.contains(program));
        for program in there {
            if !programs.iter().any(|(known, _)| *known == program) {
                // It is asked after that: nothing it does meanwhile is missed.
                programs.push((program, listen(program, &USES_INPUT, bell)));
            }
        }
        let use_one = programs
            .iter()
            .filter(|(program, _)| program.get(&USES_INPUT) == Some(1));
        let mut names: Vec<String> = autoreleasepool(|_| use_one.filter_map(|(program, _)| name(*program)).collect());
        // An app may have several programs.
        names.sort();
        names.dedup();
        if before.as_ref() != Some(&names) {
            let _ = told.send(names.clone());
            before = Some(names);
        }
        // Many come at once, and one look is enough for them.
        let mut news = changes.recv().into_iter().chain(changes.try_iter());
        if news.any(|news| matches!(news, News::Over)) {
            return;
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
    use std::fs;
    use std::process::Command;

    use super::*;

    #[test]
    fn they_are_told_at_once_and_until_nobody_wants_to_know() {
        let (others, mut names) = Others::watch();
        let first = names.blocking_recv().unwrap();
        assert!(first.iter().all(|name| !name.is_empty()), "{first:?}");
        drop(others);
        while names.blocking_recv().is_some() {}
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
