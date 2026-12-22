//! What of Claude Code is missing on this Mac, and what the user reads of
//! that.

/// It can come, but only when the user wants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// It is not on this Mac.
    Program,
    /// Nobody is signed in to it.
    SignIn,
}

/// For whoever was without it when it was needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claude {
    /// `None`: it is ready now.
    pub missing: Option<Missing>,
    /// It is on its way, or they are in their browser.
    pub comes: bool,
    /// Why it did not come, in a sentence.
    pub trouble: Option<String>,
}

impl Claude {
    /// `None`: there is nothing to say of it any more.
    pub fn sentence(&self) -> Option<String> {
        Some(match (self.missing?, &self.trouble) {
            // Their browser told them what went wrong there.
            (Missing::SignIn, _) => "Freefall thinks with Claude Code. Sign in with your Claude plan.".into(),
            (Missing::Program, _) if self.comes => {
                "Claude Code comes from Anthropic. When it is here, your browser opens so that you can sign in.".into()
            }
            (Missing::Program, Some(why)) => format!("Claude Code is not here yet. {why}"),
            (Missing::Program, None) => "Freefall thinks with Claude Code, which is not on this Mac yet. It needs a \
                                         paid Claude plan."
                .into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_read_what_comes_next() {
        let sentence = |missing, comes, trouble: Option<&str>| {
            let trouble = trouble.map(String::from);
            Claude {
                missing,
                comes,
                trouble,
            }
            .sentence()
            .unwrap_or_default()
        };
        let (program, sign_in) = (Some(Missing::Program), Some(Missing::SignIn));
        let offline = Some("This Mac does not reach claude.ai.");
        for (sentence, begins) in [
            (
                sentence(program, false, None),
                "Freefall thinks with Claude Code, which is not",
            ),
            (sentence(program, true, None), "Claude Code comes from Anthropic."),
            (
                sentence(program, false, offline),
                "Claude Code is not here yet. This Mac does not reach claude.ai.",
            ),
            (
                sentence(sign_in, false, None),
                "Freefall thinks with Claude Code. Sign in",
            ),
            (
                sentence(sign_in, true, None),
                "Freefall thinks with Claude Code. Sign in",
            ),
            (
                sentence(sign_in, false, Some("Nobody.")),
                "Freefall thinks with Claude Code. Sign in",
            ),
        ] {
            assert!(sentence.starts_with(begins), "{sentence}");
        }
        assert_eq!(sentence(None, false, offline), "");
    }
}
