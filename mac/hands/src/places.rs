//! What the user calls by a name: an app or a folder. Only what is there and
//! has exactly that name, never the nearest one.

use std::fs;
use std::path::{Path, PathBuf};

use freefall_system::Desk;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{
    NSData, NSDictionary, NSPropertyListReadOptions, NSPropertyListSerialization, NSString, ns_string,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Folder(PathBuf),
    App(PathBuf),
}

/// Under the home folder, or whole.
const FOLDERS: [(&str, &str); 10] = [
    ("home", ""),
    ("home folder", ""),
    ("desktop", "Desktop"),
    ("documents", "Documents"),
    ("downloads", "Downloads"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("movies", "Movies"),
    ("public", "Public"),
    ("applications", "/Applications"),
];

pub struct Places {
    home: PathBuf,
    /// Where apps are, the first ones first.
    apps: Vec<PathBuf>,
}

impl Places {
    pub fn of_this_mac() -> Places {
        let home = std::env::home_dir().unwrap_or_default();
        let system = [
            "/Applications",
            "/Applications/Utilities",
            "/System/Applications",
            "/System/Applications/Utilities",
        ];
        let mut apps: Vec<PathBuf> = system.iter().map(PathBuf::from).collect();
        apps.push(home.join("Applications"));
        Places { home, apps }
    }

    pub fn find(&self, name: &str, desk: &dyn Desk) -> Option<Place> {
        let name = name.trim();
        if name.is_empty() || name.contains('\0') {
            return None;
        }
        if name.starts_with('/') || name.starts_with('~') {
            return self.folder_at(name);
        }
        let known = FOLDERS.iter().find(|(known, _)| *known == name.to_lowercase());
        let folder = known
            .map(|(_, path)| self.home.join(path))
            .filter(|path| is_folder(path));
        if let Some(folder) = folder {
            return Some(Place::Folder(folder));
        }
        if name.contains('/') {
            return None;
        }
        let app = self.app_file(name);
        let app = app.or_else(|| desk.app(name)?.path);
        app.or_else(|| self.app_called(name)).map(Place::App)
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

    fn app_file(&self, name: &str) -> Option<PathBuf> {
        let name = name.to_lowercase();
        let file = format!("{}.app", name.strip_suffix(".app").unwrap_or(&name));
        self.installed().find(|app| file_name(app).to_lowercase() == file)
    }

    /// By a name from inside of the app. Two apps of the same name are none,
    /// and what one is called in some language never hides the real name of
    /// another.
    fn app_called(&self, name: &str) -> Option<PathBuf> {
        let wanted = name.to_lowercase();
        let (mut own, mut translated) = (Vec::new(), Vec::new());
        for app in self.installed() {
            autoreleasepool(|_| match named(&app, &wanted) {
                Some(Named::Own) => own.push(app),
                Some(Named::Translated) => translated.push(app),
                None => {}
            });
        }
        let mut found = if own.is_empty() { translated } else { own };
        (found.len() == 1).then(|| found.remove(0))
    }

    fn installed(&self) -> impl Iterator<Item = PathBuf> {
        let entries = self.apps.iter().filter_map(|folder| fs::read_dir(folder).ok());
        let paths = entries.flatten().filter_map(|entry| Some(entry.ok()?.path()));
        paths.filter(|path| path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("app")))
    }
}

/// Also when one is a link to the other, as Safari's is.
pub fn is_same(one: &Path, other: &Path) -> bool {
    one == other || matches!((fs::canonicalize(one), fs::canonicalize(other)), (Ok(one), Ok(other)) if one == other)
}

/// Such as "com.apple.Safari".
pub fn bundle_id(app: &Path) -> Option<String> {
    text(
        &dictionary(&app.join("Contents/Info.plist"))?,
        ns_string!("CFBundleIdentifier"),
    )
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
    /// In some language, also one the user did not choose.
    Translated,
}

/// `wanted`: in small letters.
fn named(app: &Path, wanted: &str) -> Option<Named> {
    let names = |table: &Table| {
        let keys = [ns_string!("CFBundleDisplayName"), ns_string!("CFBundleName")];
        keys.map(|key| text(table, key))
    };
    let is_wanted = |name: &Option<String>| name.as_ref().is_some_and(|name| name.to_lowercase() == wanted);
    let own = dictionary(&app.join("Contents/Info.plist"))?;
    let id = text(&own, ns_string!("CFBundleIdentifier"));
    if is_wanted(&id) || names(&own).iter().any(is_wanted) {
        return Some(Named::Own);
    }
    let resources = app.join("Contents/Resources");
    // Apps of the system have one file for all languages, others have one in
    // a folder for each.
    let tables = dictionary(&resources.join("InfoPlist.loctable")).map(|whole| {
        let languages = whole.to_vecs().1;
        languages.into_iter().filter_map(as_table).collect()
    });
    let tables: Vec<Table> = tables.unwrap_or_else(|| {
        let folders = fs::read_dir(resources).into_iter().flatten().flatten();
        let languages = folders.map(|entry| entry.path().join("InfoPlist.strings"));
        languages.filter_map(|file| dictionary(&file)).collect()
    });
    let is_translated = tables.iter().any(|table| names(table).iter().any(is_wanted));
    is_translated.then_some(Named::Translated)
}

type Table = Retained<NSDictionary<NSString, AnyObject>>;

fn dictionary(file: &Path) -> Option<Table> {
    let data = NSData::with_bytes(&fs::read(file).ok()?);
    let options = NSPropertyListReadOptions::empty();
    // SAFETY: nobody wants to know the format, so there is no pointer.
    let read = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(&data, options, std::ptr::null_mut())
    };
    as_table(read.ok()?)
}

fn as_table(value: Retained<AnyObject>) -> Option<Table> {
    let table = value.downcast::<NSDictionary>().ok()?;
    // SAFETY: the keys of a dictionary in a file are strings, and every
    // value is some object.
    Some(unsafe { Retained::cast_unchecked(table) })
}

fn text(table: &Table, key: &NSString) -> Option<String> {
    let value = table.objectForKey(key)?;
    Some(value.downcast_ref::<NSString>()?.to_string())
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::FakeDesk;
    use tempfile::TempDir;

    use super::*;

    /// A home with Desktop, Downloads and Projects, and two places for apps.
    struct Mac {
        folder: TempDir,
        places: Places,
        desk: FakeDesk,
    }

    fn mac() -> Mac {
        let folder = tempfile::tempdir().unwrap();
        let (home, apps) = (folder.path().join("home"), folder.path().join("apps"));
        for name in ["Desktop", "Downloads", "Projects"] {
            fs::create_dir_all(home.join(name)).unwrap();
        }
        let apps = vec![apps.join("own"), apps.join("system")];
        for folder in &apps {
            fs::create_dir_all(folder).unwrap();
        }
        Mac {
            folder,
            places: Places { home, apps },
            desk: FakeDesk::new(),
        }
    }

    /// The names of an app: its bundle id, its own and one in French.
    struct Names<'a>(&'a str, &'a str, Option<&'a str>);

    impl Mac {
        fn install(&self, place: usize, file: &str, names: Names) -> PathBuf {
            let app = self.places.apps[place].join(file);
            let Names(id, own, french) = names;
            let resources = app.join("Contents/Resources/fr.lproj");
            fs::create_dir_all(&resources).unwrap();
            let info = format!(
                "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundleName</key><string>{own}</string></dict></plist>"
            );
            fs::write(app.join("Contents/Info.plist"), info).unwrap();
            if let Some(french) = french {
                let strings = format!("/* As in Xcode */\n\"CFBundleDisplayName\" = \"{french}\";\n");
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
            ("home", ""),
            ("~/Projects", "Projects"),
        ] {
            assert_eq!(mac.find(name), mac.home(folder), "{name}");
        }
        assert_eq!(mac.find("~"), Some(Place::Folder(mac.folder.path().join("home"))));
        assert_eq!(mac.find("music"), None, "it is not there");
        assert_eq!(mac.find("Applications"), Some(Place::Folder("/Applications".into())));
    }

    #[test]
    fn a_path_is_a_plain_folder_or_nothing() {
        let mac = mac();
        fs::write(mac.folder.path().join("home/notes.txt"), "").unwrap();
        let app = mac.install(0, "Tool.app", Names("org.example.tool", "Tool", None));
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
        let code = mac.install(0, "Visual Studio Code.app", Names("org.example.code", "Code", None));
        let notes = mac.install(1, "Notes.app", Names("org.example.notes", "Notes", None));
        fs::write(mac.places.apps[0].join("Notes.txt"), "").unwrap();
        assert_eq!(mac.find("visual studio code"), Some(Place::App(code)));
        assert_eq!(mac.find("Notes"), Some(Place::App(notes.clone())));
        assert_eq!(mac.find("notes.app"), Some(Place::App(notes)));
        assert_eq!(mac.find("Studio"), None, "a part of a name is not a name");
        assert_eq!(mac.find("apps/Notes"), None);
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
            Names("org.example.sum", "Sums", Some("Calculatrice")),
        );
        for name in ["Sums", "ORG.example.sum", " calculatrice "] {
            assert_eq!(mac.find(name), Some(Place::App(app.clone())), "{name}");
        }
        assert_eq!(mac.find("CFBundleDisplayName"), None);
        assert_eq!(bundle_id(&app).as_deref(), Some("org.example.sum"));
        assert_eq!(plain_name(&app), "Reckoner");
    }

    #[test]
    fn a_translation_never_hides_the_real_name_of_another_app() {
        let mac = mac();
        let alpha = mac.install(0, "Alpha.app", Names("org.example.alpha", "Alpha Writer", None));
        mac.install(0, "One.app", Names("org.example.one", "One", Some("org.example.alpha")));
        mac.install(0, "Two.app", Names("org.example.two", "Two", Some("Alpha Writer")));
        assert_eq!(mac.find("org.example.alpha"), Some(Place::App(alpha.clone())));
        assert_eq!(mac.find("Alpha Writer"), Some(Place::App(alpha)));
    }

    #[test]
    fn two_apps_of_one_name_are_none() {
        let mac = mac();
        mac.install(0, "One.app", Names("org.example.one", "Twin", None));
        mac.install(1, "Two.app", Names("org.example.two", "Twin", None));
        mac.install(1, "Three.app", Names("org.example.three", "Three", Some("Twin")));
        assert_eq!(mac.find("Twin"), None, "and no translation takes their place");
    }

    #[test]
    fn a_link_to_an_app_is_that_app() {
        let mac = mac();
        let app = mac.install(1, "Browser.app", Names("org.example.browser", "Browser", None));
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
        assert_eq!(
            Places::of_this_mac().find("no app has this name", &FakeDesk::new()),
            None
        );
        println!("{:?}", start.elapsed());
    }
}
