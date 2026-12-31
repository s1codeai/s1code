use s1_protocol::git_history::GitHistory;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryLane {
    pub sha: String,
    pub color: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryLanes {
    pub lanes: Vec<HistoryLane>,
    pub next_color: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryEdgeKind {
    Incoming,
    Outgoing,
    Through,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEdge {
    pub from: u32,
    pub to: u32,
    pub color: u32,
    pub kind: HistoryEdgeKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    pub column: u32,
    pub columns: u32,
    pub color: u32,
    pub edges: Vec<HistoryEdge>,
    pub bottom: Vec<u32>,
}

pub struct HistoryLayout {
    pub uncommitted: Option<HistoryRow>,
    pub rows: Vec<HistoryRow>,
    pub continuation: HistoryLanes,
}

impl HistoryLanes {
    fn color(&mut self) -> u32 {
        let color = self.next_color;
        self.next_color = self.next_color.wrapping_add(1);
        color
    }

    fn row(&mut self, sha: &str, parents: impl IntoIterator<Item = impl AsRef<str>>) -> HistoryRow {
        let before = std::mem::take(&mut self.lanes);
        let at = before.iter().position(|lane| lane.sha == sha);
        let column = at.unwrap_or(before.len());
        let color = at.map_or_else(|| self.color(), |index| before[index].color);
        let mut after = before.clone();

        let parents: Vec<String> = parents
            .into_iter()
            .map(|parent| parent.as_ref().to_owned())
            .collect();
        match (at, parents.first()) {
            (Some(index), Some(first)) if !before.iter().any(|lane| lane.sha == *first) => {
                after[index].sha.clone_from(first);
            }
            (Some(index), _) => {
                after.remove(index);
            }
            (None, _) => {}
        }
        for (index, sha) in parents.iter().enumerate() {
            if !after.iter().any(|lane| lane.sha == *sha) {
                let color = if index == 0 { color } else { self.color() };
                after.push(HistoryLane {
                    sha: sha.clone(),
                    color,
                });
            }
        }

        let mut edges: Vec<_> = before
            .iter()
            .enumerate()
            .filter_map(|(index, lane)| {
                if lane.sha == sha {
                    Some(edge(index, column, color, HistoryEdgeKind::Incoming))
                } else {
                    let to = after.iter().position(|next| *next == *lane)?;
                    Some(edge(index, to, lane.color, HistoryEdgeKind::Through))
                }
            })
            .collect();
        for parent in &parents {
            if let Some(to) = after.iter().position(|lane| lane.sha == *parent) {
                edges.push(edge(column, to, after[to].color, HistoryEdgeKind::Outgoing));
            }
        }

        let columns = (column + 1).max(before.len()).max(after.len());
        let bottom = after.iter().map(|lane| lane.color).collect();
        self.lanes = after;
        HistoryRow {
            column: column as u32,
            columns: columns as u32,
            color,
            edges,
            bottom,
        }
    }
}

fn edge(from: usize, to: usize, color: u32, kind: HistoryEdgeKind) -> HistoryEdge {
    HistoryEdge {
        from: from as u32,
        to: to as u32,
        color,
        kind,
    }
}

pub fn layout_history(history: &GitHistory, previous: Option<HistoryLanes>) -> HistoryLayout {
    let first = previous.is_none() || history.reset;
    let mut continuation = previous.filter(|_| !history.reset).unwrap_or_default();
    let uncommitted =
        (first && history.dirty_files > 0).then(|| continuation.row("", history.head.iter()));
    let rows = history
        .commits
        .iter()
        .map(|commit| continuation.row(&commit.commit.sha, &commit.parents))
        .collect();
    HistoryLayout {
        uncommitted,
        rows,
        continuation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_and_octopus_keep_each_parent_connected() {
        let mut lanes = HistoryLanes::default();
        let merge = lanes.row("merge", ["a", "b", "c", "d"]);
        assert_eq!(merge.bottom, [0, 1, 2, 3]);
        assert_eq!(
            merge.edges,
            (0..4)
                .map(|col| edge(0, col, col as u32, HistoryEdgeKind::Outgoing))
                .collect::<Vec<_>>()
        );
        for (sha, column) in [("d", 3), ("c", 2), ("b", 1)] {
            let row = lanes.row(sha, ["a"]);
            assert_eq!(row.column, column);
            assert!(
                row.edges
                    .contains(&edge(column as usize, 0, 0, HistoryEdgeKind::Outgoing))
            );
        }
        let root = lanes.row("a", std::iter::empty::<&str>());
        assert_eq!(root.edges, [edge(0, 0, 0, HistoryEdgeKind::Incoming)]);
        assert!(lanes.lanes.is_empty());
    }

    #[test]
    fn collapsing_a_lane_moves_passthrough_edges_without_losing_color() {
        let mut lanes = HistoryLanes::default();
        lanes.row("merge", ["a", "b", "c"]);
        let cross = lanes.row("a", ["c"]);
        assert_eq!(cross.bottom, [1, 2]);
        assert!(
            cross
                .edges
                .contains(&edge(1, 0, 1, HistoryEdgeKind::Through))
        );
        assert!(
            cross
                .edges
                .contains(&edge(2, 1, 2, HistoryEdgeKind::Through))
        );
        assert!(
            cross
                .edges
                .contains(&edge(0, 1, 2, HistoryEdgeKind::Outgoing))
        );
    }

    #[test]
    fn a_truncated_page_keeps_both_lanes_and_resumes_without_recoloring() {
        let mut first = HistoryLanes::default();
        let dirty = first.row("", ["head"]);
        let head = first.row("head", ["main", "feature"]);
        let mut next = first.clone();
        assert_eq!(dirty.bottom, [0]);
        assert_eq!(head.bottom, [0, 1]);
        assert_eq!(
            next.row("feature", ["main"]),
            first.row("feature", ["main"])
        );
        assert_eq!(
            next.lanes,
            [HistoryLane {
                sha: "main".into(),
                color: 0
            }]
        );
    }
}
