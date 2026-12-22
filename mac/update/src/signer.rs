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
        let is_signed = rules(requirement)
            .split_whitespace()
            .any(|word| matches!(word, "certificate" | "anchor"));
        is_signed.then(|| Signer(requirement.to_owned()))
    }

    /// Whether Apple gave out the certificate. It has checked their app, or
    /// other Macs would not open it.
    pub fn is_known_to_apple(&self) -> bool {
        rules(&self.0).contains("anchor apple")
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

/// A requirement without its names, which are in quotes and can be anything.
fn rules(requirement: &str) -> String {
    requirement.split('"').step_by(2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str =
        r#"identifier "io.github.manurueda.dardo" and certificate leaf = H"d40bfc3f9b7e4c1b3c1f3c0f6a0f7c0e6f1f2a3b""#;
    const APPLE: &str = r#"identifier "com.apple.calculator" and anchor apple"#;
    const TEAM: &str = r#"identifier "org.example.app" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] /* exists */ and certificate leaf[subject.OU] = ABCDE12345"#;

    fn signer(requirement: &str) -> Signer {
        Signer::read(&format!("designated => {requirement}\n")).unwrap()
    }

    #[test]
    fn an_app_that_was_signed_says_by_whom() {
        for requirement in [OWN, APPLE, TEAM] {
            assert_eq!(signer(requirement).requirement(), requirement);
        }
    }

    #[test]
    fn apple_knows_whoever_has_a_certificate_of_it() {
        for requirement in [APPLE, TEAM] {
            assert!(signer(requirement).is_known_to_apple(), "{requirement}");
        }
        // Anybody can call an app that.
        let other = r#"identifier "anchor apple generic" and certificate leaf = H"d40bfc3f""#;
        for requirement in [OWN, other] {
            assert!(!signer(requirement).is_known_to_apple(), "{requirement}");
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
