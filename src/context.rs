//! Runtime context herdr injects into plugin commands.
//!
//! See herdr docs "Plugins > Commands and environment". All fields are
//! optional so the binary also runs standalone, outside herdr.

use serde::Serialize;
use std::env;

#[derive(Debug, Clone, Default, Serialize)]
pub struct HerdrContext {
    /// `HERDR_ENV=1` when launched by herdr.
    pub in_herdr: bool,
    pub plugin_id: Option<String>,
    pub entrypoint_id: Option<String>,
    pub socket_path: Option<String>,
    pub bin_path: Option<String>,
    pub workspace_id: Option<String>,
    pub tab_id: Option<String>,
    pub pane_id: Option<String>,
    pub state_dir: Option<String>,
    pub config_dir: Option<String>,
    /// Parsed `HERDR_PLUGIN_CONTEXT_JSON` (herdr `PluginInvocationContext`).
    pub context_json: Option<serde_json::Value>,
}

impl HerdrContext {
    /// The pane that was focused when the dashboard was opened: our
    /// initial "main agent".
    pub fn focused_pane_id(&self) -> Option<&str> {
        self.context_json.as_ref()?.get("focused_pane_id")?.as_str()
    }

    pub fn from_env() -> Self {
        Self::from_lookup(|k| env::var(k).ok())
    }

    /// Build from any key lookup so tests don't touch the process env.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let non_empty = |k: &str| get(k).filter(|v| !v.is_empty());
        Self {
            in_herdr: get("HERDR_ENV").as_deref() == Some("1"),
            plugin_id: non_empty("HERDR_PLUGIN_ID"),
            entrypoint_id: non_empty("HERDR_PLUGIN_ENTRYPOINT_ID"),
            socket_path: non_empty("HERDR_SOCKET_PATH"),
            bin_path: non_empty("HERDR_BIN_PATH"),
            workspace_id: non_empty("HERDR_WORKSPACE_ID"),
            tab_id: non_empty("HERDR_TAB_ID"),
            pane_id: non_empty("HERDR_PANE_ID"),
            state_dir: non_empty("HERDR_PLUGIN_STATE_DIR"),
            config_dir: non_empty("HERDR_PLUGIN_CONFIG_DIR"),
            context_json: non_empty("HERDR_PLUGIN_CONTEXT_JSON")
                .and_then(|s| serde_json::from_str(&s).ok()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn standalone_when_env_missing() {
        let ctx = HerdrContext::from_lookup(|_| None);
        assert!(!ctx.in_herdr);
        assert!(ctx.pane_id.is_none());
    }

    #[test]
    fn reads_herdr_env() {
        let env: HashMap<&str, &str> = HashMap::from([
            ("HERDR_ENV", "1"),
            ("HERDR_PLUGIN_ID", "m3-welch.agent-monitor"),
            ("HERDR_PANE_ID", "w1:p3"),
            (
                "HERDR_PLUGIN_CONTEXT_JSON",
                r#"{"workspace_id":"w1","focused_pane_id":"w1:p1"}"#,
            ),
            ("HERDR_TAB_ID", ""),
        ]);
        let ctx = HerdrContext::from_lookup(|k| env.get(k).map(|v| v.to_string()));
        assert!(ctx.in_herdr);
        assert_eq!(ctx.plugin_id.as_deref(), Some("m3-welch.agent-monitor"));
        assert_eq!(ctx.pane_id.as_deref(), Some("w1:p3"));
        assert!(ctx.tab_id.is_none(), "empty values are treated as missing");
        assert_eq!(ctx.focused_pane_id(), Some("w1:p1"));
        assert_eq!(ctx.context_json.unwrap()["workspace_id"], "w1");
    }
}
