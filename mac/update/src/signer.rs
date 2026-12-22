//! Whose app it is. macOS writes that down as a requirement: every version of
//! the app meets it, and no app of anybody else does.

/// The requirement of an app that somebody signed with a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer(String);

impl Signer {
    /// From what `codesign -d -r-` says of an app. `None`: no certificate is
    /// in it, so it tells nobody apart. That of an app that nobody signed is
    /// met by that very copy alone.
    pub fn read(said: &str) -> Option<Signer> {
        // It is behind a "#" when macOS made it up by itself.
        let lines = said.lines().map(|line| line.trim_start_matches("# "));
        let requirement = lines.filter_map(|line| line.strip_prefix("designated => ")).next()?;
        let is_signed = names_a_certificate(requirement);
        is_signed.then(|| Signer(requirement.to_owned()))
    }

    pub fn requirement(&self) -> &str {
        &self.0
    }

    /// For a test, which has no certificate: whoever calls an app so is its
    /// signer.
    #[cfg(any(test, feature = "testing"))]
    pub fn named(identifier: &str) -> Signer {
        Signer(format!("identifier \"{identifier}\""))
    }
}

/// Outside of its names, which are in quotes and can be anything.
fn names_a_certificate(requirement: &str) -> bool {
    let mut words = requirement
        .split('"')
        .step_by(2)
        .flat_map(|part| part.split_whitespace());
    words.any(|word| matches!(word, "certificate" | "anchor"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_was_signed_says_by_whom() {
        let own = r#"identifier "io.github.manurueda.dardo" and certificate leaf = H"d40bfc3f9b7e4c1b3c1f3c0f6a0f7c0e6f1f2a3b""#;
        let apple = r#"identifier "com.apple.calculator" and anchor apple"#;
        let team =
            r#"identifier "org.example.app" and anchor apple generic and certificate leaf[subject.OU] = ABCDE12345"#;
        for requirement in [own, apple, team] {
            let said = format!("designated => {requirement}\n");
            assert_eq!(Signer::read(&said).unwrap().requirement(), requirement);
        }
    }

    #[test]
    fn an_app_that_nobody_signed_is_nobodys() {
        for said in [
            "# designated => cdhash H\"5c65bd812313942b693eff6f004f9c19c97f4ff0\" or cdhash H\"334b1c17\"\n",
            // Anybody can call an app that.
            "designated => identifier \"org.example.app\"\n",
            "designated => identifier \"certificate leaf anchor apple\"\n",
            "",
            "Tiny.app: code object is not signed at all\n",
        ] {
            assert_eq!(Signer::read(said), None, "{said}");
        }
    }
}
