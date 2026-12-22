//! The pages of System Settings. The Mac says itself which there are: each has
//! an id for its link, and a name in every language.

use std::fs;
use std::iter::once;
use std::path::Path;

use freefall_text::unicode::without_marks;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSString, ns_string};

use crate::bundle::{self, Table};

const EXTENSIONS: &str = "/System/Library/ExtensionKit/Extensions";
/// What an extension that is such a page extends.
const SETTINGS: &str = "com.apple.Settings.extension.ui";
/// Between the halves of a name: "Date and Time", "Fecha y hora".
const AND: [&str; 5] = ["and", "y", "e", "et", "und"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    id: String,
    /// In every language, each in its [`halves`].
    names: Vec<Vec<String>>,
}

impl Page {
    pub fn link(&self) -> String {
        format!("x-apple.systempreferences:{}", self.id)
    }

    /// In whatever language and spelling: "wifi" is "Wi-Fi".
    pub fn is_called(&self, name: &str) -> bool {
        let wanted = halves(name).concat();
        self.names.iter().any(|name| name.concat() == wanted)
    }

    /// One of its halves is what somebody wants to set: "display" for
    /// "Displays", "dock" for "Desktop & Dock".
    fn is_about(&self, subject: &str) -> bool {
        let wanted = halves(subject).concat();
        let is_it = |half: &String| is_plural(half, &wanted) || is_plural(&wanted, half);
        self.names.iter().flatten().any(is_it)
    }
}

/// All that this Mac has. Only an update of the system changes them.
pub struct Pages(Vec<Page>);

impl Pages {
    /// It takes a moment: once, before anybody waits for it.
    pub fn of_this_mac() -> Pages {
        Pages::in_folder(Path::new(EXTENSIONS))
    }

    fn in_folder(folder: &Path) -> Pages {
        let files = fs::read_dir(folder).into_iter().flatten().flatten();
        let pages = files.filter_map(|file| autoreleasepool(|_| page_in(&file.path())));
        Pages(pages.collect())
    }

    /// The page of that name, all of it.
    pub fn called(&self, name: &str) -> Option<&Page> {
        self.only(|page| page.is_called(name))
    }

    /// The page for the settings of that.
    pub fn about(&self, subject: &str) -> Option<&Page> {
        self.called(subject)
            .or_else(|| self.only(|page| page.is_about(subject)))
    }

    /// Two are none.
    fn only(&self, is_it: impl Fn(&Page) -> bool) -> Option<&Page> {
        let mut found = self.0.iter().filter(|page| is_it(page));
        found.next().filter(|_| found.next().is_none())
    }
}

/// `None`: it is another kind of extension.
fn page_in(extension: &Path) -> Option<Page> {
    let info = bundle::info(extension)?;
    let extends = bundle::table(&info, ns_string!("EXAppExtensionAttributes"))?;
    if bundle::text(&extends, ns_string!("EXExtensionPointIdentifier"))? != SETTINGS {
        return None;
    }
    let mut names: Vec<String> = once(&info)
        .chain(&bundle::translations(extension, "InfoPlist"))
        .flat_map(bundle::names)
        .collect();
    let more = bundle::table(&extends, ns_string!("SettingsExtensionAttributes"));
    let keys = more.as_ref().map(other_names).unwrap_or_default();
    if !keys.is_empty() {
        let languages = bundle::translations(extension, "Localizable");
        let in_language = |language| {
            keys.iter()
                .filter_map(move |key| bundle::text(language, &NSString::from_str(key)))
        };
        names.extend(languages.iter().flat_map(in_language));
        names.extend(keys);
    }
    let mut names: Vec<_> = names
        .iter()
        .map(|name| halves(name))
        .filter(|name| !name.is_empty())
        .collect();
    names.sort();
    names.dedup();
    let id = bundle::text(&info, ns_string!("CFBundleIdentifier"))?;
    Some(Page { id, names })
}

/// What the sidebar calls it, where that is something else, and what it is
/// called in full. The battery has no other name.
fn other_names(page: &Table) -> Vec<String> {
    let parts = bundle::tables(page, ns_string!("representations"));
    let sidebar = parts
        .iter()
        .filter_map(|part| bundle::text(part, ns_string!("sidebar-name")));
    sidebar.chain(bundle::text(page, ns_string!("alt_name"))).collect()
}

/// Each in small letters, in one piece and without accents: "Wi-Fi" has one,
/// "wifi", and "Date & Time" has two.
fn halves(name: &str) -> Vec<String> {
    let name = without_marks(&name.to_lowercase()).replace('&', " and ");
    let words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let words: Vec<&str> = words.collect();
    let halves = words.split(|word| AND.contains(word)).map(|half| half.concat());
    halves.filter(|half| !half.is_empty()).collect()
}

/// Or the same: "displays" of "display", "notificaciones" of "notificacion".
fn is_plural(many: &str, one: &str) -> bool {
    many.strip_prefix(one).is_some_and(|end| ["", "s", "es"].contains(&end))
}

/// What the tests of this crate have instead of the Mac's own.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub fn page(id: &str, name: &str) -> Page {
        let names = vec![halves(name)];
        Page { id: id.into(), names }
    }

    pub fn pages(known: Vec<Page>) -> Pages {
        Pages(known)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    const PAGE: &str = "com.apple.Settings.extension.ui";

    struct Mac(TempDir);

    /// The pages for Bluetooth, the displays, the date, the battery and what
    /// opens at login, as the Mac has them.
    fn mac() -> Mac {
        let mac = Mac(tempfile::tempdir().unwrap());
        mac.install("Bluetooth", PAGE, "", "Bluetooth", &[]);
        mac.install("Wi-Fi", PAGE, "", "WiFiSettings", &["Wi\u{2011}Fi"]);
        mac.install("Displays", PAGE, "", "DisplaysExt", &["Displays", "Pantallas"]);
        mac.install("DateTime", PAGE, "", "", &["Date &amp; Time", "Fecha y\u{a0}hora"]);
        let in_sidebar = "<key>representations</key><array><dict><key>hidden</key><true/></dict>\
            <dict><key>sidebar-name</key><string>TITLE</string></dict></array>";
        mac.install("Battery", PAGE, in_sidebar, "Power", &[]);
        mac.translate("Battery", "Localizable", "TITLE", &["Battery", "Batería"]);
        let alt_name = "<key>alt_name</key><string>Login Items &amp; Extensions</string>";
        mac.install("Login", PAGE, alt_name, "", &["Login Items"]);
        mac.install("Tide", "com.apple.wallpaper", "", "Tide", &[]);
        fs::write(mac.0.path().join("Broken.appex"), "").unwrap();
        mac
    }

    impl Mac {
        fn pages(&self) -> Pages {
            Pages::in_folder(self.0.path())
        }

        fn install(&self, id: &str, kind: &str, settings: &str, own: &str, names: &[&str]) {
            let folder = self.0.path().join(format!("{id}.appex/Contents/Resources"));
            fs::create_dir_all(&folder).unwrap();
            let info = format!(
                "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>org.example.{id}</string>\
                 <key>CFBundleDisplayName</key><string>{own}</string>\
                 <key>EXAppExtensionAttributes</key><dict>\
                 <key>EXExtensionPointIdentifier</key><string>{kind}</string>\
                 <key>SettingsExtensionAttributes</key><dict>{settings}</dict></dict></dict></plist>"
            );
            fs::write(folder.join("../Info.plist"), info).unwrap();
            self.translate(id, "InfoPlist", "CFBundleDisplayName", names);
        }

        /// In one language after the other.
        fn translate(&self, id: &str, file: &str, key: &str, texts: &[&str]) {
            let languages = texts
                .iter()
                .enumerate()
                .map(|(n, text)| format!("<key>l{n}</key><dict><key>{key}</key><string>{text}</string></dict>"));
            let languages: String = languages.collect();
            let whole = format!("<plist version=\"1.0\"><dict><key>Origin</key><string/>{languages}</dict></plist>");
            let file = format!("{id}.appex/Contents/Resources/{file}.loctable");
            fs::write(self.0.path().join(file), whole).unwrap();
        }
    }

    fn id(page: Option<&Page>) -> Option<&str> {
        page.map(|page| &*page.id)
    }

    #[test]
    fn a_page_has_the_names_that_the_mac_gives_it() {
        let pages = mac().pages();
        for (name, page) in [
            ("Bluetooth", "Bluetooth"),
            ("wifi", "Wi-Fi"),
            ("Wi-Fi", "Wi-Fi"),
            ("PANTALLAS", "Displays"),
            ("Date & Time", "DateTime"),
            ("date and time", "DateTime"),
            ("fecha y hora", "DateTime"),
            ("bateria", "Battery"),
            ("Login Items", "Login"),
            ("Login Items & Extensions", "Login"),
        ] {
            assert_eq!(id(pages.called(name)), Some(&*format!("org.example.{page}")), "{name}");
        }
        for name in ["", "Date", "Display", "Tide", "Origin", "y"] {
            assert_eq!(pages.called(name), None, "{name}");
        }
        let page = pages.called("Bluetooth").unwrap();
        assert_eq!(page.link(), "x-apple.systempreferences:org.example.Bluetooth");
    }

    #[test]
    fn settings_of_something_are_the_page_that_has_it_in_its_name() {
        let mac = mac();
        let pages = mac.pages();
        for (subject, page) in [
            ("bluetooth", "Bluetooth"),
            ("display", "Displays"),
            ("pantalla", "Displays"),
            ("date", "DateTime"),
            ("hora", "DateTime"),
            ("date time", "DateTime"),
            ("extension", "Login"),
        ] {
            assert_eq!(
                id(pages.about(subject)),
                Some(&*format!("org.example.{page}")),
                "{subject}"
            );
        }
        for subject in ["", "items", "blue", "bluetoothing"] {
            assert_eq!(pages.about(subject), None, "{subject}");
        }
        mac.install("Zone", PAGE, "", "Time &amp; Place", &[]);
        let pages = mac.pages();
        assert_eq!(pages.about("time"), None, "it could be either");
        assert_eq!(id(pages.about("place")), Some("org.example.Zone"));
    }

    #[test]
    fn the_window_says_which_page_it_shows() {
        let pages = mac().pages();
        let page = pages.about("login items").unwrap();
        assert!(page.is_called("Login Items") && page.is_called("Login Items & Extensions"));
        assert!(!page.is_called("Extensions") && !page.is_called("") && !page.is_called("Bluetooth"));
    }
}
