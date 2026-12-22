//! What a session is opened with. A change of any of it needs another one.

use freefall_protocol::brain::{Capture, Platform, SessionCreate};
use freefall_protocol::{CAPABILITIES, Mode};

use crate::settings::Settings;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub mode: Mode,
    /// It may use the user's mouse and keyboard.
    pub drive: bool,
    /// The only app it sees and works in. `None`: the whole screen.
    pub only_app: Option<String>,
    /// Nothing is sent, deleted or closed before the user says yes.
    pub ask_first: bool,
    /// What they say is done at once, though they may go on.
    pub ultra_fast: bool,
    pub drawing: bool,
    /// The model finds its drawings in the pictures.
    pub drawings_seen: bool,
    /// Freefall's own windows are in the pictures too.
    pub sees_itself: bool,
}

impl Plan {
    pub fn of(settings: &Settings) -> Plan {
        Plan {
            mode: settings.mode,
            drive: settings.drive,
            only_app: settings.only_app.clone(),
            ask_first: settings.ask_first,
            ultra_fast: settings.ultra_fast,
            drawing: settings.drawing,
            // Nothing of Freefall is in the pictures of one app.
            drawings_seen: settings.drawing && settings.drawings_seen && settings.only_app.is_none(),
            sees_itself: settings.sees_itself,
        }
    }

    /// The same, but it only says what it would do.
    pub fn rehearsed(self) -> Plan {
        Plan {
            mode: Mode::DryRun,
            ..self
        }
    }

    /// Whether a session with this plan is good for that one too. To stop
    /// drawing takes no other session.
    pub fn serves(&self, wanted: &Plan) -> bool {
        let drawing = if wanted.drawing { wanted } else { self };
        let as_drawn = Plan {
            drawing: drawing.drawing,
            drawings_seen: drawing.drawings_seen,
            ..wanted.clone()
        };
        *self == as_drawn
    }

    pub fn greeting(&self) -> SessionCreate {
        let mut modes = vec![Mode::DryRun];
        modes.extend(Some(self.mode).filter(|mode| *mode != Mode::DryRun));
        let mut can = CAPABILITIES.to_vec();
        can.extend(["ax.at", "ax.focus", "ax.app", "countdown", "tokens"]);
        can.extend(self.drawing.then_some("draw"));
        can.extend(self.drawings_seen.then_some("draw.visible"));
        SessionCreate {
            client: Some("Freefall.app".into()),
            modes,
            mode: self.mode,
            target_app: self.only_app.clone(),
            capabilities: Some(can.into_iter().map(String::from).collect()),
            drive_consent: Some(self.drive),
            capture: Some(match self.only_app {
                Some(_) => Capture::App,
                None => Capture::Screen,
            }),
            confirmations: Some(self.ask_first),
            platform: Some(Platform::Macos),
            app_notes: None,
            ultra_fast: Some(self.ultra_fast),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brain_hears_what_the_user_chose() {
        let settings = Settings {
            mode: Mode::Drive,
            drive: true,
            only_app: Some("Notes".into()),
            ask_first: true,
            ultra_fast: true,
            ..Settings::default()
        };
        let greeting = Plan::of(&settings).greeting();
        assert_eq!(
            (greeting.modes, greeting.mode),
            (vec![Mode::DryRun, Mode::Drive], Mode::Drive)
        );
        assert_eq!(
            (greeting.drive_consent, greeting.confirmations, greeting.ultra_fast),
            (Some(true), Some(true), Some(true))
        );
        assert_eq!(
            (greeting.target_app, greeting.capture),
            (Some("Notes".into()), Some(Capture::App))
        );
        assert!(greeting.capabilities.unwrap().contains(&"tokens".to_owned()));
    }

    #[test]
    fn it_draws_only_when_the_user_lets_it_and_sees_it_only_on_the_whole_screen() {
        let can = |change: &dyn Fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            let can = Plan::of(&settings).greeting().capabilities.unwrap();
            can.into_iter()
                .filter(|name| name.starts_with("draw"))
                .collect::<Vec<_>>()
        };
        assert_eq!(can(&|_| {}), ["draw", "draw.visible"]);
        assert_eq!(can(&|settings| settings.drawings_seen = false), ["draw"]);
        assert_eq!(can(&|settings| settings.only_app = Some("Notes".into())), ["draw"]);
        assert!(can(&|settings| settings.drawing = false).is_empty());
    }

    #[test]
    fn only_to_draw_less_takes_no_other_session() {
        let plan = |change: &dyn Fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            Plan::of(&settings)
        };
        let usual = plan(&|_| {});
        let still = plan(&|settings| settings.drawing = false);
        assert!(usual.serves(&usual) && usual.serves(&still));
        assert!(!still.serves(&usual));
        assert!(!usual.serves(&plan(&|settings| settings.drawings_seen = false)));
        assert!(!usual.serves(&plan(&|settings| settings.ask_first = true)));
        assert!(!usual.serves(&plan(&|settings| settings.ultra_fast = true)));
        let elsewhere = plan(&|settings| {
            settings.drawing = false;
            settings.only_app = Some("Notes".into());
        });
        assert!(!usual.serves(&elsewhere));
    }

    #[test]
    fn a_rehearsal_is_the_same_without_acting() {
        let plan = Plan::of(&Settings::default());
        let rehearsed = plan.clone().rehearsed();
        assert_eq!(rehearsed.greeting().modes, [Mode::DryRun]);
        assert_eq!(
            Plan {
                mode: plan.mode,
                ..rehearsed
            },
            plan
        );
    }
}
