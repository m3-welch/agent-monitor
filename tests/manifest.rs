//! Validates herdr-plugin.toml against the rules in herdr's plugin docs
//! (docs/preview/website/src/content/docs/plugins.mdx, herdr 0.9.5), so CI
//! catches manifest mistakes without needing a herdr binary.

use std::{fs, path::Path};
use toml::Value;

fn manifest() -> Value {
    let text = fs::read_to_string("herdr-plugin.toml").expect("manifest at repo root");
    toml::from_str(&text).expect("manifest is valid TOML")
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string field `{key}`"))
}

fn argv(v: &Value) -> Vec<String> {
    v.get("command")
        .and_then(Value::as_array)
        .expect("command must be an argv array")
        .iter()
        .map(|s| s.as_str().expect("argv entries are strings").to_string())
        .collect()
}

#[test]
fn required_top_level_fields() {
    let m = manifest();
    for key in ["id", "name", "version", "min_herdr_version"] {
        assert!(!str_field(&m, key).is_empty(), "`{key}` must not be empty");
    }
}

#[test]
fn plugin_id_charset() {
    let id = str_field(&manifest(), "id").to_string();
    assert!(
        id.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".:_-".contains(c)),
        "plugin id may use ASCII letters, digits, dot, colon, underscore, hyphen: {id}"
    );
}

#[test]
fn version_matches_cargo() {
    let cargo: Value = toml::from_str(&fs::read_to_string("Cargo.toml").unwrap()).unwrap();
    assert_eq!(
        str_field(&manifest(), "version"),
        cargo["package"]["version"].as_str().unwrap(),
        "herdr-plugin.toml and Cargo.toml versions must match"
    );
}

#[test]
fn platforms_are_known() {
    let m = manifest();
    let platforms = m["platforms"]
        .as_array()
        .expect("declare top-level platforms");
    for p in platforms {
        assert!(matches!(p.as_str(), Some("linux" | "macos" | "windows")));
    }
}

#[test]
fn entrypoint_ids_are_local_and_unique() {
    let m = manifest();
    for table in ["actions", "panes", "link_handlers"] {
        let Some(items) = m.get(table).and_then(Value::as_array) else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        for item in items {
            let id = str_field(item, "id");
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c)),
                "{table} id `{id}`: letters, digits, colon, underscore, hyphen; no dots"
            );
            assert!(seen.insert(id.to_string()), "duplicate {table} id `{id}`");
        }
    }
}

#[test]
fn panes_are_well_formed() {
    let m = manifest();
    let panes = m["panes"].as_array().expect("at least one pane");
    assert!(!panes.is_empty());
    for pane in panes {
        let placement = pane
            .get("placement")
            .and_then(Value::as_str)
            .unwrap_or("overlay");
        assert!(
            ["overlay", "popup", "split", "tab", "zoomed"].contains(&placement),
            "unknown placement `{placement}`"
        );
        if placement != "popup" {
            assert!(pane.get("width").is_none() && pane.get("height").is_none());
        }
        assert!(!argv(pane).is_empty());
    }
}

#[test]
fn build_and_run_paths_exist() {
    let m = manifest();
    for b in m["build"].as_array().expect("build steps") {
        let cmd = argv(b);
        if cmd[0] == "sh" {
            assert!(
                Path::new(&cmd[1]).is_file(),
                "build script {} missing",
                cmd[1]
            );
        }
    }
    // Pane commands run from the plugin root; the build step must produce them.
    let install = fs::read_to_string("scripts/install.sh").unwrap();
    for pane in m["panes"].as_array().unwrap() {
        let exe = argv(pane)[0].trim_start_matches("./").to_string();
        assert!(
            install.contains(&exe),
            "scripts/install.sh must produce `{exe}`"
        );
    }
}
