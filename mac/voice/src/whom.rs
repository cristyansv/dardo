//! Whom they talk to when a program uses a microphone, if it is anybody.

use std::ffi::OsStr;
use std::path::Path;

/// macOS keeps these open by itself, and nobody talks to anybody then: they
/// wait for "Hey Siri" and for the words of Voice Control, keep the last
/// seconds of sound, and notice that somebody talks. The last one is only the
/// level in the sound settings, where Freefall goes for whoever asks for
/// another microphone.
const NOBODY: [&str; 6] = [
    "corespeechd",
    "corespeechd_system",
    "com.apple.SpeechRecognitionCore.speechrecognitiond",
    "historicalaudiod",
    "micactivityd",
    "Sound.appex/Contents/MacOS/Sound",
];

/// Where Xcode has the phones that it simulates. An app that is tried there
/// opens a microphone again and again, and nobody is on a call.
const PHONES: [&str; 2] = ["CoreSimulator", "XCTestDevices"];

/// The calls of FaceTime and of the iPhone. They go on without their app.
const CALLS: [&str; 2] = ["avconferenced", "callservicesd"];

/// By the name that they know. `program`: the file of it. `owner`: that of the
/// program it works for, which may be the same one. `name`: what an app calls
/// itself.
pub fn whom(program: &Path, owner: &Path, name: impl FnOnce(&Path) -> Option<String>) -> Option<String> {
    let is_one_of = |files: &[&str]| files.iter().any(|file| program.ends_with(file));
    let is_tried = program
        .iter()
        .any(|folder| PHONES.iter().any(|phones| folder == *phones));
    if is_tried || is_one_of(&NOBODY) {
        return None;
    }
    if is_one_of(&CALLS) {
        return Some("A call".into());
    }
    // A helper has an app of its own inside the one that they know.
    let is_app = |path: &&Path| path.extension() == Some(OsStr::new("app"));
    let app = owner.ancestors().filter(is_app).last();
    let file = |app: &Path| Some(app.file_stem()?.to_string_lossy().into_owned());
    let name = app.and_then(|app| name(app).or_else(|| file(app)));
    Some(name.unwrap_or_else(|| "Another app".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
    const HELPER: &str = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/\
                          Versions/1.2/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper";
    const WEB_PAGES: &str = "/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/\
                             com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU";

    /// Zoom is the one whose file has another name.
    fn whom(program: &str, owner: &str) -> Option<String> {
        let name = |app: &Path| app.ends_with("zoom.us.app").then(|| "Zoom".into());
        super::whom(Path::new(program), Path::new(owner), name)
    }

    #[test]
    fn it_is_the_app_that_they_know() {
        for (program, owner, name) in [
            (CHROME, CHROME, "Google Chrome"),
            (HELPER, CHROME, "Google Chrome"),
            (HELPER, HELPER, "Google Chrome"),
            (
                WEB_PAGES,
                "/System/Applications/Safari.app/Contents/MacOS/Safari",
                "Safari",
            ),
            (
                "/opt/homebrew/bin/sox",
                "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal",
                "Terminal",
            ),
        ] {
            assert_eq!(whom(program, owner).as_deref(), Some(name), "{program}");
        }
        let zoom = "/Applications/zoom.us.app/Contents/MacOS/zoom.us";
        assert_eq!(whom(zoom, zoom).as_deref(), Some("Zoom"));
    }

    #[test]
    fn what_has_no_app_is_a_call_or_another_app() {
        for (program, name) in [
            ("/usr/libexec/avconferenced", "A call"),
            (
                "/System/Library/PrivateFrameworks/TelephonyUtilities.framework/callservicesd",
                "A call",
            ),
            ("/usr/libexec/replayd", "Another app"),
            (WEB_PAGES, "Another app"),
        ] {
            assert_eq!(whom(program, program).as_deref(), Some(name), "{program}");
        }
    }

    #[test]
    fn what_macos_hears_by_itself_is_nobody() {
        for program in [
            "/System/Library/PrivateFrameworks/CoreSpeech.framework/corespeechd",
            "/System/Library/PrivateFrameworks/CoreSpeech.framework/corespeechd_system",
            "/System/Library/PrivateFrameworks/SpeechRecognitionCore.framework/XPCServices/\
             com.apple.SpeechRecognitionCore.speechrecognitiond.xpc/Contents/MacOS/\
             com.apple.SpeechRecognitionCore.speechrecognitiond",
            "/usr/libexec/historicalaudiod",
            "/usr/libexec/micactivityd",
            "/System/Library/ExtensionKit/Extensions/Sound.appex/Contents/MacOS/Sound",
        ] {
            assert_eq!(whom(program, program), None, "{program}");
        }
        let own = "/Applications/Sound.app/Contents/MacOS/Sound";
        assert_eq!(whom(own, own).as_deref(), Some("Sound"), "that is an app");
    }

    #[test]
    fn who_tries_an_app_for_a_phone_talks_to_nobody() {
        let app = "data/Containers/Bundle/Application/2F/Memos.app/Memos";
        for phone in ["CoreSimulator/Devices/7A", "XCTestDevices/7A"] {
            let program = format!("/Users/ana/Library/Developer/{phone}/{app}");
            assert_eq!(whom(&program, "/sbin/launchd_sim"), None, "{program}");
            assert_eq!(whom(&program, &program), None, "{program}");
        }
    }
}
