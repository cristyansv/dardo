//! What only the services of the Mac can do: open things, and the clipboard.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use block2::RcBlock;
use freefall_protocol::NotDone;
use freefall_system::Desk;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSImage, NSPasteboard, NSPasteboardTypePNG, NSRunningApplication, NSWorkspace,
    NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{NSArray, NSData, NSError, NSString, NSURL, ns_string};

use crate::order::Refusal;
use crate::places::{self, Place, Places};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opening {
    Place(Place),
    /// `with`: the app for it. `None`: the one the user chose for such links.
    Link {
        url: String,
        with: Option<PathBuf>,
    },
}

/// The app that something opened in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub pid: i32,
    pub name: String,
    /// It has a place in the Dock.
    pub in_dock: bool,
}

pub trait Workspace {
    fn find(&self, name: &str) -> Option<Place>;
    /// The apps that are called nearly so.
    fn like(&self, name: &str) -> Vec<String>;
    fn bundle_id(&self, app: &Path) -> Option<String>;
    /// The app opens web pages in general, not only some links.
    fn is_browser(&self, app: &Path) -> bool;
    /// `front`: and brings it forward. What comes out of it is there when the
    /// Mac says so; `None` when it does not open.
    fn open(&self, what: &Opening, front: bool) -> Result<Receiver<Option<Opened>>, Refusal>;
    /// Whether the clipboard has the picture now.
    fn copy(&self, png: &[u8]) -> bool;
}

pub struct MacWorkspace {
    places: Places,
    desk: Arc<dyn Desk>,
}

impl MacWorkspace {
    pub fn new(desk: Arc<dyn Desk>) -> MacWorkspace {
        MacWorkspace {
            places: Places::of_this_mac(),
            desk,
        }
    }
}

impl Workspace for MacWorkspace {
    fn find(&self, name: &str) -> Option<Place> {
        self.places.find(name, &*self.desk)
    }

    fn like(&self, name: &str) -> Vec<String> {
        self.places.like(name)
    }

    fn bundle_id(&self, app: &Path) -> Option<String> {
        places::bundle_id(app)
    }

    fn is_browser(&self, app: &Path) -> bool {
        ["https://example.com", "http://example.com"].iter().all(|page| {
            let page = link(page).expect("a link");
            let openers = NSWorkspace::sharedWorkspace().URLsForApplicationsToOpenURL(&page);
            let mut paths = openers.iter().filter_map(|opener| opener.to_file_path());
            paths.any(|opener| places::is_same(&opener, app))
        })
    }

    fn open(&self, what: &Opening, front: bool) -> Result<Receiver<Option<Opened>>, Refusal> {
        let failed = || Refusal::new(NotDone::OpenFailed);
        let mac = NSWorkspace::sharedWorkspace();
        let how = NSWorkspaceOpenConfiguration::configuration();
        how.setActivates(front);
        let (told, opened) = mpsc::channel();
        let done = RcBlock::new(move |app: *mut NSRunningApplication, _: *mut NSError| {
            // SAFETY: it is an app, or null when there was an error.
            let opened = unsafe { app.as_ref() }.map(|app| Opened {
                pid: app.processIdentifier(),
                name: app.localizedName().map(|name| name.to_string()).unwrap_or_default(),
                in_dock: app.activationPolicy() == NSApplicationActivationPolicy::Regular,
            });
            // Nobody listens any more when it took too long.
            let _ = told.send(opened);
        });
        let with = |urls: Retained<NSURL>, app: &NSURL| {
            let urls = NSArray::from_retained_slice(&[urls]);
            mac.openURLs_withApplicationAtURL_configuration_completionHandler(&urls, app, &how, Some(&done));
        };
        match what {
            Opening::Place(Place::App(app)) => {
                let app = file(app).ok_or_else(failed)?;
                mac.openApplicationAtURL_configuration_completionHandler(&app, &how, Some(&done));
            }
            // In the Finder, never in what a folder may have been set to.
            Opening::Place(Place::Folder(folder)) => {
                let finder = mac.URLForApplicationWithBundleIdentifier(ns_string!("com.apple.finder"));
                with(file(folder).ok_or_else(failed)?, &*finder.ok_or_else(failed)?);
            }
            Opening::Place(Place::Page(page)) => {
                let settings = file(Path::new(places::SETTINGS)).ok_or_else(failed)?;
                with(link(&page.link()).ok_or_else(failed)?, &settings);
            }
            Opening::Link { url, with: app } => {
                let url = link(url).ok_or_else(|| Refusal::new(NotDone::OpenInvalidUrl))?;
                match app {
                    Some(app) => with(url, &*file(app).ok_or_else(failed)?),
                    None => mac.openURL_configuration_completionHandler(&url, &how, Some(&done)),
                }
            }
        }
        Ok(opened)
    }

    fn copy(&self, png: &[u8]) -> bool {
        let data = NSData::with_bytes(png);
        if NSImage::initWithData(NSImage::alloc(), &data).is_none() {
            return false;
        }
        let clipboard = NSPasteboard::generalPasteboard();
        clipboard.clearContents();
        // SAFETY: a name of the system, there for as long as the program runs.
        clipboard.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG })
    }
}

fn file(path: &Path) -> Option<Retained<NSURL>> {
    NSURL::from_file_path(path)
}

fn link(url: &str) -> Option<Retained<NSURL>> {
    NSURL::URLWithString(&NSString::from_str(url))
}
