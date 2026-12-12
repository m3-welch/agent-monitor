//! Guards the committed harness fixtures: every line parses, and the links
//! the adapters will rely on actually hold. See docs/formats/.

use serde_json::Value;
use std::{collections::HashSet, fs, path::Path};

fn jsonl(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .enumerate()
        .map(|(i, l)| serde_json::from_str(l).unwrap_or_else(|e| panic!("{path:?}:{}: {e}", i + 1)))
        .collect()
}

const CLAUDE: &str = "tests/fixtures/claude/foreground-subagent";
const CLAUDE_SESSION: &str = "364b3963-edea-5377-9f63-9fe0cdeb04e0";

#[test]
fn claude_subagent_meta_links_to_parent_spawn() {
    let main = jsonl(&Path::new(CLAUDE).join(format!("{CLAUDE_SESSION}.jsonl")));
    let spawn_ids: HashSet<String> = main
        .iter()
        .filter_map(|r| r.pointer("/message/content")?.as_array())
        .flatten()
        .filter(|b| b["type"] == "tool_use" && (b["name"] == "Agent" || b["name"] == "Task"))
        .map(|b| b["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !spawn_ids.is_empty(),
        "fixture should contain a subagent spawn"
    );

    let dir = Path::new(CLAUDE).join(CLAUDE_SESSION).join("subagents");
    let mut metas = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if let Some(agent_id) = name
            .strip_prefix("agent-")
            .and_then(|s| s.strip_suffix(".meta.json"))
        {
            metas += 1;
            let meta: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            let tool_use_id = meta["toolUseId"].as_str().unwrap();
            assert!(
                spawn_ids.contains(tool_use_id),
                "meta toolUseId has no spawn"
            );

            // Every record in the subagent transcript carries its agentId.
            for r in jsonl(&dir.join(format!("agent-{agent_id}.jsonl"))) {
                if r.get("uuid").is_some() {
                    assert_eq!(r["agentId"], agent_id);
                }
            }

            // The parent's tool_result for the spawn reports completion.
            let result = main
                .iter()
                .find(|r| {
                    r.pointer("/toolUseResult/agentId").and_then(Value::as_str) == Some(agent_id)
                })
                .expect("parent records the subagent result");
            assert_eq!(result["toolUseResult"]["status"], "completed");
        }
    }
    assert_eq!(metas, 1);
}

#[test]
fn copilot_subagents_start_and_end() {
    let events = jsonl(Path::new(
        "tests/fixtures/copilot/schema-derived/5b0c7e2a-0000-4000-8000-000000000001/events.jsonl",
    ));
    let mut prev: Option<String> = None;
    for e in &events {
        for key in ["id", "timestamp", "type", "data"] {
            assert!(e.get(key).is_some(), "event missing `{key}`: {e}");
        }
        // parentId is the chronologically previous event.
        assert_eq!(e["parentId"].as_str().map(String::from), prev);
        prev = Some(e["id"].as_str().unwrap().to_string());
    }

    let started: HashSet<&str> = events
        .iter()
        .filter(|e| e["type"] == "subagent.started")
        .map(|e| e["data"]["toolCallId"].as_str().unwrap())
        .collect();
    let ended: HashSet<&str> = events
        .iter()
        .filter(|e| {
            matches!(
                e["type"].as_str(),
                Some("subagent.completed" | "subagent.failed")
            )
        })
        .map(|e| e["data"]["toolCallId"].as_str().unwrap())
        .collect();
    assert_eq!(started.len(), 3);
    assert_eq!(started, ended);
}
