//! Reduces one harness session's [`HarnessEvent`]s into an agent tree.

use crate::harness::{AgentRef, Harness, HarnessEvent, Outcome, Ts};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

pub const ROOT: &str = "root";
const RECENT_CAP: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Working,
    Blocked,
    Idle,
    /// Finished, not yet looked at (herdr's meaning for roots; plain "finished" for subagents).
    Done,
    Failed,
    Cancelled,
    Unknown,
}

impl Status {
    fn from_outcome(o: Outcome) -> Self {
        match o {
            Outcome::Done => Status::Done,
            Outcome::Failed => Status::Failed,
            Outcome::Cancelled => Status::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Tool,
    Message,
    Spawn,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Activity {
    pub at: Option<Ts>,
    pub kind: ActivityKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip)]
    pub call_id: Option<String>,
    /// For tools: `None` while running, then success/failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Stats {
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    /// Harness-reported total for a finished subagent, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip)]
    pub parent: Option<String>,
    #[serde(skip)]
    pub children: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub background: bool,
    /// Set once the harness reports an outcome.
    #[serde(skip)]
    pub outcome: Option<Outcome>,
    pub blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_at: Option<Ts>,
    pub updated_at: Option<Ts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Ts>,
    /// The running tool call, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<Activity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
    /// The subagent's task, as given by its parent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The subagent's final report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    pub stats: Stats,
    #[serde(skip)]
    pub recent: VecDeque<Activity>,
    #[serde(skip)]
    open_calls: Vec<String>,
}

impl Node {
    fn new(key: &str, parent: Option<&str>) -> Self {
        Self {
            key: key.to_string(),
            agent_id: None,
            parent: parent.map(String::from),
            children: Vec::new(),
            agent_type: None,
            description: None,
            model: None,
            background: false,
            outcome: None,
            blocked: false,
            error: None,
            started_at: None,
            updated_at: None,
            finished_at: None,
            current: None,
            last_message: None,
            prompt: None,
            result: None,
            stats: Stats::default(),
            recent: VecDeque::new(),
            open_calls: Vec::new(),
        }
    }

    fn push(&mut self, a: Activity) {
        if self.recent.len() == RECENT_CAP {
            self.recent.pop_front();
        }
        self.recent.push_back(a);
    }

    fn touch(&mut self, at: Option<Ts>) {
        if let Some(at) = at {
            self.started_at.get_or_insert(at);
            if self.updated_at.is_none_or(|u| at > u) {
                self.updated_at = Some(at);
            }
        }
    }

    pub fn has_open_calls(&self) -> bool {
        !self.open_calls.is_empty()
    }

    /// Status for a subagent (roots also consult herdr or the turn state).
    pub fn sub_status(&self) -> Status {
        match self.outcome {
            Some(o) => Status::from_outcome(o),
            None if self.blocked => Status::Blocked,
            None => Status::Working,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub harness: Harness,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub harness_version: Option<String>,
    nodes: HashMap<String, Node>,
    /// Harness agent id → node key.
    alias: HashMap<String, String>,
    /// Tool call id → node key that started it.
    calls: HashMap<String, String>,
    turn_open: bool,
    /// Response ids whose usage was already counted.
    seen_usage: std::collections::HashSet<String>,
    /// Prompts seen before their subagent was created (Copilot order).
    pending_prompts: HashMap<String, String>,
    pub ignored_events: u64,
}

impl Session {
    pub fn new(harness: Harness) -> Self {
        let mut nodes = HashMap::new();
        nodes.insert(ROOT.to_string(), Node::new(ROOT, None));
        Self {
            harness,
            title: None,
            cwd: None,
            harness_version: None,
            nodes,
            alias: HashMap::new(),
            calls: HashMap::new(),
            turn_open: false,
            seen_usage: Default::default(),
            pending_prompts: HashMap::new(),
            ignored_events: 0,
        }
    }

    pub fn root(&self) -> &Node {
        &self.nodes[ROOT]
    }

    pub fn node(&self, key: &str) -> Option<&Node> {
        self.nodes.get(key)
    }

    pub fn subagent_count(&self) -> usize {
        self.nodes.len() - 1
    }

    /// Root status derived from the log alone (used when herdr isn't available).
    /// A turn left open for longer than `stale_secs` counts as idle.
    pub fn derived_root_status(&self, now: Ts, stale_secs: i64) -> Status {
        let root = self.root();
        if root.blocked {
            return Status::Blocked;
        }
        let fresh = root
            .updated_at
            .is_some_and(|u| (now - u).num_seconds() < stale_secs);
        if fresh && (self.turn_open || root.has_open_calls()) {
            Status::Working
        } else if root.updated_at.is_some() {
            Status::Idle
        } else {
            Status::Unknown
        }
    }

    pub fn apply_all(&mut self, events: impl IntoIterator<Item = HarnessEvent>) {
        for e in events {
            self.apply(e);
        }
    }

    pub fn apply(&mut self, e: HarnessEvent) {
        use HarnessEvent as E;
        match e {
            E::SessionMeta {
                model,
                cwd,
                version,
                at,
            } => {
                let root = self.nodes.get_mut(ROOT).unwrap();
                root.touch(at);
                if model.is_some() {
                    root.model = model;
                }
                self.cwd = cwd.or(self.cwd.take());
                self.harness_version = version.or(self.harness_version.take());
            }
            E::Title(t) => self.title = Some(t),
            E::Model { agent, model } => {
                let k = self.resolve(&agent);
                self.nodes.get_mut(&k).unwrap().model = Some(model);
            }
            E::TurnStarted { agent, at } => {
                let k = self.resolve(&agent);
                if k == ROOT {
                    self.turn_open = true;
                }
                self.nodes.get_mut(&k).unwrap().touch(at);
            }
            E::TurnEnded { agent, at } => {
                let k = self.resolve(&agent);
                if k == ROOT {
                    self.turn_open = false;
                }
                let n = self.nodes.get_mut(&k).unwrap();
                n.touch(at);
                n.current = None;
            }
            E::ToolStarted {
                agent,
                call_id,
                tool,
                detail,
                at,
            } => {
                let k = self.resolve(&agent);
                self.calls.insert(call_id.clone(), k.clone());
                let n = self.nodes.get_mut(&k).unwrap();
                n.touch(at);
                n.stats.tool_calls += 1;
                n.open_calls.push(call_id.clone());
                let a = Activity {
                    at,
                    kind: ActivityKind::Tool,
                    label: tool,
                    detail,
                    call_id: Some(call_id),
                    ok: None,
                    error: None,
                };
                n.current = Some(a.clone());
                n.push(a);
            }
            E::ToolFinished {
                agent,
                call_id,
                ok,
                error,
                at,
            } => {
                let k = match self.calls.get(&call_id) {
                    Some(k) => k.clone(),
                    None => self.resolve(&agent),
                };
                let n = self.nodes.get_mut(&k).unwrap();
                n.touch(at);
                n.open_calls.retain(|c| c != &call_id);
                if !ok {
                    n.stats.tool_errors += 1;
                }
                if let Some(a) = n
                    .recent
                    .iter_mut()
                    .rev()
                    .find(|a| a.call_id.as_deref() == Some(&call_id))
                {
                    a.ok = Some(ok);
                    a.error = error;
                }
                if n.current.as_ref().and_then(|c| c.call_id.as_deref()) == Some(&call_id) {
                    n.current = None;
                }
            }
            E::SubagentPrompt {
                spawn_call_id,
                text,
            } => match self.nodes.get_mut(&spawn_call_id) {
                Some(n) if spawn_call_id != ROOT => n.prompt = Some(text),
                _ => {
                    self.pending_prompts.insert(spawn_call_id, text);
                }
            },
            E::SubagentResult {
                spawn_call_id,
                text,
            } => match self.nodes.get_mut(&spawn_call_id) {
                Some(n) if spawn_call_id != ROOT => n.result = Some(text),
                _ => self.ignored_events += 1,
            },
            E::Message { agent, text, at } => {
                let k = self.resolve(&agent);
                let n = self.nodes.get_mut(&k).unwrap();
                n.touch(at);
                n.last_message = Some(text.clone());
                n.push(Activity {
                    at,
                    kind: ActivityKind::Message,
                    label: "message".into(),
                    detail: Some(text),
                    call_id: None,
                    ok: None,
                    error: None,
                });
            }
            E::Usage {
                agent,
                message_id,
                input_tokens,
                cache_read_tokens,
                output_tokens,
            } => {
                if let Some(id) = message_id {
                    if !self.seen_usage.insert(id) {
                        return;
                    }
                }
                let k = self.resolve(&agent);
                let s = &mut self.nodes.get_mut(&k).unwrap().stats;
                s.input_tokens += input_tokens;
                s.cache_read_tokens += cache_read_tokens;
                s.output_tokens += output_tokens;
            }
            E::Blocked { agent, blocked } => {
                let k = self.resolve(&agent);
                self.nodes.get_mut(&k).unwrap().blocked = blocked;
            }
            E::SubagentStarted {
                spawn_call_id,
                agent_id,
                spawned_by,
                agent_type,
                description,
                model,
                background,
                at,
            } => self.subagent_started(
                spawn_call_id,
                agent_id,
                spawned_by,
                agent_type,
                description,
                model,
                background,
                at,
            ),
            E::SubagentFinished {
                spawn_call_id,
                agent_id,
                outcome,
                total_tokens,
                tool_calls,
                duration_ms,
                error,
                at,
            } => {
                let key = spawn_call_id
                    .filter(|c| self.nodes.contains_key(c) && c != ROOT)
                    .or_else(|| agent_id.as_ref().and_then(|a| self.alias.get(a).cloned()));
                let Some(key) = key else {
                    // Not a subagent (e.g. an ordinary failed tool call in Claude).
                    self.ignored_events += 1;
                    return;
                };
                let n = self.nodes.get_mut(&key).unwrap();
                n.touch(at);
                // A failure or cancellation is never downgraded to done.
                let keep = matches!(n.outcome, Some(Outcome::Failed | Outcome::Cancelled))
                    && outcome == Outcome::Done;
                if !keep {
                    n.outcome = Some(outcome);
                }
                n.blocked = false;
                n.current = None;
                n.open_calls.clear();
                if at.is_some() {
                    n.finished_at = at;
                }
                if total_tokens.is_some() {
                    n.stats.total_tokens = total_tokens;
                }
                if let Some(t) = tool_calls {
                    n.stats.tool_calls = n.stats.tool_calls.max(t);
                }
                if duration_ms.is_some() {
                    n.stats.duration_ms = duration_ms;
                }
                if error.is_some() {
                    n.error = error;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn subagent_started(
        &mut self,
        key: String,
        agent_id: Option<String>,
        spawned_by: Option<AgentRef>,
        agent_type: Option<String>,
        description: Option<String>,
        model: Option<String>,
        background: Option<bool>,
        at: Option<Ts>,
    ) {
        if key.is_empty() || key == ROOT {
            self.ignored_events += 1;
            return;
        }
        // Activity may have arrived before the spawn: adopt the placeholder.
        if let Some(id) = &agent_id {
            if let Some(old) = self.alias.get(id).cloned().filter(|old| old != &key) {
                self.rekey(&old, &key);
            }
            self.alias.insert(id.clone(), key.clone());
        }
        let is_new = !self.nodes.contains_key(&key);
        if is_new {
            self.nodes.insert(key.clone(), Node::new(&key, Some(ROOT)));
            self.nodes.get_mut(ROOT).unwrap().children.push(key.clone());
        }
        if let Some(by) = &spawned_by {
            let parent = self.resolve(by);
            if parent != key {
                self.reparent(&key, &parent);
            }
            if is_new {
                let label = agent_type.clone().unwrap_or_else(|| "subagent".into());
                let p = self.nodes.get_mut(&parent).unwrap();
                p.touch(at);
                p.push(Activity {
                    at,
                    kind: ActivityKind::Spawn,
                    label,
                    detail: description.clone(),
                    call_id: Some(key.clone()),
                    ok: None,
                    error: None,
                });
            }
        }
        let n = self.nodes.get_mut(&key).unwrap();
        n.touch(at);
        n.agent_id = agent_id.or(n.agent_id.take());
        n.agent_type = agent_type.or(n.agent_type.take());
        n.description = description.or(n.description.take());
        n.model = model.or(n.model.take());
        if let Some(b) = background {
            n.background = b;
        }
        if let Some(p) = self.pending_prompts.remove(&key) {
            n.prompt.get_or_insert(p);
        }
    }

    /// Node key for an agent reference, creating a placeholder for unknown subagents.
    fn resolve(&mut self, agent: &AgentRef) -> String {
        match agent {
            AgentRef::Root => ROOT.to_string(),
            AgentRef::Sub(id) => {
                if let Some(k) = self.alias.get(id) {
                    return k.clone();
                }
                let key = format!("agent:{id}");
                let mut n = Node::new(&key, Some(ROOT));
                n.agent_id = Some(id.clone());
                self.nodes.insert(key.clone(), n);
                self.nodes.get_mut(ROOT).unwrap().children.push(key.clone());
                self.alias.insert(id.clone(), key.clone());
                key
            }
        }
    }

    fn reparent(&mut self, key: &str, parent: &str) {
        // Refuse cycles: `parent` must not be inside `key`'s subtree.
        let mut cur = Some(parent.to_string());
        while let Some(c) = cur {
            if c == key {
                return;
            }
            cur = self.nodes.get(&c).and_then(|n| n.parent.clone());
        }
        let old = self.nodes[key].parent.clone();
        if old.as_deref() == Some(parent) {
            return;
        }
        if let Some(old) = old {
            self.nodes
                .get_mut(&old)
                .unwrap()
                .children
                .retain(|c| c != key);
        }
        self.nodes
            .get_mut(parent)
            .unwrap()
            .children
            .push(key.to_string());
        self.nodes.get_mut(key).unwrap().parent = Some(parent.to_string());
    }

    /// Rename a placeholder node `old` to `new`, merging into `new` if it exists.
    fn rekey(&mut self, old: &str, new: &str) {
        let Some(mut n) = self.nodes.remove(old) else {
            return;
        };
        if let Some(p) = &n.parent {
            if let Some(pn) = self.nodes.get_mut(p) {
                pn.children.retain(|c| c != old);
            }
        }
        for c in &n.children {
            if let Some(cn) = self.nodes.get_mut(c) {
                cn.parent = Some(new.to_string());
            }
        }
        for v in self.alias.values_mut().chain(self.calls.values_mut()) {
            if v == old {
                *v = new.to_string();
            }
        }
        match self.nodes.get_mut(new) {
            Some(existing) => {
                existing.children.append(&mut n.children);
                existing.recent.extend(n.recent);
                existing.open_calls.append(&mut n.open_calls);
                existing.stats.tool_calls += n.stats.tool_calls;
                existing.stats.tool_errors += n.stats.tool_errors;
                existing.stats.input_tokens += n.stats.input_tokens;
                existing.stats.cache_read_tokens += n.stats.cache_read_tokens;
                existing.stats.output_tokens += n.stats.output_tokens;
                existing.current = existing.current.take().or(n.current);
                existing.touch(n.started_at);
                existing.touch(n.updated_at);
            }
            None => {
                n.key = new.to_string();
                let parent = n.parent.clone().unwrap_or_else(|| ROOT.to_string());
                self.nodes.insert(new.to_string(), n);
                self.nodes
                    .get_mut(&parent)
                    .unwrap()
                    .children
                    .push(new.to_string());
            }
        }
    }

    /// Serializable tree for `dump` and tests.
    pub fn tree(&self) -> TreeNode {
        self.tree_from(ROOT, 0)
    }

    fn tree_from(&self, key: &str, depth: usize) -> TreeNode {
        let n = &self.nodes[key];
        TreeNode {
            node: n.clone(),
            status: if key == ROOT {
                None
            } else {
                Some(n.sub_status())
            },
            children: if depth > 32 {
                Vec::new()
            } else {
                n.children
                    .iter()
                    .map(|c| self.tree_from(c, depth + 1))
                    .collect()
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    #[serde(flatten)]
    pub node: Node,
    /// Subagent status; `None` for the root (its status needs herdr or a clock).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    pub children: Vec<TreeNode>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::HarnessEvent as E;

    fn started(call: &str, id: Option<&str>, by: Option<AgentRef>) -> E {
        E::SubagentStarted {
            spawn_call_id: call.into(),
            agent_id: id.map(String::from),
            spawned_by: by,
            agent_type: Some("Explore".into()),
            description: Some("d".into()),
            model: None,
            background: None,
            at: None,
        }
    }

    fn finished(call: Option<&str>, id: Option<&str>, o: Outcome) -> E {
        E::SubagentFinished {
            spawn_call_id: call.map(String::from),
            agent_id: id.map(String::from),
            outcome: o,
            total_tokens: None,
            tool_calls: None,
            duration_ms: None,
            error: None,
            at: None,
        }
    }

    fn tool(agent: AgentRef, call: &str) -> E {
        E::ToolStarted {
            agent,
            call_id: call.into(),
            tool: "Read".into(),
            detail: None,
            at: None,
        }
    }

    #[test]
    fn activity_before_spawn_is_adopted() {
        let mut s = Session::new(Harness::ClaudeCode);
        s.apply(tool(AgentRef::Sub("a1".into()), "c1"));
        assert_eq!(s.subagent_count(), 1);
        s.apply(started("spawn1", Some("a1"), Some(AgentRef::Root)));
        assert_eq!(s.subagent_count(), 1, "placeholder merged, not duplicated");
        let n = s.node("spawn1").unwrap();
        assert_eq!(n.stats.tool_calls, 1);
        assert_eq!(n.current.as_ref().unwrap().label, "Read");
        assert!(s.node("agent:a1").is_none());
        assert_eq!(s.root().children, vec!["spawn1"]);
    }

    #[test]
    fn prompt_before_spawn_and_result_after() {
        let mut s = Session::new(Harness::CopilotCli);
        s.apply(E::SubagentPrompt {
            spawn_call_id: "c2".into(),
            text: "look".into(),
        });
        s.apply(started("c2", Some("sub-a"), Some(AgentRef::Root)));
        s.apply(E::SubagentResult {
            spawn_call_id: "c2".into(),
            text: "found".into(),
        });
        let n = s.node("c2").unwrap();
        assert_eq!(n.prompt.as_deref(), Some("look"));
        assert_eq!(n.result.as_deref(), Some("found"));
        // Results for ordinary tool calls are dropped.
        s.apply(E::SubagentResult {
            spawn_call_id: "view-1".into(),
            text: "file".into(),
        });
        assert_eq!(s.subagent_count(), 1);
    }

    #[test]
    fn nested_subagents() {
        let mut s = Session::new(Harness::CopilotCli);
        s.apply(started("c2", Some("sub-a"), Some(AgentRef::Root)));
        s.apply(started(
            "c5",
            Some("sub-c"),
            Some(AgentRef::Sub("sub-a".into())),
        ));
        let t = s.tree();
        assert_eq!(t.children.len(), 1);
        assert_eq!(t.children[0].children[0].node.key, "c5");
    }

    #[test]
    fn failure_is_not_downgraded_by_later_done() {
        let mut s = Session::new(Harness::ClaudeCode);
        s.apply(started("t1", None, Some(AgentRef::Root)));
        s.apply(finished(Some("t1"), None, Outcome::Failed));
        s.apply(finished(Some("t1"), Some("a"), Outcome::Done));
        assert_eq!(s.node("t1").unwrap().sub_status(), Status::Failed);
    }

    #[test]
    fn finishing_an_unknown_call_is_ignored() {
        let mut s = Session::new(Harness::ClaudeCode);
        s.apply(finished(Some("not-a-subagent"), None, Outcome::Failed));
        assert_eq!(s.subagent_count(), 0);
        assert_eq!(s.ignored_events, 1);
    }

    #[test]
    fn blocked_then_finished() {
        let mut s = Session::new(Harness::CopilotCli);
        s.apply(started("c4", Some("sub-b"), Some(AgentRef::Root)));
        s.apply(E::Blocked {
            agent: AgentRef::Sub("sub-b".into()),
            blocked: true,
        });
        assert_eq!(s.node("c4").unwrap().sub_status(), Status::Blocked);
        s.apply(finished(Some("c4"), None, Outcome::Done));
        assert_eq!(s.node("c4").unwrap().sub_status(), Status::Done);
    }

    #[test]
    fn reparent_refuses_cycles() {
        let mut s = Session::new(Harness::CopilotCli);
        s.apply(started("a", Some("A"), Some(AgentRef::Root)));
        s.apply(started("b", Some("B"), Some(AgentRef::Sub("A".into()))));
        // Bogus: claim A was spawned by B.
        s.apply(started("a", Some("A"), Some(AgentRef::Sub("B".into()))));
        assert_eq!(s.node("a").unwrap().parent.as_deref(), Some(ROOT));
    }

    #[test]
    fn root_status_from_turns() {
        use chrono::TimeZone;
        let t0 = chrono::Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut s = Session::new(Harness::ClaudeCode);
        assert_eq!(s.derived_root_status(t0, 300), Status::Unknown);
        s.apply(E::TurnStarted {
            agent: AgentRef::Root,
            at: Some(t0),
        });
        assert_eq!(s.derived_root_status(t0, 300), Status::Working);
        let later = t0 + chrono::Duration::seconds(301);
        assert_eq!(s.derived_root_status(later, 300), Status::Idle, "stale");
        s.apply(E::TurnEnded {
            agent: AgentRef::Root,
            at: Some(t0),
        });
        assert_eq!(s.derived_root_status(t0, 300), Status::Idle);
    }
}
