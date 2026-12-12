//! Dashboard state and input handling. Pure: no terminal, no I/O. Things
//! that need I/O (focusing a herdr pane) are queued as [`Effect`]s for the
//! main loop.

use crate::monitor::{RootSnapshot, Snapshot};
use crate::session::{Node, Status, TreeNode};
use crate::ui::layout::Tier;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Up,
    Down,
    Top,
    Bottom,
    PageUp,
    PageDown,
    ToggleHideDone,
    NextMain,
    PrevMain,
    SwitchFocus,
    Open,
    Back,
    TogglePrompt,
    ToggleResult,
    ToggleFollow,
    ToggleAgents,
    JumpToPane,
    Help,
}

/// What the screen is showing; keys mean different things in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dashboard,
    Detail,
    /// Every root agent herdr knows about; pick one as the main agent.
    Agents,
    Help,
}

/// Map a key to an action in the given mode.
pub fn action_for(key: KeyEvent, mode: Mode) -> Option<Action> {
    use Mode::*;
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Some(Action::Quit);
    }
    if mode == Help {
        // Any key closes help, except quit.
        return Some(match key.code {
            KeyCode::Char('q') => Action::Quit,
            _ => Action::Back,
        });
    }
    Some(match key.code {
        KeyCode::Char('q') => Action::Quit,
        KeyCode::Char('?') => Action::Help,
        KeyCode::Char('o') => Action::JumpToPane,
        KeyCode::Char('a') | KeyCode::Char('m') => Action::ToggleAgents,
        KeyCode::Esc | KeyCode::Backspace if mode != Dashboard => Action::Back,
        KeyCode::Esc => Action::Quit,
        KeyCode::Up | KeyCode::Char('k') => Action::Up,
        KeyCode::Down | KeyCode::Char('j') => Action::Down,
        KeyCode::Home | KeyCode::Char('g') => Action::Top,
        KeyCode::End | KeyCode::Char('G') => Action::Bottom,
        KeyCode::PageUp => Action::PageUp,
        KeyCode::PageDown => Action::PageDown,
        KeyCode::Enter if mode != Detail => Action::Open,
        KeyCode::Char('h') if mode != Agents => Action::ToggleHideDone,
        KeyCode::Char(']') if mode != Agents => Action::NextMain,
        KeyCode::Char('[') if mode != Agents => Action::PrevMain,
        KeyCode::Char('p') if mode == Detail => Action::TogglePrompt,
        KeyCode::Char('r') if mode == Detail => Action::ToggleResult,
        KeyCode::Tab | KeyCode::BackTab if mode == Dashboard => Action::SwitchFocus,
        KeyCode::Char('f') if mode == Dashboard => Action::ToggleFollow,
        _ => return None,
    })
}

/// Side effects for the main loop to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Ask herdr to focus this pane (`agent.focus`).
    FocusPane(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Focus {
    Main,
    #[default]
    Subagents,
}

/// The detail view's state.
#[derive(Debug, Default)]
pub struct Detail {
    /// Subagent key, or `None` for the main agent.
    pub target: Option<String>,
    /// Timeline scroll, counted in lines up from the bottom; 0 follows new activity.
    pub from_bottom: usize,
    pub show_prompt: bool,
    pub show_result: bool,
    /// Written by the renderer: the furthest the timeline can scroll and the
    /// visible page height, so key handling can clamp without a terminal.
    pub max_scroll: Cell<usize>,
    pub page: Cell<usize>,
}

impl Detail {
    pub fn following(&self) -> bool {
        self.from_bottom == 0
    }
}

/// One visible row in the subagent list.
#[derive(Debug, Clone)]
pub struct Row<'a> {
    pub depth: usize,
    pub status: Status,
    pub node: &'a Node,
}

/// Hidden by "hide done": finished successfully or cancelled. Failures stay
/// visible because they usually need attention.
pub fn hideable(s: Status) -> bool {
    matches!(s, Status::Done | Status::Cancelled)
}

/// Depth-first list of subagents (excluding the root). With `hide_done`, a
/// finished subagent is kept only if one of its descendants is still visible.
/// Returns the rows and how many were hidden.
pub fn visible_rows(tree: &TreeNode, hide_done: bool) -> (Vec<Row<'_>>, usize) {
    fn walk<'a>(t: &'a TreeNode, depth: usize, hide: bool, out: &mut Vec<Row<'a>>) -> usize {
        let status = t.status.unwrap_or(Status::Unknown);
        let at = out.len();
        out.push(Row {
            depth,
            status,
            node: &t.node,
        });
        let mut hidden = 0;
        for c in &t.children {
            hidden += walk(c, depth + 1, hide, out);
        }
        let has_visible_child = out.len() > at + 1;
        if hide && hideable(status) && !has_visible_child {
            out.truncate(at);
            hidden += 1;
        }
        hidden
    }
    let mut rows = Vec::new();
    let mut hidden = 0;
    for c in &tree.children {
        hidden += walk(c, 0, hide_done, &mut rows);
    }
    (rows, hidden)
}

#[derive(Debug, Default)]
pub struct App {
    /// Root id of the main agent.
    pub main: Option<String>,
    /// Selected subagent key.
    pub selected: Option<String>,
    /// Index of the selection last time, to land nearby if it disappears.
    last_index: usize,
    pub hide_done: bool,
    pub quit: bool,
    /// herdr pane focused when we opened: preferred main agent.
    pub preferred_pane: Option<String>,
    pub focus: Focus,
    pub detail: Option<Detail>,
    /// Layout tier of the last frame (for hysteresis).
    pub tier: Option<Tier>,
    /// Agents view open, with the cursor at this root index.
    pub agents: Option<usize>,
    pub help: bool,
    /// Keep the newest running subagent selected.
    pub follow: bool,
    /// Queued for the main loop.
    pub effects: Vec<Effect>,
    /// A short message for the footer; the main loop clears it after a while.
    pub flash: Option<String>,
}

impl App {
    pub fn new(preferred_pane: Option<String>, hide_done: bool) -> Self {
        Self {
            preferred_pane,
            hide_done,
            ..Default::default()
        }
    }

    pub fn main_root<'a>(&self, snap: &'a Snapshot) -> Option<&'a RootSnapshot> {
        let id = self.main.as_ref()?;
        snap.roots.iter().find(|r| &r.id == id)
    }

    pub fn mode(&self) -> Mode {
        if self.help {
            Mode::Help
        } else if self.agents.is_some() {
            Mode::Agents
        } else if self.detail.is_some() {
            Mode::Detail
        } else {
            Mode::Dashboard
        }
    }

    pub fn apply(&mut self, action: Action, snap: &Snapshot) {
        // Keys that work the same everywhere.
        match action {
            Action::Quit => {
                self.quit = true;
                return;
            }
            _ if self.help => {
                self.help = false;
                return;
            }
            Action::Help => {
                self.help = true;
                return;
            }
            Action::JumpToPane => {
                self.jump(snap);
                return;
            }
            _ => {}
        }
        if let Some(cur) = self.agents {
            let n = snap.roots.len();
            let last = n.saturating_sub(1);
            match action {
                Action::Up => self.agents = Some(cur.saturating_sub(1)),
                Action::Down => self.agents = Some((cur + 1).min(last)),
                Action::PageUp | Action::Top => self.agents = Some(0),
                Action::PageDown | Action::Bottom => self.agents = Some(last),
                Action::Open => {
                    if let Some(r) = snap.roots.get(cur) {
                        if self.main.as_ref() != Some(&r.id) {
                            self.main = Some(r.id.clone());
                            self.selected = None;
                            self.last_index = 0;
                            self.detail = None;
                        }
                    }
                    self.agents = None;
                }
                Action::Back | Action::ToggleAgents => self.agents = None,
                _ => {}
            }
            self.reconcile(snap);
            return;
        }
        if action == Action::ToggleAgents {
            let cur = self
                .main
                .as_ref()
                .and_then(|m| snap.roots.iter().position(|r| &r.id == m))
                .unwrap_or(0);
            self.agents = Some(cur);
            return;
        }
        if let Some(d) = &mut self.detail {
            let max = d.max_scroll.get();
            let page = d.page.get().max(1);
            let handled = match action {
                Action::Back => {
                    self.detail = None;
                    true
                }
                Action::Up => {
                    d.from_bottom = (d.from_bottom + 1).min(max);
                    true
                }
                Action::Down => {
                    d.from_bottom = d.from_bottom.saturating_sub(1);
                    true
                }
                Action::PageUp => {
                    d.from_bottom = (d.from_bottom + page).min(max);
                    true
                }
                Action::PageDown => {
                    d.from_bottom = d.from_bottom.saturating_sub(page);
                    true
                }
                Action::Top => {
                    d.from_bottom = max;
                    true
                }
                Action::Bottom => {
                    d.from_bottom = 0;
                    true
                }
                Action::TogglePrompt => {
                    d.show_prompt = !d.show_prompt;
                    true
                }
                Action::ToggleResult => {
                    d.show_result = !d.show_result;
                    true
                }
                _ => false,
            };
            if handled {
                return;
            }
        }
        match action {
            Action::Quit
            | Action::Help
            | Action::JumpToPane
            | Action::ToggleAgents
            | Action::Back
            | Action::PageUp
            | Action::PageDown
            | Action::TogglePrompt
            | Action::ToggleResult => {}
            Action::ToggleFollow => {
                self.follow = !self.follow;
                self.flash = Some(if self.follow {
                    "follow on: the newest running subagent stays selected".into()
                } else {
                    "follow off".into()
                });
            }
            Action::SwitchFocus => {
                self.focus = match self.focus {
                    Focus::Main => Focus::Subagents,
                    Focus::Subagents => Focus::Main,
                }
            }
            Action::Open => {
                let target = match self.focus {
                    Focus::Main => None,
                    Focus::Subagents => self.selected.clone(),
                };
                self.detail = Some(Detail {
                    target,
                    show_result: true,
                    ..Default::default()
                });
            }
            Action::ToggleHideDone => self.hide_done = !self.hide_done,
            Action::NextMain | Action::PrevMain => {
                let n = snap.roots.len();
                if n > 0 {
                    let cur = self
                        .main
                        .as_ref()
                        .and_then(|m| snap.roots.iter().position(|r| &r.id == m))
                        .unwrap_or(0);
                    let next = if action == Action::NextMain {
                        (cur + 1) % n
                    } else {
                        (cur + n - 1) % n
                    };
                    self.main = Some(snap.roots[next].id.clone());
                    self.selected = None;
                    self.last_index = 0;
                    self.detail = None;
                }
            }
            Action::Up | Action::Down | Action::Top | Action::Bottom => {
                let keys = self.row_keys(snap);
                if keys.is_empty() {
                    return;
                }
                let cur = self
                    .selected
                    .as_ref()
                    .and_then(|s| keys.iter().position(|k| k == s));
                let idx = match (action, cur) {
                    (Action::Top, _) | (_, None) => 0,
                    (Action::Bottom, _) => keys.len() - 1,
                    (Action::Up, Some(i)) => i.saturating_sub(1),
                    (_, Some(i)) => (i + 1).min(keys.len() - 1),
                };
                self.selected = Some(keys[idx].clone());
                self.last_index = idx;
                // Choosing by hand stops following.
                self.follow = false;
            }
        }
        self.reconcile(snap);
    }

    /// Queue a herdr focus for the agent under the cursor (agents view) or
    /// the main agent. Subagents run in their parent's pane.
    fn jump(&mut self, snap: &Snapshot) {
        let root = match self.agents {
            Some(i) => snap.roots.get(i),
            None => self.main_root(snap),
        };
        match root.and_then(|r| r.herdr.as_ref()) {
            Some(h) => {
                self.effects.push(Effect::FocusPane(h.pane_id.clone()));
                self.flash = Some(format!("focusing {}", h.pane_id));
            }
            None => {
                self.flash = Some("no herdr pane to jump to (not running under herdr)".into());
            }
        }
    }

    /// With follow on: the most recently started running subagent.
    fn follow_target(&self, snap: &Snapshot) -> Option<String> {
        let tree = self.main_root(snap)?.tree.as_ref()?;
        let (rows, _) = visible_rows(tree, self.hide_done);
        rows.iter()
            .filter(|r| matches!(r.status, Status::Working | Status::Blocked))
            .max_by_key(|r| r.node.started_at)
            .map(|r| r.node.key.clone())
    }

    pub fn row_keys(&self, snap: &Snapshot) -> Vec<String> {
        self.main_root(snap)
            .and_then(|r| r.tree.as_ref())
            .map(|t| {
                visible_rows(t, self.hide_done)
                    .0
                    .iter()
                    .map(|r| r.node.key.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The node the detail view shows, if it's open and the node still exists.
    pub fn detail_node<'a>(&self, snap: &'a Snapshot) -> Option<&'a TreeNode> {
        let d = self.detail.as_ref()?;
        let tree = self.main_root(snap)?.tree.as_ref()?;
        match &d.target {
            None => Some(tree),
            Some(k) => find(tree, k),
        }
    }

    /// Fix up main agent and selection after the data changed.
    pub fn reconcile(&mut self, snap: &Snapshot) {
        if self.detail.is_some() && self.detail_node(snap).is_none() {
            // The agent being inspected went away (or the main agent changed).
            self.detail = None;
        }
        if self.main_root(snap).is_none() {
            let pick = self
                .preferred_pane
                .as_ref()
                .and_then(|p| snap.roots.iter().find(|r| &r.id == p))
                .or_else(|| snap.roots.iter().find(|r| r.status == Status::Working))
                .or_else(|| snap.roots.first());
            self.main = pick.map(|r| r.id.clone());
            self.selected = None;
            self.last_index = 0;
        }
        if let Some(i) = self.agents {
            self.agents = Some(i.min(snap.roots.len().saturating_sub(1)));
        }
        if self.follow {
            if let Some(k) = self.follow_target(snap) {
                self.selected = Some(k);
            }
        }
        let keys = self.row_keys(snap);
        match self
            .selected
            .as_ref()
            .and_then(|s| keys.iter().position(|k| k == s))
        {
            Some(i) => self.last_index = i,
            None if keys.is_empty() => self.selected = None,
            None => {
                // Selection vanished (hidden or gone): stay at the same index.
                let i = self.last_index.min(keys.len() - 1);
                self.selected = Some(keys[i].clone());
                self.last_index = i;
            }
        }
    }
}

/// Find a node by key anywhere in a tree.
pub fn find<'a>(t: &'a TreeNode, key: &str) -> Option<&'a TreeNode> {
    if t.node.key == key {
        return Some(t);
    }
    t.children.iter().find_map(|c| find(c, key))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::harness::{AgentRef, Harness, HarnessEvent, Outcome};
    use crate::monitor::RootSnapshot;
    use crate::session::Session;

    /// A root with subagents `a` (working), `b` (done, with working child
    /// `b1`), `c` (done), `d` (failed).
    pub fn sample_snapshot() -> Snapshot {
        let mut s = Session::new(Harness::ClaudeCode);
        let start = |k: &str, by: AgentRef| HarnessEvent::SubagentStarted {
            spawn_call_id: k.into(),
            agent_id: Some(format!("id-{k}")),
            spawned_by: Some(by),
            agent_type: Some(format!("type-{k}")),
            description: Some(format!("task {k}")),
            model: None,
            background: None,
            at: None,
        };
        let finish = |k: &str, o: Outcome| HarnessEvent::SubagentFinished {
            spawn_call_id: Some(k.into()),
            agent_id: None,
            outcome: o,
            total_tokens: None,
            tool_calls: None,
            duration_ms: None,
            error: None,
            at: None,
        };
        s.apply_all([
            start("a", AgentRef::Root),
            start("b", AgentRef::Root),
            start("b1", AgentRef::Sub("id-b".into())),
            start("c", AgentRef::Root),
            start("d", AgentRef::Root),
            finish("b", Outcome::Done),
            finish("c", Outcome::Done),
            finish("d", Outcome::Failed),
        ]);
        let root = |id: &str, status| RootSnapshot {
            id: id.into(),
            label: format!("agent {id}"),
            harness: Some(Harness::ClaudeCode),
            status,
            herdr: Some(crate::herdr::HerdrAgent {
                pane_id: id.into(),
                workspace_id: "w1".into(),
                ..Default::default()
            }),
            session_path: None,
            matched_by: None,
            harness_version: None,
            cwd: None,
            tree: Some(s.tree()),
        };
        Snapshot {
            source: "test".into(),
            herdr_error: None,
            roots: vec![root("w1:p1", Status::Idle), root("w1:p2", Status::Working)],
        }
    }

    fn keys(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| r.node.key.clone()).collect()
    }

    #[test]
    fn hide_done_keeps_failures_and_parents_of_visible_children() {
        let snap = sample_snapshot();
        let tree = snap.roots[0].tree.as_ref().unwrap();
        let (all, hidden) = visible_rows(tree, false);
        assert_eq!(keys(&all), ["a", "b", "b1", "c", "d"]);
        assert_eq!(hidden, 0);
        assert_eq!(all[2].depth, 1);

        let (vis, hidden) = visible_rows(tree, true);
        assert_eq!(keys(&vis), ["a", "b", "b1", "d"], "b kept: b1 still runs");
        assert_eq!(hidden, 1);
    }

    #[test]
    fn main_agent_prefers_focused_pane_then_working() {
        let snap = sample_snapshot();
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        assert_eq!(app.main.as_deref(), Some("w1:p1"));

        let mut app = App::new(Some("gone".into()), false);
        app.reconcile(&snap);
        assert_eq!(app.main.as_deref(), Some("w1:p2"), "first working root");
    }

    #[test]
    fn selection_moves_and_survives_hiding() {
        let snap = sample_snapshot();
        let mut app = App::new(None, false);
        app.reconcile(&snap);
        assert_eq!(app.selected.as_deref(), Some("a"));
        app.apply(Action::Down, &snap);
        app.apply(Action::Down, &snap);
        app.apply(Action::Down, &snap);
        assert_eq!(app.selected.as_deref(), Some("c"));
        // c gets hidden: selection lands on the row now at the same index.
        app.apply(Action::ToggleHideDone, &snap);
        assert_eq!(app.selected.as_deref(), Some("d"));
        app.apply(Action::Bottom, &snap);
        app.apply(Action::Down, &snap);
        assert_eq!(app.selected.as_deref(), Some("d"), "clamped at the end");
        app.apply(Action::Top, &snap);
        assert_eq!(app.selected.as_deref(), Some("a"));
    }

    #[test]
    fn cycling_main_agent_resets_selection() {
        let snap = sample_snapshot();
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        app.apply(Action::Bottom, &snap);
        app.apply(Action::NextMain, &snap);
        assert_eq!(app.main.as_deref(), Some("w1:p2"));
        assert_eq!(app.selected.as_deref(), Some("a"));
        app.apply(Action::NextMain, &snap);
        assert_eq!(app.main.as_deref(), Some("w1:p1"), "wraps around");
        app.apply(Action::PrevMain, &snap);
        assert_eq!(app.main.as_deref(), Some("w1:p2"));
    }

    #[test]
    fn keys_map_to_actions() {
        use ratatui::crossterm::event::KeyEvent;
        let k = |c| action_for(KeyEvent::from(c), Mode::Dashboard);
        let d = |c| action_for(KeyEvent::from(c), Mode::Detail);
        assert_eq!(k(KeyCode::Char('h')), Some(Action::ToggleHideDone));
        assert_eq!(k(KeyCode::Down), Some(Action::Down));
        assert_eq!(k(KeyCode::Char('x')), None);
        assert_eq!(k(KeyCode::Esc), Some(Action::Quit));
        assert_eq!(d(KeyCode::Esc), Some(Action::Back));
        assert_eq!(k(KeyCode::Enter), Some(Action::Open));
        assert_eq!(d(KeyCode::Char('p')), Some(Action::TogglePrompt));
        assert_eq!(k(KeyCode::Char('p')), None);
        assert_eq!(
            action_for(
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                Mode::Detail
            ),
            Some(Action::Quit)
        );
    }

    #[test]
    fn agents_view_promotes_a_new_main_agent() {
        let snap = sample_snapshot();
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        app.apply(Action::Down, &snap);
        app.apply(Action::ToggleAgents, &snap);
        assert_eq!(app.mode(), Mode::Agents);
        assert_eq!(app.agents, Some(0), "cursor starts on the current main");
        app.apply(Action::Down, &snap);
        app.apply(Action::Down, &snap); // clamped to the last agent
        assert_eq!(app.agents, Some(1));
        app.apply(Action::Open, &snap);
        assert_eq!(app.mode(), Mode::Dashboard);
        assert_eq!(app.main.as_deref(), Some("w1:p2"));
        assert_eq!(app.selected.as_deref(), Some("a"), "selection resets");

        // Esc leaves without changing anything.
        app.apply(Action::ToggleAgents, &snap);
        app.apply(Action::Up, &snap);
        app.apply(Action::Back, &snap);
        assert_eq!(app.main.as_deref(), Some("w1:p2"));
    }

    #[test]
    fn jump_queues_a_focus_for_the_right_pane() {
        let snap = sample_snapshot();
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        app.apply(Action::JumpToPane, &snap);
        assert_eq!(app.effects, vec![Effect::FocusPane("w1:p1".into())]);
        app.effects.clear();
        app.apply(Action::ToggleAgents, &snap);
        app.apply(Action::Down, &snap);
        app.apply(Action::JumpToPane, &snap);
        assert_eq!(app.effects, vec![Effect::FocusPane("w1:p2".into())]);

        // Without herdr there's nothing to focus: a message instead.
        let mut standalone = sample_snapshot();
        for r in &mut standalone.roots {
            r.herdr = None;
        }
        let mut app = App::new(None, false);
        app.reconcile(&standalone);
        app.apply(Action::JumpToPane, &standalone);
        assert!(app.effects.is_empty());
        assert!(
            app.flash
                .as_deref()
                .unwrap()
                .contains("not running under herdr")
        );
    }

    #[test]
    fn follow_selects_newest_running_and_stops_on_manual_move() {
        let snap = sample_snapshot();
        let mut app = App::new(Some("w1:p1".into()), false);
        app.reconcile(&snap);
        assert_eq!(app.selected.as_deref(), Some("a"));
        app.apply(Action::ToggleFollow, &snap);
        assert!(app.follow);
        // a and b1 are running; neither has a start time, so the later row wins.
        assert_eq!(app.selected.as_deref(), Some("b1"));
        app.apply(Action::Top, &snap);
        assert!(!app.follow);
        assert_eq!(app.selected.as_deref(), Some("a"));
    }

    #[test]
    fn help_swallows_the_next_key() {
        let snap = sample_snapshot();
        let mut app = App::new(None, false);
        app.reconcile(&snap);
        app.apply(Action::Help, &snap);
        assert_eq!(app.mode(), Mode::Help);
        assert_eq!(
            action_for(KeyEvent::from(KeyCode::Char('h')), Mode::Help),
            Some(Action::Back)
        );
        app.apply(Action::ToggleHideDone, &snap);
        assert_eq!(app.mode(), Mode::Dashboard);
        assert!(!app.hide_done, "the key only closed help");
    }

    #[test]
    fn detail_opens_on_selection_scrolls_and_closes() {
        let snap = sample_snapshot();
        let mut app = App::new(None, false);
        app.reconcile(&snap);
        app.apply(Action::Down, &snap);
        app.apply(Action::Open, &snap);
        assert_eq!(app.detail.as_ref().unwrap().target.as_deref(), Some("b"));
        assert_eq!(app.detail_node(&snap).unwrap().node.key, "b");

        // Scrolling is clamped to what the renderer reported.
        app.detail.as_ref().unwrap().max_scroll.set(3);
        app.detail.as_ref().unwrap().page.set(2);
        app.apply(Action::Up, &snap);
        app.apply(Action::PageUp, &snap);
        app.apply(Action::PageUp, &snap);
        assert_eq!(app.detail.as_ref().unwrap().from_bottom, 3);
        assert!(!app.detail.as_ref().unwrap().following());
        app.apply(Action::Bottom, &snap);
        assert!(app.detail.as_ref().unwrap().following());
        // Up/Down in detail don't move the list selection.
        assert_eq!(app.selected.as_deref(), Some("b"));

        app.apply(Action::Back, &snap);
        assert!(app.detail.is_none());
    }

    #[test]
    fn main_focus_opens_the_main_agent() {
        let snap = sample_snapshot();
        let mut app = App::new(None, false);
        app.reconcile(&snap);
        app.apply(Action::SwitchFocus, &snap);
        assert_eq!(app.focus, Focus::Main);
        app.apply(Action::Open, &snap);
        assert_eq!(
            app.detail_node(&snap).unwrap().node.key,
            crate::session::ROOT
        );
    }

    #[test]
    fn detail_closes_when_its_agent_disappears() {
        let snap = sample_snapshot();
        let mut app = App::new(None, false);
        app.reconcile(&snap);
        app.apply(Action::Open, &snap);
        assert!(app.detail.is_some());
        let empty = Snapshot {
            source: "test".into(),
            herdr_error: None,
            roots: vec![],
        };
        app.reconcile(&empty);
        assert!(app.detail.is_none());
    }
}
