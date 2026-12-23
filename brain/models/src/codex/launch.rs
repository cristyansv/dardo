//! The command line of a Codex that can only talk. Every tool, app, plugin
//! and MCP server it could turn on is off, or it is not run.

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use freefall_kernel::ModelError;
use regex::Regex;
use serde_json::Value;

use crate::program::Program;

const LIMIT: Duration = Duration::from_secs(15);

/// The models of today bring a tool to start other agents, which no
/// `--disable` turns off. A Codex older than 0.145, of July 2026, does not know
/// this setting and is not run: what a ChatGPT plan has today needs a newer one.
const NO_AGENTS: [&str; 2] = ["-c", "agents.enabled=false"];
/// Turned off when this version has them: Codex does not start with a
/// `--disable` it does not know.
const FEATURES: [&str; 24] = [
    SHELL,
    "unified_exec",
    "apps",
    "plugins",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "in_app_browser",
    "image_generation",
    "view_image",
    "multi_agent",
    "multi_agent_v2",
    "memories",
    "config_tools",
    "multi_env_copy_file",
    "hooks",
    "goals",
    "sleep_tool",
    "tool_suggest",
    "web_search_request",
    "web_search_cached",
    "standalone_web_search",
    "skill_mcp_dependency_install",
    "request_permissions_tool",
];
/// A Codex that cannot turn this off is not run.
const SHELL: &str = "shell_tool";

#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub args: Vec<String>,
    /// The user's MCP servers, all turned off.
    pub servers_off: Vec<String>,
}

impl Launch {
    pub async fn locked_down(codex: &Program) -> Result<Launch, ModelError> {
        let known = features(codex).await;
        if !known.contains(SHELL) {
            return Err(ModelError::other(
                "this Codex CLI cannot turn off all its tools, so Freefall will not run it. Update Codex (`codex \
                 --version`) and try again.",
            ));
        }
        let switches = FEATURES.iter().filter(|f| known.contains(**f));
        let switches = switches.flat_map(|f| ["--disable", *f]);
        let off: Vec<&str> = NO_AGENTS.into_iter().chain(switches).collect();
        let servers_off = mcp_servers(codex, &off)
            .await
            .ok_or_else(|| ModelError::other("could not list Codex MCP servers, so Freefall cannot turn them off"))?;
        let mut args = vec!["app-server".to_owned()];
        args.extend(off.iter().map(|&a| a.to_owned()));
        args.extend(["-c".into(), "web_search=\"disabled\"".into()]);
        for name in &servers_off {
            args.extend(["-c".into(), turned_off(name)?]);
        }
        Ok(Launch { args, servers_off })
    }
}

async fn features(codex: &Program) -> HashSet<String> {
    let args = [&NO_AGENTS[..], &["features", "list"]].concat();
    let output = codex.run(&args, LIMIT).await.filter(|o| o.status.success());
    let text = output
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// Every server in the user's settings, those that are off too: only our own
/// override proves it. `None` when the list cannot be read in full. It is
/// asked with the same tools off, since the servers of a plugin are gone
/// then, and Codex does not start with an override for one it does not have.
async fn mcp_servers(codex: &Program, off: &[&str]) -> Option<Vec<String>> {
    let args = [off, &["mcp", "list", "--json"]].concat();
    let output = codex.run(&args, LIMIT).await.filter(|o| o.status.success())?;
    names(&output.stdout)
}

fn names(json: &[u8]) -> Option<Vec<String>> {
    let servers: Vec<Value> = serde_json::from_slice(json).ok()?;
    servers
        .iter()
        .map(|s| s["name"].as_str().filter(|n| !n.is_empty()).map(str::to_owned))
        .collect()
}

fn turned_off(server: &str) -> Result<String, ModelError> {
    static BARE_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[A-Za-z0-9_-]+$").expect("a constant"));
    if BARE_KEY.is_match(server) {
        return Ok(format!("mcp_servers.{server}.enabled=false"));
    }
    Err(ModelError::other(format!(
        "cannot turn off the Codex MCP server {server:?} for Freefall; rename or disable it in ~/.codex/config.toml"
    )))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Stub;

    async fn launch(settings: &str) -> (Result<Launch, String>, Stub) {
        let stub = Stub::codex("");
        stub.set(settings);
        let codex = super::super::find(&stub.env(), "").unwrap();
        (Launch::locked_down(&codex).await.map_err(|e| e.to_string()), stub)
    }

    #[tokio::test]
    async fn turns_off_every_tool_and_server_it_has() {
        let (launch, stub) = launch("").await;
        let launch = launch.unwrap();
        // "fast_mode" is no tool, and the plugin's server is gone with the plugins.
        let expected = "app-server -c agents.enabled=false --disable shell_tool --disable plugins \
                        --disable web_search_request -c web_search=\"disabled\" -c mcp_servers.demo-server.enabled=false \
                        -c mcp_servers.already_off.enabled=false";
        assert_eq!(launch.args.join(" "), expected);
        assert_eq!(launch.servers_off, ["demo-server", "already_off"]);
        let list = "-c agents.enabled=false --disable shell_tool --disable plugins --disable web_search_request \
                    mcp list --json";
        assert_eq!(stub.seen("runs"), ["-c agents.enabled=false features list", list]);
    }

    #[tokio::test]
    async fn a_codex_that_cannot_be_locked_down_is_refused() {
        let unreadable = "could not list Codex MCP servers, so Freefall cannot turn them off";
        let old = "this Codex CLI cannot turn off all its tools, so Freefall will not run it. Update Codex";
        for (settings, expected) in [
            ("features='plugins stable true'", old),
            // As one does that does not know the setting.
            ("features_fail=1", old),
            ("servers='Name  Command'", unreadable),
            ("servers_fail=1", unreadable),
            (
                r#"servers='[{"name": "my.server"}]'"#,
                r#"cannot turn off the Codex MCP server "my.server" for Freefall"#,
            ),
        ] {
            let error = launch(settings).await.0.unwrap_err();
            assert!(error.starts_with(expected), "{settings}: {error}");
        }
    }

    #[test]
    fn a_server_without_a_name_makes_the_list_unreadable() {
        for json in [
            "",
            "{}",
            r#"{"name": "x"}"#,
            r#"[{"enabled": true}]"#,
            r#"[{"name": 3}]"#,
            r#"["x"]"#,
        ] {
            assert_eq!(names(json.as_bytes()), None, "{json}");
        }
        assert_eq!(names(b"[]"), Some(vec![]));
    }
}
