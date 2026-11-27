//! Tabs, split panes and the notification store.
//!
//! A tab holds a tree of split panes. Splits are binary: each inner node
//! divides its rectangle in two (side by side, or stacked) at a ratio.
//! Removing a pane collapses its parent split into the surviving sibling.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

pub type PaneId = u64;
pub type TabId = u64;

/// Direction of a split: `Vertical` puts panes side by side (split right),
/// `Horizontal` stacks them (split down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone)]
pub enum SplitNode {
    Pane(PaneId),
    Split {
        direction: SplitDirection,
        /// Fraction of the space given to `first` (0.1..=0.9).
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    /// Pane ids in reading order (left-to-right, top-to-bottom).
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect_panes(&mut out);
        out
    }

    fn collect_panes(&self, out: &mut Vec<PaneId>) {
        match self {
            SplitNode::Pane(id) => out.push(*id),
            SplitNode::Split { first, second, .. } => {
                first.collect_panes(out);
                second.collect_panes(out);
            }
        }
    }

    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            SplitNode::Pane(pane) => *pane == id,
            SplitNode::Split { first, second, .. } => first.contains(id) || second.contains(id),
        }
    }

    /// Split `target` in `direction`, putting `new_pane` in the second half.
    /// Returns false when `target` is not in this tree.
    pub fn split(&mut self, target: PaneId, direction: SplitDirection, new_pane: PaneId) -> bool {
        match self {
            SplitNode::Pane(id) if *id == target => {
                let old = SplitNode::Pane(*id);
                *self = SplitNode::Split {
                    direction,
                    ratio: 0.5,
                    first: Box::new(old),
                    second: Box::new(SplitNode::Pane(new_pane)),
                };
                true
            }
            SplitNode::Pane(_) => false,
            SplitNode::Split { first, second, .. } => {
                first.split(target, direction, new_pane)
                    || second.split(target, direction, new_pane)
            }
        }
    }

    /// Remove `target` from the tree, collapsing its parent split into the
    /// surviving sibling. Returns false when `target` is not in this tree
    /// or is the only pane left.
    pub fn remove(&mut self, target: PaneId) -> bool {
        match self {
            SplitNode::Pane(_) => false,
            SplitNode::Split { first, second, .. } => {
                if matches!(**first, SplitNode::Pane(id) if id == target) {
                    *self = (**second).clone();
                    return true;
                }
                if matches!(**second, SplitNode::Pane(id) if id == target) {
                    *self = (**first).clone();
                    return true;
                }
                first.remove(target) || second.remove(target)
            }
        }
    }
}

/// Per-pane metadata shown in the sidebar and used for attention state.
#[derive(Debug, Clone)]
pub struct PaneInfo {
    pub id: PaneId,
    /// Title from OSC 0/1/2, or the shell name as fallback.
    pub title: String,
    /// Current working directory, from OSC 7 (or the spawn directory).
    pub cwd: Option<PathBuf>,
    /// Current git branch of `cwd`, refreshed when the directory changes.
    pub git_branch: Option<String>,
    /// True while this pane needs attention (a notification arrived and the
    /// pane is not focused).
    pub attention: bool,
    /// Unread notifications for this pane.
    pub unread: u32,
    /// Text of the most recent notification, shown in the sidebar.
    pub last_notification: Option<String>,
}

impl PaneInfo {
    pub fn new(id: PaneId, title: String, cwd: Option<PathBuf>) -> Self {
        Self {
            id,
            title,
            cwd,
            git_branch: None,
            attention: false,
            unread: 0,
            last_notification: None,
        }
    }
}

/// One tab ("surface" in cmux terms): a split tree of panes.
#[derive(Debug)]
pub struct Tab {
    pub id: TabId,
    pub name: String,
    pub root: SplitNode,
    pub focused: PaneId,
    pub panes: HashMap<PaneId, PaneInfo>,
}

impl Tab {
    pub fn new(id: TabId, name: String, first_pane: PaneId, cwd: Option<PathBuf>) -> Self {
        let mut panes = HashMap::new();
        panes.insert(first_pane, PaneInfo::new(first_pane, name.clone(), cwd));
        Self {
            id,
            name,
            root: SplitNode::Pane(first_pane),
            focused: first_pane,
            panes,
        }
    }

    /// Add a new pane by splitting `target`; returns the new pane id's info
    /// only when the split succeeded.
    pub fn split_pane(
        &mut self,
        target: PaneId,
        direction: SplitDirection,
        new_id: PaneId,
        cwd: Option<PathBuf>,
    ) -> bool {
        if !self.root.contains(target) || self.panes.contains_key(&new_id) {
            return false;
        }
        if !self.root.split(target, direction, new_id) {
            return false;
        }
        let cwd = cwd.or_else(|| self.panes.get(&target).and_then(|p| p.cwd.clone()));
        self.panes
            .insert(new_id, PaneInfo::new(new_id, self.name.clone(), cwd));
        self.focused = new_id;
        true
    }

    /// Close a pane. Returns false when it was the last pane in the tab.
    pub fn close_pane(&mut self, target: PaneId) -> bool {
        if self.root.panes().len() <= 1 {
            return false;
        }
        if !self.root.remove(target) {
            return false;
        }
        self.panes.remove(&target);
        if self.focused == target {
            self.focused = *self.root.panes().first().unwrap_or(&target);
        }
        true
    }

    /// Panes in reading order.
    pub fn pane_order(&self) -> Vec<PaneId> {
        self.root.panes()
    }
}

/// One notification, as shown in the notification panel.
#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub id: u64,
    pub tab_id: TabId,
    pub pane_id: PaneId,
    pub title: Option<String>,
    pub body: String,
    /// Unix timestamp in seconds.
    pub timestamp_secs: u64,
    pub read: bool,
}

/// Newest-first store of notifications, capped so it cannot grow forever.
#[derive(Debug, Default)]
pub struct NotificationStore {
    pub items: VecDeque<NotificationItem>,
    next_id: u64,
}

/// Maximum notifications kept in memory.
pub const MAX_NOTIFICATIONS: usize = 200;

impl NotificationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        title: Option<String>,
        body: String,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let timestamp_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.items.push_front(NotificationItem {
            id,
            tab_id,
            pane_id,
            title,
            body,
            timestamp_secs,
            read: false,
        });
        while self.items.len() > MAX_NOTIFICATIONS {
            self.items.pop_back();
        }
        id
    }

    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|n| !n.read).count()
    }

    /// The most recent unread notification, if any.
    pub fn latest_unread(&self) -> Option<&NotificationItem> {
        self.items.iter().find(|n| !n.read)
    }

    pub fn mark_all_read(&mut self) {
        for item in self.items.iter_mut() {
            item.read = true;
        }
    }

    pub fn mark_read(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|n| n.id == id) {
            item.read = true;
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_tree_operations() {
        let mut root = SplitNode::Pane(1);
        assert!(root.split(1, SplitDirection::Vertical, 2));
        assert_eq!(root.panes(), vec![1, 2]);
        assert!(root.split(2, SplitDirection::Horizontal, 3));
        assert_eq!(root.panes(), vec![1, 2, 3]);
        assert!(root.contains(3));
        assert!(!root.split(99, SplitDirection::Vertical, 4));
    }

    #[test]
    fn split_tree_remove_collapses() {
        let mut root = SplitNode::Pane(1);
        root.split(1, SplitDirection::Vertical, 2);
        root.split(2, SplitDirection::Horizontal, 3);
        // Tree: Split(V, 1, Split(H, 2, 3)). Removing 2 collapses to 3.
        assert!(root.remove(2));
        assert_eq!(root.panes(), vec![1, 3]);
        // Removing 3 leaves only pane 1.
        assert!(root.remove(3));
        assert_eq!(root.panes(), vec![1]);
        // Cannot remove the last pane.
        assert!(!root.remove(1));
        assert_eq!(root.panes(), vec![1]);
    }

    #[test]
    fn tab_split_and_close() {
        let mut tab = Tab::new(1, "Terminal".to_string(), 10, None);
        assert!(tab.split_pane(10, SplitDirection::Vertical, 11, None));
        assert_eq!(tab.pane_order(), vec![10, 11]);
        assert_eq!(tab.focused, 11);
        assert!(tab.close_pane(10));
        assert_eq!(tab.pane_order(), vec![11]);
        assert!(!tab.close_pane(11));
    }

    #[test]
    fn notification_store_unread() {
        let mut store = NotificationStore::new();
        store.push(1, 10, None, "first".to_string());
        store.push(1, 10, Some("T".to_string()), "second".to_string());
        assert_eq!(store.unread_count(), 2);
        assert_eq!(store.latest_unread().unwrap().body, "second");
        store.mark_all_read();
        assert_eq!(store.unread_count(), 0);
        assert!(store.latest_unread().is_none());
    }
}
