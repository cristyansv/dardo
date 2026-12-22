//! Claude Code for whoever does not have it yet: it comes from Anthropic, as it
//! does for everybody, and they sign in there in their browser. Only the user
//! asks for either.

use std::process::Output;
use std::time::Duration;

use freefall_text::text::prefix;

use super::ClaudeCode;

/// Anthropic's own. It checks what it gets.
const INSTALLER: &str = "https://claude.ai/install.sh";
/// For a slow line, and for whoever has no plan yet.
const LIMIT: Duration = Duration::from_secs(30 * 60);
const LINE: usize = 200;

impl ClaudeCode {
    /// An error is why it is not here, in a sentence.
    pub async fn install(&self) -> Result<(), String> {
        self.install_from(INSTALLER).await
    }

    async fn install_from(&self, installer: &str) -> Result<(), String> {
        // Without "pipefail" nobody would hear of a download that failed.
        let get = format!("set -o pipefail; curl -fsSL {installer} | bash");
        let done = match self.shell() {
            Some(bash) => bash.run(&["-c", &get], LIMIT).await,
            None => return Err("There is no bash here.".into()),
        };
        let done = done.ok_or("It takes too long.")?;
        if !done.status.success() {
            return Err(why(&done));
        }
        self.find()
            .map(drop)
            .map_err(|_| "Its installer ended without it.".into())
    }

    /// Their browser opens, and this waits until they are done there.
    pub async fn sign_in(&self) -> Result<(), String> {
        let claude = self.find().map_err(|why| why.to_string())?;
        let done = claude.run(&["auth", "login"], LIMIT).await;
        // What it says can have their address in it.
        let is_done = done.is_some_and(|done| done.status.success());
        is_done.then_some(()).ok_or("Nobody signed in.".into())
    }
}

/// The last thing it says is what it ended with.
fn why(done: &Output) -> String {
    let said = [&done.stdout, &done.stderr].map(|bytes| String::from_utf8_lossy(bytes).into_owned());
    let last = said.iter().rev().flat_map(|said| said.lines().rev());
    let last = last.map(str::trim).find(|line| !line.is_empty());
    match last {
        Some(line) if line.starts_with("curl: ") => "This Mac does not reach claude.ai.".into(),
        Some(line) => format!("Its installer says: {}", prefix(line, LINE)),
        None => "Its installer does not say why.".into(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;
    use crate::testing::{env, script, until};

    /// Where it goes. A real one is never found.
    fn nobody() -> (TempDir, ClaudeCode) {
        let home = tempfile::tempdir().unwrap();
        let env = env(&[
            ("HOME", home.path().to_str().unwrap()),
            ("PATH", ""),
            ("FREEFALL_CLAUDE_BIN", "~/.local/bin/claude"),
        ]);
        (home, ClaudeCode::new(&env))
    }

    /// With this program, which is asked to sign them in.
    fn somebody(body: &str) -> (TempDir, ClaudeCode) {
        let (home, claude) = nobody();
        script(&home.path().join(".local/bin"), "claude", body);
        (home, claude)
    }

    fn installer(home: &Path, body: &str) -> String {
        format!("file://{}", script(home, "install.sh", body).display())
    }

    #[tokio::test]
    async fn it_comes_with_the_installer_of_anthropic() {
        let (home, claude) = nobody();
        let installs = r#"mkdir -p "$HOME/.local/bin" && cp /bin/sh "$HOME/.local/bin/claude""#;
        let done = claude.install_from(&installer(home.path(), installs)).await;
        assert_eq!(done, Ok(()));
        assert!(claude.find().is_ok());
    }

    #[tokio::test]
    async fn why_it_does_not_come_is_a_sentence() {
        let (home, claude) = nobody();
        for (body, why) in [
            (
                "echo 'Setting up'; echo 'Download failed' >&2; echo >&2; exit 1",
                "Its installer says: Download failed",
            ),
            ("echo 'No room'; exit 1", "Its installer says: No room"),
            ("exit 1", "Its installer does not say why."),
            ("true", "Its installer ended without it."),
        ] {
            let done = claude.install_from(&installer(home.path(), body)).await;
            assert_eq!(done, Err(why.into()), "{body}");
        }
        let nowhere = format!("file://{}/nowhere", home.path().display());
        let done = claude.install_from(&nowhere).await;
        assert_eq!(done, Err("This Mac does not reach claude.ai.".into()));
    }

    #[tokio::test]
    async fn it_waits_while_they_sign_in() {
        // It takes a code too, from whoever types one: nobody does.
        let (home, claude) = somebody(
            r#"[ "$*" = "auth login" ] || exit 9
               (read -r code; touch "$HOME/typed") <&0 &
               touch "$HOME/waits"
               while [ ! -e "$HOME/signed-in" ]; do sleep 0.01; done
               kill $!; [ ! -e "$HOME/typed" ]"#,
        );
        let signs_in = async {
            until("it waits", || home.path().join("waits").exists()).await;
            script(home.path(), "signed-in", "");
        };
        let (done, ()) = futures_util::future::join(claude.sign_in(), signs_in).await;
        assert_eq!(done, Ok(()));
    }

    #[tokio::test]
    async fn what_it_says_of_them_stays_there() {
        let (_home, claude) = somebody("echo 'ana@example.com has no plan'; exit 1");
        assert_eq!(claude.sign_in().await, Err("Nobody signed in.".into()));
    }
}
