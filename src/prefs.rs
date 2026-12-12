//! UI preferences persisted in `HERDR_PLUGIN_STATE_DIR/state.json`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub hide_done: bool,
}

pub fn file(state_dir: &str) -> PathBuf {
    Path::new(state_dir).join("state.json")
}

/// Missing or unreadable files give defaults: prefs are never worth failing over.
pub fn load(path: &Path) -> Prefs {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, prefs: &Prefs) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(prefs) {
        // Write then rename so a crash never leaves a half-written file.
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("am-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = file(dir.to_str().unwrap());
        assert_eq!(load(&p), Prefs::default());
        save(&p, &Prefs { hide_done: true });
        assert!(load(&p).hide_done);
        std::fs::write(&p, "{garbage").unwrap();
        assert_eq!(load(&p), Prefs::default());
    }
}
