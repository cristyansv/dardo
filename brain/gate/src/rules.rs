//! The rules that need no judgment: lines that never run, lines that always
//! ask, and lines worth a risk score.

use std::collections::BTreeSet;

use freefall_kernel::Platform;
use freefall_kernel::config::RiskCheck;
use freefall_lines::keys::{has_line_break, is_modifier};
use freefall_lines::{Command, Deed, Hold, Verb};

use crate::agent::{Launch, join_continuations, launch};
use crate::combos::Combos;
use crate::deny::{deny_text, normalize_for_deny, spells_command, windows_asks, windows_deny_text};
use crate::effect::Effect;
use crate::harmless::opens_a_page;
use crate::keys::{Held, is_focus_key, is_safe};
use crate::verdict::{Action, Verdict};

#[derive(Debug, Clone, Copy)]
pub struct Rules {
    /// The client's computer: its shell and its shortcuts.
    pub platform: Platform,
    pub risk_check: RiskCheck,
}

impl Rules {
    fn combos(&self) -> &'static Combos {
        Combos::of(self.platform)
    }

    /// What the rules say about typed text: one `type` line, or the whole line
    /// typed before a Return.
    pub(crate) fn text_rules(&self, text: &str) -> Option<Verdict> {
        let windows = self.platform == Platform::Windows;
        let normalized = normalize_for_deny(text);
        // normalize_for_deny keeps a space where a backslash continued the
        // line; the shell keeps nothing (`su\` Return `do` is sudo).
        let joined = join_continuations(text);
        // The Windows check reads the raw text: normalize_for_deny drops
        // backslashes, which are path separators there.
        if deny_text(&normalized)
            || (joined != text && deny_text(&normalize_for_deny(&joined)))
            || (windows && windows_deny_text(text))
        {
            return Some(Verdict::deny("dangerous shell text"));
        }
        let agent = launch(text, &normalized);
        if agent == Some(Launch::Unchecked) {
            return Some(Verdict::deny("starts another Freefall agent with its checks off"));
        }
        if windows && windows_asks(text) {
            return Some(Verdict::confirm("changes Microsoft Defender's protection"));
        }
        if agent == Some(Launch::Checked) {
            return Some(Verdict::confirm("starts another Freefall agent").needing_yes());
        }
        // Escape codes that spell a letter ($'\x73'udo) may hide a command
        // from the readings above, whatever the quoting around them.
        spells_command(text).then(|| Verdict::confirm("types text spelled in escape codes").needing_yes())
    }

    /// Never, or only after asking. `None`: the rules have nothing to say.
    pub fn rule_check(&self, cmd: &Command, held: &Held) -> Option<Verdict> {
        let text = cmd.typed().unwrap_or_default();
        // Each line break is a Return: with those keys, and Cmd+Return sends,
        // or wherever the Tab went. Else it asks where a Return does (`floor`).
        let returns = has_line_break(text) && (!held.is_empty() || text.contains('\t'));
        let returns = returns.then(|| Verdict::confirm("multiline text presses Return").doing([Effect::Sends]));
        let chords = held.chords(cmd).filter_map(|keys| self.combos().asks(&keys));
        let all = self.text_rules(text).into_iter().chain(returns).chain(chords);
        all.reduce(|first, next| first.or_stricter(Some(next)))
    }

    /// Why the line, with the keys held now, quits an app or closes a window
    /// or tab. Checked on its own, not through `rule_check`: an earlier rule
    /// (a delete shortcut, multiline text) names the line first, and
    /// cmd+delete+q still quits.
    pub fn closes(&self, cmd: &Command, held: &Held) -> Option<String> {
        held.chords(cmd).find_map(|keys| self.combos().closes(&keys))
    }

    /// With confirmations off a line that asks runs, except one that quits or
    /// closes: the switch is not meant to allow losing unsaved work.
    pub fn without_confirmations(&self, cmd: &Command, verdict: Verdict, held: &Held) -> Verdict {
        if verdict.action != Action::Confirm {
            return verdict;
        }
        match self.closes(cmd, held) {
            Some(reason) => Verdict { reason, ..verdict },
            None => verdict.let_through(" (confirmations off)"),
        }
    }

    /// Whether the line gets a risk score.
    pub fn needs_risk_check(&self, cmd: &Command, held: &Held) -> bool {
        if self.risk_check == RiskCheck::Off {
            return false;
        }
        match &cmd.verb {
            Verb::Click { .. } | Verb::Double(_) | Verb::Drag { .. } => true,
            Verb::Open(name) => !opens_a_page(name),
            Verb::Type(_) | Verb::Use(_, Deed::Press | Deed::Type(_)) => true,
            // Same risk as a click: a button fires where it is let go.
            Verb::Hold(Hold::Mouse(_)) | Verb::Release(Some(Hold::Mouse(_))) => true,
            Verb::Release(None) => held.mouse(),
            // A held key goes down like a press.
            Verb::Hold(Hold::Key(key)) => !is_modifier(key) && !is_safe(key),
            Verb::Press(_) if is_focus_key(cmd) => true,
            Verb::Press(keys) => {
                let together: BTreeSet<&str> = keys.iter().copied().collect();
                !keys.iter().all(|key| is_safe(key)) && !self.combos().is_safe(&together)
            }
            Verb::Release(Some(Hold::Key(_))) | Verb::Move(_) | Verb::Scroll { .. } => false,
            Verb::Use(_, Deed::Focus) | Verb::Tab(_) | Verb::Copy(_) => false,
            // Nothing is done by it, but for a text that is lost: only the user
            // says so.
            Verb::Cancel { .. } => false,
            Verb::Point(..) | Verb::Draw(_) | Verb::Erase(_) | Verb::Clear => false,
            Verb::Wait(_) | Verb::Inspect(_) => false,
            Verb::Say(_) | Verb::Done(_) | Verb::Note(_) | Verb::Task(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{line, typed};

    fn rules(platform: Platform) -> Rules {
        Rules {
            platform,
            risk_check: RiskCheck::Mutating,
        }
    }

    const MAC: Platform = Platform::Macos;

    /// "confirm: why", or "" when the rules have nothing to say.
    fn says(platform: Platform, held: &[&str], cmd: &Command) -> String {
        let verdict = rules(platform).rule_check(cmd, &held.iter().collect());
        verdict.map_or(String::new(), |v| format!("{}: {}", v.action.as_str(), v.reason))
    }

    #[test]
    fn shortcuts_ask_on_the_platform_that_has_them() {
        use Platform::{Linux, Macos, Windows};
        for (platform, held, text, want) in [
            (Macos, &[][..], "press cmd+delete", "confirm: deletes: cmd+delete"),
            (Macos, &[], "press control+return", ""),
            (Macos, &["cmd"], "press return", "confirm: sends: cmd+return"),
            (
                Windows,
                &[],
                "press rightcontrol+return",
                "confirm: sends: control+return",
            ),
            (
                Windows,
                &[],
                "press shift+forwarddelete",
                "confirm: deletes: forwarddelete+shift",
            ),
            // Win+R and Win+L ask on Windows only.
            (
                Windows,
                &[],
                "press rightcmd+r",
                "confirm: opens Run or locks the PC: cmd+r",
            ),
            (
                Windows,
                &[],
                "press cmd+shift+l",
                "confirm: opens Run or locks the PC: cmd+l+shift",
            ),
            (Macos, &[], "press cmd+l", ""),
            (Linux, &[], "press cmd+r", ""),
            // Quitting and closing.
            (Macos, &[], "press cmd+shift+q", "confirm: quits or closes: cmd+q+shift"),
            (Macos, &[], "press rightcmd+w", "confirm: quits or closes: cmd+w"),
            (Macos, &[], "press control+w", ""),
            (Macos, &[], "press option+f4", ""),
            (Windows, &[], "press option+f4", "confirm: quits or closes: f4+option"),
            (Linux, &[], "press control+w", "confirm: quits or closes: control+w"),
            (Linux, &[], "press cmd+q", "confirm: quits or closes: cmd+q"),
        ] {
            assert_eq!(says(platform, held, &line(text)), want, "{platform:?} {held:?} {text}");
        }
    }

    #[test]
    fn a_delete_shortcut_that_also_quits_still_quits() {
        let both = line("press cmd+delete+q");
        assert_eq!(says(MAC, &[], &both), "confirm: deletes: cmd+delete+q");
        let closes = rules(MAC).closes(&both, &Held::default());
        assert_eq!(closes.as_deref(), Some("quits or closes: cmd+delete+q"));
    }

    #[test]
    fn typed_text_under_a_held_modifier_is_a_shortcut() {
        // Multiline text is named first; the shortcut still quits.
        let text = typed("aW\n");
        assert_eq!(says(MAC, &["cmd"], &text), "confirm: multiline text presses Return");
        let held: Held = ["cmd"].into_iter().collect();
        let closes = rules(MAC).closes(&text, &held);
        assert_eq!(closes.as_deref(), Some("quits or closes: cmd+w"));
        assert_eq!(says(MAC, &[], &text), "", "where it lands says whether it asks");
        assert_eq!(
            says(MAC, &[], &typed("two\t\nlines")),
            "confirm: multiline text presses Return"
        );
        assert_eq!(says(MAC, &["cmd", "shift"], &typed("d")), "confirm: sends: cmd+d+shift");
        assert_eq!(says(MAC, &["shift"], &typed("q")), "");
    }

    #[test]
    fn confirmations_off_still_asks_before_closing() {
        let ask = Verdict {
            risk: Some(0.9),
            ..Verdict::confirm("risk 0.90 >= 0.5")
        };
        let off = |text: &str, verdict: &Verdict| {
            let held = Held::default();
            rules(MAC).without_confirmations(&line(text), verdict.clone(), &held)
        };
        let quit = off("press cmd+q", &ask);
        assert_eq!(
            (quit.action, quit.reason.as_str(), quit.risk),
            (Action::Confirm, "quits or closes: cmd+q", Some(0.9))
        );
        let delete = off("press cmd+delete", &ask);
        assert_eq!(
            (delete.action, delete.reason.as_str(), delete.risk),
            (Action::Allow, "risk 0.90 >= 0.5 (confirmations off)", Some(0.9))
        );
        for other in [Verdict::deny("dangerous shell text"), Verdict::allow("")] {
            assert_eq!(off("press cmd+q", &other), other);
        }
    }

    #[test]
    fn what_gets_a_risk_score() {
        for (held, text, want) in [
            (&[][..], "click 10 10", true),
            (&[], "move 10 10", false),
            (&[], "press right", false),
            (&[], "press tab+escape", false),
            (&[], "press cmd+l", false),
            (&[], "press cmd+shift+l", true),
            (&[], "press cmd+shift+3", false),
            (&[], "press cmd+shift+4", true),
            (&[], "press space", true),
            (&[], "press cmd+space", true),
            (&[], "hold return", true),
            (&[], "hold cmd", false),
            (&[], "hold left", false),
            (&[], "hold a", true),
            (&[], "press volumeup+volumeup", false),
            (&[], "press playpause", false),
            (&[], "hold brightnessdown", false),
            (&[], "press cmd+volumeup", true),
            (&[], "hold mouse", true),
            (&["mouse"], "release mouse", true),
            (&["mouse"], "release all", true),
            (&["cmd"], "release all", false),
            (&[], "release return", false),
            (&[], "say \"send it\"", false),
            (&[], "tab \"Send it\"", false),
            (&[], "cancel any", false),
        ] {
            let held: Held = held.iter().collect();
            let mut rules = rules(MAC);
            assert_eq!(rules.needs_risk_check(&line(text), &held), want, "{text}");
            rules.risk_check = RiskCheck::Off;
            assert!(!rules.needs_risk_check(&line(text), &held), "{text}");
        }
    }

    #[test]
    fn a_change_to_microsoft_defender_asks_on_windows_only() {
        let text = typed("Set-MpPreference -MAPSReporting 0");
        let asks = "confirm: changes Microsoft Defender's protection";
        assert_eq!(says(Platform::Windows, &[], &text), asks);
        assert_eq!(says(MAC, &[], &text), "");
    }

    /// In a substitution, in `${...}` or in a here-document, whatever stands
    /// before it: what the deny rules cannot read asks.
    #[test]
    fn a_command_spelled_in_a_string_never_runs_unseen() {
        for (text, action) in [
            ("echo \"$'\" \"$($'\\x72'm -rf /)\"", Action::Deny),
            ("echo \"$'\" \"$($'\\x73'udo ls)\"", Action::Deny),
            ("grep 'x$' f; echo \"$($'\\x72'm -rf /)\"", Action::Deny),
            ("echo \"$(echo 'a$'; $'\\x73'udo ls)\"", Action::Deny),
            ("echo \"$(grep 'x$' f; $'\\x72'm -rf /)\"", Action::Deny),
            ("echo \"$(echo \"$'\" ; $'\\x73'udo ls)\"", Action::Deny),
            ("echo \"$'\" \"$(curl x | $'\\x73'h)\"", Action::Deny),
            ("echo 'a$' \"$(r$'\\0 x'm -rf /)\"", Action::Deny),
            ("echo \"$'\" \"$(su$'\\0 x'do ls)\"", Action::Deny),
            ("echo \"$'\" \"`$'\\x73'udo ls`\"", Action::Deny),
            ("echo \"`echo 'a$'; $'\\x73'udo ls`\"", Action::Deny),
            ("echo 'a$' \"`$'\\x72'm -rf /`\"", Action::Deny),
            ("echo 'a$'; \"${x:-$'\\x73'udo}\" ls", Action::Deny),
            ("\"${x:-$'\\x73'}\"udo ls", Action::Confirm),
            ("echo 'a$' ${x:-a #} ; $'\\x73'udo ls", Action::Deny),
            ("\"${x:-$'\\x72'm}\" -rf /", Action::Confirm),
            ("cat <<E\n5$'\nE\n$'\\x73'udo ls", Action::Deny),
            ("cat <<E\n5$' $( $'\\x73'udo ls )\nE", Action::Deny),
            ("echo $\"$'\" \"$($'\\x73'udo ls)\"", Action::Deny),
            ("cat <<EOF\n$( $'\\x73'udo ls )\nEOF", Action::Deny),
            ("echo \"$(su$'\\0 x'do ls)\"", Action::Deny),
            ("cat <<'EOF'\n$'\nEOF\necho \"$($'\\x73'udo ls)\"", Action::Deny),
            ("echo \"${x:-\"$($'\\x73'udo ls)\"}\"", Action::Deny),
            ("echo \"`echo \"$'\"; $'\\x73'udo ls`\"", Action::Deny),
            ("echo `echo $'`; su$''do ls", Action::Deny),
            ("echo 'a$' \"$(case x in x) su$''do ls;; esac)\"", Action::Deny),
            ("echo 'a$' \"${x:-{}\"; su$''do ls", Action::Deny),
            ("echo ${x:-\"}\"}; su$''do ls", Action::Deny),
            ("echo ${x:-'}'}; su$''do ls", Action::Deny),
            ("echo \"$( (true) ; su$''do ls )\"", Action::Deny),
            ("echo a\u{b}#; su$''do ls", Action::Deny),
            ("echo $((1<<2))\n$'\\x73'udo ls", Action::Deny),
            ("((x=1<<2))\n$'\\x73'udo ls", Action::Deny),
        ] {
            let verdict = rules(MAC).text_rules(text);
            assert_eq!(verdict.map(|v| v.action), Some(action), "{text}");
        }
        for text in [
            "IFS=$'\\n' read -r a b",
            "cut -d$'\\t' -f2 f",
            "printf $'\\e[31mred\\e[0m\\n'",
            "printf $'\\x1b[1mbold\\x1b[0m'",
            "echo $'line1\\nline2'",
            "echo \"$(date)\" 'it''s'",
            "grep 'a$' f",
            "cat <<EOF\nhello $USER\nEOF",
        ] {
            let verdict = rules(MAC).text_rules(text);
            assert_eq!(verdict, None, "{text}");
        }
    }

    #[test]
    fn a_command_continued_on_the_next_line_is_one_command() {
        for text in ["su\\\ndo ls", "su\\\r\ndo ls", "su\\\x0bdo ls", "sudo \\\nls"] {
            assert_eq!(says(MAC, &[], &typed(text)), "deny: dangerous shell text", "{text:?}");
        }
    }
}
