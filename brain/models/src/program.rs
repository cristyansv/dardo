//! Programs the user installed (`claude`, `codex`): finding one that
//! nobody else could have put there, and running it without the brain's keys.
//!
//! Such a program signs in by itself. The brain never reads, copies or
//! forwards its credentials. It installs none, unless the user asks for it
//! (`claude_process::setup`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use freefall_kernel::config::Env;
use tokio::process::Command;

/// All a program is told: how to run, where its own settings are and how to
/// reach the network. Never a key of the brain's.
const KEPT: [&str; 20] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "TERM",
    "CODEX_HOME",
    "CLAUDE_CONFIG_DIR",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "all_proxy",
    "__CF_USER_TEXT_ENCODING",
];
const SYSTEM_FOLDERS: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
/// Who owns a file cannot be told on every system, and then no program is
/// trusted.
pub const CAN_TRUST: bool = cfg!(unix);

/// Where programs are looked for.
#[derive(Debug, Clone)]
pub struct Programs {
    env: Env,
    /// The usual install folders. They come before PATH, so an earlier PATH
    /// folder cannot stand in for a normal install.
    usual: Vec<PathBuf>,
}

impl Programs {
    pub fn new(env: &Env) -> Programs {
        let home = env.home();
        let in_home = |folders: &[&str]| folders.iter().map(|f| home.join(f)).collect::<Vec<_>>();
        let mut usual = in_home(&[".local/bin"]);
        usual.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        usual.extend(in_home(&[".npm-global/bin", ".bun/bin", ".volta/bin", ".cargo/bin"]));
        usual.extend(node_versions(&home));
        Programs {
            env: env.clone(),
            usual,
        }
    }

    /// Only these folders, so that a test never finds a real program.
    #[cfg(test)]
    pub fn only(env: &Env, folders: Vec<PathBuf>) -> Programs {
        Programs {
            env: env.clone(),
            usual: folders,
        }
    }

    /// The program `name`, in the usual folders or on PATH. With a path the
    /// user `chose`, that one or none.
    pub fn find(&self, name: &str, chosen: Option<&str>) -> Option<Program> {
        let path = match chosen.map(str::trim).filter(|c| !c.is_empty()) {
            Some(chosen) => trusted(&self.in_home(chosen))?,
            None => self
                .usual
                .iter()
                .cloned()
                .chain(self.on_path())
                .find_map(|folder| trusted(&folder.join(name)))?,
        };
        Some(Program {
            env: self.environment(&path),
            home: self.env.home(),
            path,
        })
    }

    fn in_home(&self, path: &str) -> PathBuf {
        match path.strip_prefix("~/") {
            Some(rest) => self.env.home().join(rest),
            None => path.into(),
        }
    }

    /// PATH without the folder the brain was started in: that may be a cloned
    /// repository with a `claude` of its own.
    fn on_path(&self) -> impl Iterator<Item = PathBuf> {
        let here = std::env::current_dir().and_then(|d| d.canonicalize()).ok();
        std::env::split_paths(self.env.get("PATH").unwrap_or_default())
            .filter(move |folder| folder.is_absolute() && folder.canonicalize().ok() != here)
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// PATH holds trusted folders only: the program's own, the one it really
    /// lives in (an npm install starts with `#!/usr/bin/env node`), the usual
    /// ones and the system's.
    fn environment(&self, program: &Path) -> Vec<(OsString, OsString)> {
        let real = program.canonicalize().ok();
        let own = [Some(program), real.as_deref()]
            .into_iter()
            .flatten()
            .filter_map(Path::parent);
        let others = self
            .usual
            .iter()
            .map(PathBuf::as_path)
            .chain(SYSTEM_FOLDERS.iter().map(Path::new));
        let mut folders: Vec<&Path> = vec![];
        for folder in own.chain(others) {
            if !folders.contains(&folder) && folder.is_dir() && only_ours(folder) {
                folders.push(folder);
            }
        }
        let kept = self
            .env
            .iter()
            .filter(|(name, _)| KEPT.contains(name) || name.starts_with("LC_"));
        kept.map(|(name, value)| (name.into(), value.into()))
            .chain([("PATH".into(), std::env::join_paths(folders).unwrap_or_default())])
            .collect()
    }
}

/// `~/.nvm/versions/node/*/bin`, the newest names first.
fn node_versions(home: &Path) -> Vec<PathBuf> {
    let versions = std::fs::read_dir(home.join(".nvm/versions/node"));
    let mut folders: Vec<PathBuf> = versions
        .into_iter()
        .flatten()
        .flatten()
        .map(|v| v.path().join("bin"))
        .collect();
    folders.sort_unstable_by(|a, b| b.cmp(a));
    folders
}

/// `path` itself when nobody but root, an administrator or this user can
/// replace the file or its folder, nor what a link there points to.
fn trusted(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let real = path.canonicalize().ok()?;
    let safe = real.is_file()
        && can_run(&real)
        && only_ours(&real)
        && [path, real.as_path()].iter().all(|p| p.parent().is_some_and(only_ours));
    safe.then(|| path.to_owned())
}

/// Owned by root or this user, and nobody else may write to it.
#[cfg(unix)]
fn only_ours(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    /// wheel and admin: their members can act as root anyway. Homebrew's
    /// folder is writable by admins.
    const TRUSTED_GROUPS: [u32; 2] = [0, 80];
    path.metadata().is_ok_and(|info| {
        (info.uid() == 0 || info.uid() == rustix::process::getuid().as_raw())
            && info.mode() & 0o002 == 0
            && (info.mode() & 0o020 == 0 || TRUSTED_GROUPS.contains(&info.gid()))
    })
}

#[cfg(not(unix))]
fn only_ours(_: &Path) -> bool {
    false
}

#[cfg(unix)]
fn can_run(path: &Path) -> bool {
    rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

#[cfg(not(unix))]
fn can_run(_: &Path) -> bool {
    false
}

/// A trusted program and the environment it gets. Every command of a tool is
/// run with the one that was found.
#[derive(Debug, Clone)]
pub struct Program {
    path: PathBuf,
    env: Vec<(OsString, OsString)>,
    home: PathBuf,
}

impl Program {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Runs in the home folder, so it reads no project's settings, and stops
    /// when its handle is dropped.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.path);
        command
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.home);
        command.stdin(Stdio::null()).kill_on_drop(true);
        command
    }

    /// What the command printed. `None`: it did not start, or did not end in
    /// time; then what it started is stopped too.
    pub async fn run(&self, args: &[&str], limit: Duration) -> Option<Output> {
        let mut command = self.command();
        command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.stdin(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command.spawn().ok()?;
        // Nobody writes to it. Its end would be an answer to whoever asks.
        let _input = child.stdin.take();
        let mut group = Group(child.id());
        let output = tokio::time::timeout(limit, child.wait_with_output()).await.ok()?.ok();
        group.0 = None;
        output
    }
}

/// A running command and what it started: stopped together, also when the
/// caller stops waiting.
struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(leader) = self.0.and_then(|id| rustix::process::Pid::from_raw(id.cast_signed())) {
            let _ = rustix::process::kill_process_group(leader, rustix::process::Signal::KILL);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{env, script};
    use futures_util::FutureExt;
    use std::fs::{Permissions, create_dir_all, set_permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tempfile::TempDir;

    fn home() -> TempDir {
        tempfile::tempdir().unwrap()
    }

    fn mode(path: &Path, bits: u32) {
        set_permissions(path, Permissions::from_mode(bits)).unwrap();
    }

    fn found(programs: &Programs, name: &str) -> Option<PathBuf> {
        programs.find(name, None).map(|p| p.path)
    }

    #[test]
    fn the_usual_folders_come_before_path() {
        let home = home();
        let at = |folder: &str| script(&home.path().join(folder), "tool-of-ours", "");
        let path = at("elsewhere");
        let vars = env(&[
            ("HOME", home.path().to_str().unwrap()),
            ("PATH", path.parent().unwrap().to_str().unwrap()),
        ]);
        assert_eq!(found(&Programs::new(&vars), "tool-of-ours"), Some(path));
        // Each of these is searched before the one above it here.
        for folder in [
            ".nvm/versions/node/v18.0.0/bin",
            ".nvm/versions/node/v20.0.0/bin",
            ".cargo/bin",
            ".local/bin",
        ] {
            let usual = at(folder);
            assert_eq!(found(&Programs::new(&vars), "tool-of-ours"), Some(usual));
        }
    }

    #[test]
    fn a_relative_or_current_path_folder_is_never_searched() {
        let here = std::env::current_dir().unwrap();
        for path in ["", ".:bin", here.to_str().unwrap()] {
            let programs = Programs::only(&env(&[("PATH", path)]), vec![]);
            assert_eq!(programs.on_path().count(), 0, "{path:?}");
        }
        let programs = Programs::only(&env(&[("PATH", ":bin:/usr/bin")]), vec![]);
        assert_eq!(programs.on_path().collect::<Vec<_>>(), [Path::new("/usr/bin")]);
    }

    #[test]
    fn a_program_others_can_replace_is_refused() {
        let home = home();
        let bin = home.path().join("bin");
        let tool = script(&bin, "tool", "");
        let programs = Programs::only(&env(&[]), vec![bin.clone()]);
        assert_eq!(found(&programs, "tool"), Some(tool.clone()));
        for (path, unsafe_mode) in [
            (&tool, 0o757),
            (&tool, 0o775),
            (&tool, 0o644),
            (&bin, 0o777),
            (&bin, 0o775),
        ] {
            mode(path, unsafe_mode);
            assert_eq!(found(&programs, "tool"), None, "{path:?} {unsafe_mode:o}");
            mode(path, 0o755);
        }
        // A link is as safe as what it points to.
        let links = home.path().join("links");
        create_dir_all(&links).unwrap();
        symlink(&tool, links.join("tool")).unwrap();
        let linked = Programs::only(&env(&[]), vec![links.clone()]);
        assert_eq!(found(&linked, "tool"), Some(links.join("tool")));
        mode(&bin, 0o777);
        assert_eq!(found(&linked, "tool"), None);
    }

    #[test]
    fn a_chosen_path_is_the_only_one_tried() {
        let home = home();
        let tool = script(&home.path().join("bin"), "tool", "");
        let vars = env(&[("HOME", home.path().to_str().unwrap())]);
        let programs = Programs::only(&vars, vec![home.path().join("bin")]);
        let chosen = |path: &str| programs.find("tool", Some(path)).map(|p| p.path);
        assert_eq!(chosen(tool.to_str().unwrap()), Some(tool.clone()));
        assert_eq!(chosen("~/bin/tool"), Some(tool.clone()));
        assert_eq!(chosen("  "), Some(tool.clone()), "blank is not a choice");
        // Relative, although it leads there from the folder this test runs in.
        let up = std::env::current_dir().unwrap().components().count() - 1;
        let relative = "../".repeat(up) + tool.to_str().unwrap().trim_start_matches('/');
        assert!(Path::new(&relative).exists());
        for refused in [&relative, "/nonexistent/tool", home.path().to_str().unwrap()] {
            assert_eq!(chosen(refused), None, "{refused}");
        }
    }

    #[tokio::test]
    async fn it_gets_its_settings_and_never_a_key() {
        let home = home();
        script(&home.path().join("bin"), "tool", "env; pwd");
        let open_to_all = home.path().join("open-to-all");
        create_dir_all(&open_to_all).unwrap();
        mode(&open_to_all, 0o777);
        let secret = "sk-test-not-real";
        let vars = env(&[
            ("HOME", home.path().to_str().unwrap()),
            ("PATH", "/evil"),
            ("LC_ALL", "C"),
            ("CLAUDE_CONFIG_DIR", "/x"),
            ("ANTHROPIC_API_KEY", secret),
            ("OPENAI_API_KEY", secret),
            ("FREEFALL_BRAIN_TOKEN", secret),
        ]);
        let tool = Programs::only(&vars, vec![home.path().join("bin"), open_to_all])
            .find("tool", None)
            .unwrap();
        let output = tool.run(&[], Duration::from_secs(10)).await.unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        // Cargo's variables stand for whatever the brain itself was started with.
        for kept_from_it in [secret, "/evil", "open-to-all", "CARGO_"] {
            assert!(!text.contains(kept_from_it), "{text}");
        }
        let path = format!("PATH={}/bin:", home.path().display());
        for line in ["LC_ALL=C", "CLAUDE_CONFIG_DIR=/x"] {
            assert!(text.lines().any(|l| l == line), "{line} in {text}");
        }
        assert!(
            text.lines().any(|l| l.starts_with(&path) && l.contains("/usr/bin")),
            "{text}"
        );
        assert!(
            text.trim_end().ends_with(home.path().to_str().unwrap()),
            "runs in the home folder: {text}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_that_hangs_is_stopped_with_what_it_started() {
        let home = home();
        let pid = home.path().join("pid");
        script(
            &home.path().join("bin"),
            "tool",
            &format!("sleep 60 & echo $! > {}.new; mv {0}.new {0}; wait", pid.display()),
        );
        let tool = Programs::only(&env(&[]), vec![home.path().join("bin")])
            .find("tool", None)
            .unwrap();
        let run = tool.run(&[], Duration::from_secs(5));
        tokio::pin!(run);
        // The paused clock runs out as soon as the program only waits, so let
        // it get to its child first.
        while !pid.exists() {
            assert!((&mut run).now_or_never().is_none());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(run.await.is_none());
        let child = std::fs::read_to_string(pid).unwrap().trim().parse().unwrap();
        let child = rustix::process::Pid::from_raw(child).unwrap();
        for _ in 0..500 {
            if rustix::process::test_kill_process(child).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the command's own child still runs");
    }
}
