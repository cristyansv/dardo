//! What macOS lets this app do. Reading it never opens a window of the system.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary};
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
            // SAFETY: it only reads.
            Permission::Accessibility => or_denied(unsafe { AXIsProcessTrusted() }),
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

    /// For a click on "Allow". macOS asks the user only once: from then on
    /// they have to go to its settings, where an app is listed when it has
    /// asked.
    pub fn allow(self) {
        let access = self.access();
        if self.can_ask(access) {
            self.ask();
        }
        if access != Access::NotAsked {
            self.open_settings();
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
    }

    #[test]
    fn a_program_without_a_reason_to_show_never_asks_for_speech() {
        let (told, answer) = std::sync::mpsc::channel();
        ask_for_speech(move |allowed| told.send(allowed).unwrap());
        assert_eq!(answer.try_recv(), Ok(false));
    }
}
