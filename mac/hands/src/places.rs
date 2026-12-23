//! What the user calls by a name: an app, a folder or a page of System
//! Settings. Only what is there and has that name, never the nearest one. An
//! app wins: "Music" is both, and "Music folder" says which.

use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use freefall_lines::called::{Fit, fit};
use freefall_lines::folders::folder_of;
use freefall_lines::settings::page_of;
use freefall_system::Desk;
use freefall_text::text::lower;
use freefall_text::unicode::without_marks;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, ns_string};

use crate::bundle;
use crate::pages::{Page, Pages};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Folder(PathBuf),
    App(PathBuf),
    /// In [`SETTINGS`].
    Page(Page),
}

/// The app that shows the pages.
pub const SETTINGS: &str = "/System/Applications/System Settings.app";

/// What people call them in English and in Spanish, in small letters without
/// accents, and where each is: under the home folder, or whole.
const FOLDERS: [(&[&str], &str); 9] = [
    (&["home"], ""),
    (&["desktop", "escritorio"], "Desktop"),
    (&["documents", "documentos"], "Documents"),
    (&["downloads", "descargas"], "Downloads"),
    (&["pictures", "photos", "imagenes", "fotos"], "Pictures"),
    (&["music", "musica"], "Music"),
    (&["movies", "videos", "peliculas"], "Movies"),
    (&["public", "publica"], "Public"),
    (&["applications", "aplicaciones"], "/Applications"),
];

/// When more apps than this are called nearly so, the name says nothing.
const LIKE: usize = 5;

pub struct Places {
    home: PathBuf,
    /// Where apps are, the first ones first.
    apps: Vec<PathBuf>,
    pages: Pages,
    /// Of the apps that were asked for them.
    names: RefCell<HashMap<PathBuf, Names>>,
}

/// What an app is called, in small letters.
struct Names {
    own: Vec<String>,
    /// In every language, also one the user did not choose.
    translated: Vec<String>,
}

impl Places {
    pub fn of_this_mac() -> Places {
        let places = Places::new(home(), folders_of_apps(), Pages::of_this_mac());
        // It takes a moment: once, before anybody waits for it.
        for app in places.installed() {
            places.named(&app, "");
        }
        places
    }

    fn new(home: PathBuf, apps: Vec<PathBuf>, pages: Pages) -> Places {
        let names = RefCell::default();
        Places {
            home,
            apps,
            pages,
            names,
        }
    }

    pub fn find(&self, name: &str, desk: &dyn Desk) -> Option<Place> {
        let name = name.trim();
        if name.is_empty() || name.contains('\0') {
            return None;
        }
        if name.starts_with('/') || name.starts_with('~') {
            return self.folder_at(name);
        }
        if name.contains('/') {
            return None;
        }
        let running = |in_dock| desk.app(name).filter(|app| app.in_dock == in_dock)?.path;
        let page = |page: Option<&Page>| page.cloned().map(Place::Page);
        let app = |path: Option<PathBuf>| path.map(Place::App);
        app(self.app_file(name))
            .or_else(|| self.folder_called(&folder_of(name)?))
            .or_else(|| app(running(true)))
            .or_else(|| page(self.pages.about(&page_of(name)?)))
            .or_else(|| app(self.app_called(name)))
            .or_else(|| self.folder_called(name))
            .or_else(|| page(self.pages.called(name)))
            // What only works in the background can have the name of a page.
            .or_else(|| app(running(false)))
    }

    /// A path is a folder or nothing: a file or a program never opens.
    fn folder_at(&self, path: &str) -> Option<Place> {
        let path = match path.strip_prefix('~') {
            Some("") => self.home.clone(),
            Some(rest) => self.home.join(rest.strip_prefix('/')?),
            None => path.into(),
        };
        is_folder(&path).then_some(Place::Folder(path))
    }

    fn folder_called(&self, name: &str) -> Option<Place> {
        let name = plain(name);
        let (_, path) = FOLDERS.iter().find(|(names, _)| names.contains(&&*name))?;
        let folder = self.home.join(path);
        is_folder(&folder).then_some(Place::Folder(folder))
    }

    fn app_file(&self, name: &str) -> Option<PathBuf> {
        let name = plain(name);
        let file = format!("{}.app", name.strip_suffix(".app").unwrap_or(&name));
        self.installed().find(|app| plain(&file_name(app)) == file)
    }

    /// By a name from inside of the app. Two apps of the same name are none,
    /// and what one is called in some language never hides the real name of
    /// another.
    fn app_called(&self, name: &str) -> Option<PathBuf> {
        let wanted = plain(name);
        let (mut own, mut translated) = (Vec::new(), Vec::new());
        for app in self.installed() {
            match self.named(&app, &wanted) {
                Some(Named::Own) => own.push(app),
                Some(Named::Translated) => translated.push(app),
                None => {}
            }
        }
        let mut found = if own.is_empty() { translated } else { own };
        (found.len() == 1).then(|| found.remove(0))
    }

    /// The apps that are called nearly so, for whoever can tell which one is
    /// meant: none opens by such a name. Only those that fit best.
    pub fn like(&self, name: &str) -> Vec<String> {
        let nearly = |app: PathBuf| Some((self.fit(name, &app)?, plain_name(&app)));
        let mut apps: Vec<(Fit, String)> = self.installed().filter_map(nearly).collect();
        apps.sort();
        apps.dedup();
        let best = apps.first().map(|(fit, _)| *fit);
        apps.retain(|(fit, _)| Some(*fit) == best);
        if apps.len() > LIKE {
            return vec![];
        }
        apps.into_iter().map(|(_, name)| name).collect()
    }

    /// Not by what an app is called in other languages: that is known of those
    /// that have such names.
    fn fit(&self, name: &str, app: &Path) -> Option<Fit> {
        let names = self.names(app)?;
        let names = names.own.iter().map(|own| fit(name, own));
        names.chain([fit(name, &plain_name(app))]).flatten().min()
    }

    /// `None`: see [`names_of`].
    fn names(&self, app: &Path) -> Option<Ref<'_, Names>> {
        if !self.names.borrow().contains_key(app) {
            let names = names_of(app)?;
            self.names.borrow_mut().insert(app.to_owned(), names);
        }
        Ref::filter_map(self.names.borrow(), |known| known.get(app)).ok()
    }

    /// `wanted`: see [`plain`].
    fn named(&self, app: &Path, wanted: &str) -> Option<Named> {
        let names = self.names(app)?;
        let is_among = |names: &[String]| names.iter().any(|name| name == wanted);
        if is_among(&names.own) {
            return Some(Named::Own);
        }
        is_among(&names.translated).then_some(Named::Translated)
    }

    fn installed(&self) -> impl Iterator<Item = PathBuf> {
        apps_in(&self.apps)
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn folders_of_apps() -> Vec<PathBuf> {
    let system = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
    ];
    let own = home().join("Applications");
    system.into_iter().map(PathBuf::from).chain([own]).collect()
}

fn apps_in(folders: &[PathBuf]) -> impl Iterator<Item = PathBuf> {
    let entries = folders.iter().filter_map(|folder| fs::read_dir(folder).ok());
    let paths = entries.flatten().filter_map(|entry| Some(entry.ok()?.path()));
    paths.filter(|path| path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("app")))
}

/// The names of all the apps on this Mac, as people see them in the Finder.
pub fn installed_apps() -> Vec<String> {
    names_in(&folders_of_apps()).collect()
}

fn names_in(folders: &[PathBuf]) -> impl Iterator<Item = String> {
    apps_in(folders).map(|app| plain_name(&app))
}

/// Also when one is a link to the other, as Safari's is.
pub fn is_same(one: &Path, other: &Path) -> bool {
    one == other || matches!((fs::canonicalize(one), fs::canonicalize(other)), (Ok(one), Ok(other)) if one == other)
}

/// Such as "com.apple.Safari".
pub fn bundle_id(app: &Path) -> Option<String> {
    bundle::text(&bundle::info(app)?, ns_string!("CFBundleIdentifier"))
}

/// As names are compared: whoever types or writes down "musica" means Música.
fn plain(name: &str) -> String {
    without_marks(&lower(name))
}

/// Without the ".app".
pub fn plain_name(app: &Path) -> String {
    app.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// One that only looks like a file, such as an app, is none.
fn is_folder(path: &Path) -> bool {
    let is_package =
        || NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(&path.to_string_lossy()));
    path.is_dir() && !is_package()
}

enum Named {
    Own,
    Translated,
}

/// `None`: the app does not say, as one that is still being installed.
fn names_of(app: &Path) -> Option<Names> {
    let small = |name: String| plain(&name);
    autoreleasepool(|_| {
        let info = bundle::info(app)?;
        let id = bundle::text(&info, ns_string!("CFBundleIdentifier"));
        let own = id.into_iter().chain(bundle::names(&info)).map(small).collect();
        let languages = bundle::translations(app, "InfoPlist");
        let mut translated: Vec<String> = languages.iter().flat_map(bundle::names).map(small).collect();
        translated.sort();
        translated.dedup();
        Some(Names { own, translated })
    })
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::FakeDesk;
    use tempfile::TempDir;

    use super::*;
    use crate::pages::{self, testing::page};

    /// A home with Desktop, Downloads, Music and Projects, and two places for
    /// apps.
    struct Mac {
        folder: TempDir,
        places: Places,
        desk: FakeDesk,
    }

    fn mac() -> Mac {
        let folder = tempfile::tempdir().unwrap();
        let (home, apps) = (folder.path().join("home"), folder.path().join("apps"));
        for name in ["Desktop", "Downloads", "Music", "Projects"] {
            fs::create_dir_all(home.join(name)).unwrap();
        }
        let apps = vec![apps.join("own"), apps.join("system")];
        let pages = ["Sound", "Siri", "Desktop & Dock"].map(|name| page(name, name));
        let pages = pages::testing::pages(pages.into());
        for folder in &apps {
            fs::create_dir_all(folder).unwrap();
        }
        Mac {
            folder,
            places: Places::new(home, apps, pages),
            desk: FakeDesk::new(),
        }
    }

    /// The names of an app: its bundle id, its own and one in some language.
    struct Called<'a>(&'a str, &'a str, Option<&'a str>);

    impl Mac {
        fn install(&self, place: usize, file: &str, names: Called) -> PathBuf {
            let app = self.places.apps[place].join(file);
            let Called(id, own, translated) = names;
            let resources = app.join("Contents/Resources/fr.lproj");
            fs::create_dir_all(&resources).unwrap();
            let info = format!(
                "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundleName</key><string>{own}</string></dict></plist>"
            );
            fs::write(app.join("Contents/Info.plist"), info).unwrap();
            if let Some(name) = translated {
                let strings = format!("/* As in Xcode */\n\"CFBundleDisplayName\" = \"{name}\";\n");
                fs::write(resources.join("InfoPlist.strings"), strings).unwrap();
            }
            app
        }

        fn find(&self, name: &str) -> Option<Place> {
            self.places.find(name, &self.desk)
        }

        fn home(&self, name: &str) -> Option<Place> {
            Some(Place::Folder(self.folder.path().join("home").join(name)))
        }
    }

    #[test]
    fn folders_have_the_names_people_say() {
        let mac = mac();
        for (name, folder) in [
            ("downloads", "Downloads"),
            (" Desktop ", "Desktop"),
            ("Descargas", "Downloads"),
            ("my Downloads folder", "Downloads"),
            ("la carpeta de descargas", "Downloads"),
            ("home", ""),
            ("home folder", ""),
            ("~/Projects", "Projects"),
        ] {
            assert_eq!(mac.find(name), mac.home(folder), "{name}");
        }
        assert_eq!(mac.find("~"), Some(Place::Folder(mac.folder.path().join("home"))));
        assert_eq!(mac.find("movies"), None, "it is not there");
        assert_eq!(mac.find("Applications"), Some(Place::Folder("/Applications".into())));
    }

    #[test]
    fn an_app_wins_over_a_folder_of_its_name() {
        let mac = mac();
        let music = mac.install(1, "Music.app", Called("org.example.music", "Music", Some("Música")));
        for name in ["Music", "music", "Música", "musica"] {
            assert_eq!(mac.find(name), Some(Place::App(music.clone())), "{name}");
        }
        for name in ["the Music folder", "music folder", "la carpeta Música", "~/Music"] {
            assert_eq!(mac.find(name), mac.home("Music"), "{name}");
        }
        mac.desk.open_app(10, "Downloads", "org.example.downloads");
        assert_eq!(
            mac.find("downloads"),
            Some(Place::App("/Applications/Downloads.app".into())),
            "it runs somewhere else"
        );
    }

    #[test]
    fn a_path_is_a_plain_folder_or_nothing() {
        let mac = mac();
        fs::write(mac.folder.path().join("home/notes.txt"), "").unwrap();
        let app = mac.install(0, "Tool.app", Called("org.example.tool", "Tool", None));
        for path in [
            "~/notes.txt",
            "~/missing",
            "~someone",
            "/etc/passwd",
            app.to_str().unwrap(),
            "",
            "a\0b",
        ] {
            assert_eq!(mac.find(path), None, "{path}");
        }
    }

    #[test]
    fn an_app_is_found_by_its_file_in_any_case() {
        let mac = mac();
        let code = mac.install(0, "Visual Studio Code.app", Called("org.example.code", "Code", None));
        let notes = mac.install(1, "Notes.app", Called("org.example.notes", "Notes", None));
        fs::write(mac.places.apps[0].join("Notes.txt"), "").unwrap();
        assert_eq!(mac.find("visual studio code"), Some(Place::App(code)));
        assert_eq!(mac.find("Notes"), Some(Place::App(notes.clone())));
        assert_eq!(mac.find("notes.app"), Some(Place::App(notes)));
        assert_eq!(mac.find("Studio"), None, "a part of a name is not a name");
        assert_eq!(mac.find("apps/Notes"), None);
    }

    #[test]
    fn apps_that_are_called_nearly_so_are_told_but_never_found() {
        let mac = mac();
        for (file, id) in [
            ("DaVinci Resolve", "org.example.DaVinciResolve"),
            ("Visual Studio Code", "org.example.VSCode"),
            ("Screen Studio", "org.example.screen"),
            ("Paint 2026", "org.example.paint"),
            ("Easy Paint", "org.example.easy"),
            ("Ghostty", "org.example.ghostty"),
        ] {
            mac.install(0, &format!("{file}.app"), Called(id, file, None));
        }
        mac.install(1, "Books.app", Called("org.books", "Books", Some("Catálogo de libros")));
        for (name, like) in [
            ("Resolve", &["DaVinci Resolve"][..]),
            ("VS Code", &["Visual Studio Code"]),
            ("ghosty", &["Ghostty"]),
            ("Studio", &["Screen Studio", "Visual Studio Code"]),
            ("Paint", &["Paint 2026"]),
            ("Solve", &[]),
            // So many have it that it says nothing.
            ("example", &[]),
            // What that is called in other languages everybody knows.
            ("catálogo", &[]),
            ("", &[]),
        ] {
            assert_eq!(mac.find(name), None, "{name}");
            assert_eq!(mac.places.like(name), like, "{name}");
        }
    }

    #[test]
    fn the_names_of_all_apps_are_those_of_their_files() {
        let mac = mac();
        for (place, file) in [(0, "Reckoner.app"), (1, "Notes.app"), (1, "Tool.APP")] {
            mac.install(place, file, Called("org.example.app", "Some app", None));
        }
        fs::write(mac.places.apps[0].join("Read me.txt"), "").unwrap();
        fs::remove_dir_all(mac.folder.path().join("home")).unwrap();
        let mut names: Vec<String> = names_in(&mac.places.apps).collect();
        names.sort();
        assert_eq!(names, ["Notes", "Reckoner", "Tool"]);
        assert_eq!(names_in(&["/nowhere".into()]).count(), 0);
    }

    #[test]
    fn a_running_app_is_where_it_runs() {
        let mac = mac();
        mac.desk.open_app(10, "Portable", "org.example.portable");
        assert_eq!(
            mac.find("portable"),
            Some(Place::App("/Applications/Portable.app".into()))
        );
    }

    #[test]
    fn an_app_answers_to_its_names_in_every_language() {
        let mac = mac();
        let app = mac.install(
            0,
            "Reckoner.app",
            Called("org.example.sum", "Sums", Some("Calculatrice")),
        );
        for name in ["Sums", "ORG.example.sum", " calculatrice "] {
            assert_eq!(mac.find(name), Some(Place::App(app.clone())), "{name}");
        }
        assert_eq!(mac.find("CFBundleDisplayName"), None);
        assert_eq!(bundle_id(&app).as_deref(), Some("org.example.sum"));
        assert_eq!(plain_name(&app), "Reckoner");
    }

    #[test]
    fn an_app_is_asked_for_its_names_only_once() {
        let mac = mac();
        let sum = Called("org.example.sum", "Sums", Some("Calculatrice"));
        let app = mac.install(0, "Reckoner.app", sum);
        assert_eq!(mac.find("Calculatrice"), Some(Place::App(app.clone())));
        fs::remove_dir_all(app.join("Contents")).unwrap();
        for name in ["Calculatrice", "Sums"] {
            assert_eq!(mac.find(name), Some(Place::App(app.clone())), "{name}");
        }
        let later = mac.install(1, "Later.app", Called("org.example.later", "New", None));
        assert_eq!(mac.find("New"), Some(Place::App(later)), "one that came since then");
        fs::remove_dir_all(app).unwrap();
        assert_eq!(mac.find("Sums"), None, "it is gone");
    }

    #[test]
    fn what_only_runs_in_the_background_comes_last() {
        let mac = mac();
        for (pid, name) in [(10, "Sound"), (11, "Helper")] {
            mac.desk.open_app(pid, name, "org.example.agent");
            mac.desk.leave_the_dock(pid);
        }
        assert_eq!(mac.find("Sound"), Some(Place::Page(page("Sound", "Sound"))));
        assert_eq!(mac.find("Helper"), Some(Place::App("/Applications/Helper.app".into())));
    }

    #[test]
    fn a_page_of_the_settings_has_a_name_that_nothing_else_has() {
        let mac = mac();
        let siri = mac.install(1, "Siri.app", Called("org.example.siri", "Siri", None));
        mac.install(
            1,
            "Ears.app",
            Called("org.example.ears", "Ears", Some("Sound settings")),
        );
        let is_page = |name: &str| Some(Place::Page(page(name, name)));
        assert_eq!(mac.find("sound"), is_page("Sound"));
        assert_eq!(mac.find("Siri"), Some(Place::App(siri)));
        assert_eq!(mac.find("Siri settings"), is_page("Siri"));
        assert_eq!(mac.find("Desktop"), mac.home("Desktop"));
        assert_eq!(mac.find("Ajustes de Desktop"), is_page("Desktop & Dock"));
        assert_eq!(mac.find("Dock"), None, "a part of a name is not a name");
        assert_eq!(mac.find("Volume settings"), None);
        assert_eq!(mac.find("Ears settings"), None, "an app keeps its own");
        assert_eq!(
            mac.find("sound settings"),
            is_page("Sound"),
            "Ears is so in French only"
        );
        let app = mac.install(0, "Sound Settings.app", Called("org.example.sound", "Sound", None));
        assert_eq!(mac.find("sound settings"), Some(Place::App(app)));
    }

    #[test]
    fn a_translation_never_hides_the_real_name_of_another_app() {
        let mac = mac();
        let alpha = mac.install(0, "Alpha.app", Called("org.example.alpha", "Alpha Writer", None));
        mac.install(
            0,
            "One.app",
            Called("org.example.one", "One", Some("org.example.alpha")),
        );
        mac.install(0, "Two.app", Called("org.example.two", "Two", Some("Alpha Writer")));
        assert_eq!(mac.find("org.example.alpha"), Some(Place::App(alpha.clone())));
        assert_eq!(mac.find("Alpha Writer"), Some(Place::App(alpha)));
    }

    #[test]
    fn two_apps_of_one_name_are_none() {
        let mac = mac();
        mac.install(0, "One.app", Called("org.example.one", "Twin", None));
        mac.install(1, "Two.app", Called("org.example.two", "Twin", None));
        mac.install(1, "Three.app", Called("org.example.three", "Three", Some("Twin")));
        assert_eq!(mac.find("Twin"), None, "and no translation takes their place");
    }

    #[test]
    fn a_link_to_an_app_is_that_app() {
        let mac = mac();
        let app = mac.install(1, "Browser.app", Called("org.example.browser", "Browser", None));
        let link = mac.places.apps[0].join("Browser.app");
        std::os::unix::fs::symlink(&app, &link).unwrap();
        assert!(is_same(&link, &app) && !is_same(&link, &mac.places.apps[0]));
        assert!(is_same(Path::new("/nowhere/A.app"), Path::new("/nowhere/A.app")));
    }

    /// With the apps of this Mac, whose names it does not print:
    /// `cargo test --release -p freefall-hands -- --ignored --nocapture asking`
    #[test]
    #[ignore = "reads the apps of this Mac, to measure"]
    fn asking_every_app_for_its_names() {
        let start = std::time::Instant::now();
        let places = Places::of_this_mac();
        println!("once: {:?}", start.elapsed());
        let start = std::time::Instant::now();
        assert_eq!(places.find("no app has this name", &FakeDesk::new()), None);
        println!("for each name: {:?}", start.elapsed());
    }
}
