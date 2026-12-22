//! What a session is opened with. A change of any of it needs another one.

use freefall_protocol::brain::{self, Capture, Platform, SessionCreate};
use freefall_protocol::{CAPABILITIES, Mode};
use freefall_system::Display;

use crate::settings::Settings;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub mode: Mode,
    /// It may use the user's mouse and keyboard.
    pub drive: bool,
    /// The only app it sees and works in. `None`: the whole screen.
    pub only_app: Option<String>,
    pub confirmations: bool,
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
            confirmations: settings.confirmations,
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

    pub fn greeting(&self, displays: &[Display]) -> SessionCreate {
        let mut modes = vec![Mode::DryRun];
        modes.extend(Some(self.mode).filter(|mode| *mode != Mode::DryRun));
        let mut can = CAPABILITIES.to_vec();
        can.push("ax.at");
        can.extend(self.drawing.then_some("draw"));
        can.extend(self.drawings_seen.then_some("draw.visible"));
        SessionCreate {
            client: Some(concat!("Freefall.app/", env!("CARGO_PKG_VERSION")).into()),
            displays: Some(displays.iter().map(described).collect()),
            modes,
            mode: self.mode,
            input_backend: None,
            target_app: self.only_app.clone(),
            capabilities: Some(can.into_iter().map(String::from).collect()),
            drive_consent: Some(self.drive),
            capture: Some(match self.only_app {
                Some(_) => Capture::App,
                None => Capture::Screen,
            }),
            confirmations: Some(self.confirmations),
            platform: Some(Platform::Macos),
            app_notes: None,
            owner_nonce: None,
            owner_proof: None,
        }
    }
}

fn described(display: &Display) -> brain::Display {
    brain::Display {
        id: display.id,
        width_pt: display.area.w,
        height_pt: display.area.h,
        scale: display.scale,
        origin: [display.area.x, display.area.y],
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::Rect;

    use super::*;

    #[test]
    fn the_brain_hears_what_the_user_chose() {
        let settings = Settings {
            mode: Mode::Drive,
            drive: true,
            only_app: Some("Notes".into()),
            confirmations: false,
            ..Settings::default()
        };
        let beside = Display {
            id: 7,
            area: Rect::new(-1920.0, 0.0, 1920.0, 1080.0),
            scale: 2.0,
        };
        let greeting = Plan::of(&settings).greeting(&[beside]);
        assert_eq!(
            (greeting.modes, greeting.mode),
            (vec![Mode::DryRun, Mode::Drive], Mode::Drive)
        );
        assert_eq!(
            (greeting.drive_consent, greeting.confirmations),
            (Some(true), Some(false))
        );
        assert_eq!(
            (greeting.target_app, greeting.capture),
            (Some("Notes".into()), Some(Capture::App))
        );
        let display = &greeting.displays.unwrap()[0];
        assert_eq!((display.id, display.origin), (7, [-1920.0, 0.0]));
    }

    #[test]
    fn it_draws_only_when_the_user_lets_it_and_sees_it_only_on_the_whole_screen() {
        let can = |change: &dyn Fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            let can = Plan::of(&settings).greeting(&[]).capabilities.unwrap();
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
        assert!(!usual.serves(&plan(&|settings| settings.confirmations = false)));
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
        assert_eq!(rehearsed.greeting(&[]).modes, [Mode::DryRun]);
        assert_eq!(
            Plan {
                mode: plan.mode,
                ..rehearsed
            },
            plan
        );
    }
}
