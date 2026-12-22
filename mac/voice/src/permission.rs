//! What macOS lets this app do. Reading it never opens a window of the system.

use std::ffi::CStr;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSBundle, NSString, NSURL, ns_string};
use objc2_speech::{SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    /// To see the screen.
    Screen,
    /// To read other apps, and to click and type in them.
    Accessibility,
    Microphone,
    /// For Apple's speech recognition.
    Speech,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    /// Accessibility, for the apps that the user chose and no other.
    SomeApps,
    NotAsked,
    /// Of the screen and accessibility macOS only says that it does not allow
    /// them: it may not have asked yet.
    Denied,
    /// By a profile or Screen Time: the user cannot change it.
    Restricted,
}

impl Permission {
    pub fn access(self) -> Access {
        let or_denied = |allowed| if allowed { Access::Allowed } else { Access::Denied };
        match self {
            Permission::Screen => or_denied(CGPreflightScreenCaptureAccess()),
            Permission::Accessibility => accessibility(),
            Permission::Microphone => microphone(),
            // SAFETY: it only reads.
            Permission::Speech => match unsafe { SFSpeechRecognizer::authorizationStatus() } {
                SFSpeechRecognizerAuthorizationStatus::Authorized => Access::Allowed,
                SFSpeechRecognizerAuthorizationStatus::NotDetermined => Access::NotAsked,
                SFSpeechRecognizerAuthorizationStatus::Restricted => Access::Restricted,
                _ => Access::Denied,
            },
        }
    }

    /// For a click on "Allow". Its question leads to the settings of macOS
    /// too: both at once would lie over each other.
    pub fn allow(self) {
        match self.can_ask(self.access()) {
            true => self.ask(),
            false => self.open_settings(),
        }
    }

    /// The answer comes when the user gives it: see [`access`](Self::access).
    pub fn ask(self) {
        match self {
            Permission::Screen => {
                CGRequestScreenCaptureAccess();
            }
            Permission::Accessibility => {
                // SAFETY: a name of the system, there for as long as the
                // program runs.
                let prompt = unsafe { kAXTrustedCheckOptionPrompt };
                let options = CFDictionary::from_slices(&[prompt], &[CFBoolean::new(true)]);
                // SAFETY: the option is documented as a boolean.
                unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
            }
            Permission::Microphone => {
                // SAFETY: sound is one of the two kinds it takes, and the
                // answer may come on any thread: nothing is done with it.
                unsafe {
                    if let Some(sound) = AVMediaTypeAudio {
                        AVCaptureDevice::requestAccessForMediaType_completionHandler(
                            sound,
                            &RcBlock::new(|_: Bool| {}),
                        );
                    }
                }
            }
            Permission::Speech => ask_for_speech(|_| {}),
        }
    }

    /// Opens System Settings where the user changes it.
    pub fn open_settings(self) {
        const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security";
        let pane = match self {
            Permission::Screen => "Privacy_ScreenCapture",
            Permission::Accessibility => "Privacy_Accessibility",
            Permission::Microphone => "Privacy_Microphone",
            Permission::Speech => "Privacy_SpeechRecognition",
        };
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(&format!("{PRIVACY}?{pane}"))) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    fn can_ask(self, access: Access) -> bool {
        match self {
            Permission::Screen | Permission::Accessibility => access == Access::Denied,
            Permission::Microphone | Permission::Speech => access == Access::NotAsked,
        }
    }
}

fn accessibility() -> Access {
    // SAFETY: it only reads.
    accessibility_of(unsafe { AXIsProcessTrusted() }, is_trusted_for_all)
}

/// `any`: macOS lets it use one app or more. `all`: whether that is every app,
/// or `None` where macOS knows no difference.
fn accessibility_of(any: bool, all: impl FnOnce() -> Option<bool>) -> Access {
    match any {
        false => Access::Denied,
        true if all() == Some(false) => Access::SomeApps,
        true => Access::Allowed,
    }
}

/// `None`: before macOS 27.3 it was for all apps or for none.
fn is_trusted_for_all() -> Option<bool> {
    let target = text_of_macos(c"kAXTrustedCheckOptionTargetBundleIdentifier")?;
    let all = text_of_macos(c"kAXTrustedCheckTargetAllApplications")?;
    let options = CFDictionary::from_slices(&[target], &[all]);
    // SAFETY: the option is documented as text. Without the one for a prompt
    // it only reads.
    Some(unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) })
}

/// A constant that an older macOS does not have: linked, the app would not
/// start there. Only for the name of a `CFStringRef`.
fn text_of_macos(name: &CStr) -> Option<&'static CFString> {
    // SAFETY: a name goes in, and an address or nothing comes out.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    // SAFETY: at that address is a text of the system, or null, for as long as
    // the program runs.
    unsafe { found.cast::<Option<&'static CFString>>().as_ref() }.copied()?
}

fn microphone() -> Access {
    // SAFETY: sound is one of the two kinds it takes.
    let status = unsafe { AVMediaTypeAudio.map(|sound| AVCaptureDevice::authorizationStatusForMediaType(sound)) };
    match status {
        Some(AVAuthorizationStatus::Authorized) => Access::Allowed,
        Some(AVAuthorizationStatus::NotDetermined) => Access::NotAsked,
        Some(AVAuthorizationStatus::Restricted) => Access::Restricted,
        _ => Access::Denied,
    }
}

/// `answered`: whether it is allowed, on some thread.
pub fn ask_for_speech(answered: impl Fn(bool) + Send + Sync + 'static) {
    // Without its reason to show the user, macOS ends the program instead.
    let reason = ns_string!("NSSpeechRecognitionUsageDescription");
    if NSBundle::mainBundle().objectForInfoDictionaryKey(reason).is_none() {
        return answered(false);
    }
    let answered = RcBlock::new(move |status| answered(status == SFSpeechRecognizerAuthorizationStatus::Authorized));
    // SAFETY: the block may run on any thread.
    unsafe { SFSpeechRecognizer::requestAuthorization(&answered) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_asks_once_and_then_the_user_goes_to_its_settings() {
        for permission in [Permission::Microphone, Permission::Speech] {
            assert!(permission.can_ask(Access::NotAsked));
            for decided in [Access::Allowed, Access::Denied, Access::Restricted] {
                assert!(!permission.can_ask(decided));
            }
        }
    }

    #[test]
    fn an_app_is_in_the_settings_of_the_screen_only_after_it_asked() {
        for permission in [Permission::Screen, Permission::Accessibility] {
            assert!(permission.can_ask(Access::Denied));
            assert!(!permission.can_ask(Access::Allowed));
        }
        let chosen = Permission::Accessibility.can_ask(Access::SomeApps);
        assert!(!chosen, "they change it in the settings");
    }

    #[test]
    fn some_apps_are_not_the_whole_mac() {
        for (any, all, access) in [
            (false, Some(false), Access::Denied),
            (true, Some(false), Access::SomeApps),
            (true, Some(true), Access::Allowed),
            (false, None, Access::Denied),
            (true, None, Access::Allowed),
        ] {
            assert_eq!(accessibility_of(any, || all), access, "{any} {all:?}");
        }
    }

    #[test]
    fn a_constant_that_this_macos_does_not_have_is_none() {
        assert!(text_of_macos(c"kAXTrustedCheckOptionPrompt").is_some());
        assert!(text_of_macos(c"kAXTrustedCheckOptionOfNoMacos").is_none());
    }

    #[test]
    fn a_program_without_a_reason_to_show_never_asks_for_speech() {
        let (told, answer) = std::sync::mpsc::channel();
        ask_for_speech(move |allowed| told.send(allowed).unwrap());
        assert_eq!(answer.try_recv(), Ok(false));
    }
}
