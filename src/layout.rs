//! Binary split-pane layout tree for Ember tabs.

/// Unique identifier for a terminal pane within a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

/// Orientation of a split container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    /// Side-by-side panes (left | right).
    Horizontal,
    /// Stacked panes (top / bottom).
    Vertical,
}

/// Direction for keyboard pane focus movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDirection {
    /// Move focus left.
    Left,
    /// Move focus right.
    Right,
    /// Move focus up.
    Up,
    /// Move focus down.
    Down,
}

/// Recursive binary tree representing split terminal panes in a single tab.
#[derive(Clone, Debug, PartialEq)]
pub enum PaneNode {
    /// A single terminal pane.
    Leaf(PaneId),
    /// Two child subtrees split along `axis`.
    Split {
        /// Split orientation.
        axis: SplitAxis,
        /// Left or top child.
        first: Box<PaneNode>,
        /// Right or bottom child.
        second: Box<PaneNode>,
        /// Fraction of space given to `first` (`0.15..=0.85`).
        ratio: f32,
    },
}

impl PaneNode {
    /// Split the leaf `target` into a new container holding `target` and `new_id`.
    pub fn split(&mut self, target: PaneId, axis: SplitAxis, new_id: PaneId) -> bool {
        match self {
            Self::Leaf(id) if *id == target => {
                *self = Self::Split {
                    axis,
                    first: Box::new(Self::Leaf(target)),
                    second: Box::new(Self::Leaf(new_id)),
                    ratio: 0.5,
                };
                true
            }
            Self::Leaf(_) => false,
            Self::Split { first, second, .. } => {
                first.split(target, axis, new_id) || second.split(target, axis, new_id)
            }
        }
    }

    /// Remove `target` from the tree, collapsing its parent split if present.
    ///
    /// Returns `Some(replacement)` when this subtree itself should be replaced,
    /// or `None` if `target` was the only leaf in this root.
    pub fn remove(self, target: PaneId) -> Option<Self> {
        match self {
            Self::Leaf(id) if id == target => None,
            Self::Leaf(id) => Some(Self::Leaf(id)),
            Self::Split {
                axis,
                first,
                second,
                ratio,
            } => {
                let first_contains = first.contains(target);
                if first_contains {
                    match first.remove(target) {
                        Some(new_first) => Some(Self::Split {
                            axis,
                            first: Box::new(new_first),
                            second,
                            ratio,
                        }),
                        None => Some(*second),
                    }
                } else if second.contains(target) {
                    match second.remove(target) {
                        Some(new_second) => Some(Self::Split {
                            axis,
                            first,
                            second: Box::new(new_second),
                            ratio,
                        }),
                        None => Some(*first),
                    }
                } else {
                    Some(Self::Split {
                        axis,
                        first,
                        second,
                        ratio,
                    })
                }
            }
        }
    }

    /// Return true if `target` exists in this subtree.
    pub fn contains(&self, target: PaneId) -> bool {
        match self {
            Self::Leaf(id) => *id == target,
            Self::Split { first, second, .. } => first.contains(target) || second.contains(target),
        }
    }

    /// Return the first (top-leftmost) leaf in this subtree.
    pub fn first_leaf(&self) -> PaneId {
        match self {
            Self::Leaf(id) => *id,
            Self::Split { first, .. } => first.first_leaf(),
        }
    }

    /// Return all leaf IDs in depth-first left-to-right order.
    pub fn leaf_ids(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves(&self, out: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(id) => out.push(*id),
            Self::Split { first, second, .. } => {
                first.collect_leaves(out);
                second.collect_leaves(out);
            }
        }
    }

    /// Compute normalized `[0, 1]` rectangles `(x, y, w, h)` for every leaf and
    /// pick the best neighbor in `direction` from `current`.
    pub fn neighbor(&self, current: PaneId, direction: FocusDirection) -> Option<PaneId> {
        let mut rects = Vec::new();
        self.collect_rects(0.0, 0.0, 1.0, 1.0, &mut rects);
        let (_, cx, cy, cw, ch) = rects.iter().copied().find(|(id, ..)| *id == current)?;
        let cur_mid_x = cx + cw * 0.5;
        let cur_mid_y = cy + ch * 0.5;

        let mut best: Option<(PaneId, f32)> = None;
        for (id, x, y, w, h) in rects {
            if id == current {
                continue;
            }
            let mid_x = x + w * 0.5;
            let mid_y = y + h * 0.5;
            let (in_dir, primary, secondary) = match direction {
                FocusDirection::Left => {
                    (x + w <= cx + 0.01, cx - (x + w), (mid_y - cur_mid_y).abs())
                }
                FocusDirection::Right => (
                    x >= cx + cw - 0.01,
                    x - (cx + cw),
                    (mid_y - cur_mid_y).abs(),
                ),
                FocusDirection::Up => (y + h <= cy + 0.01, cy - (y + h), (mid_x - cur_mid_x).abs()),
                FocusDirection::Down => (
                    y >= cy + ch - 0.01,
                    y - (cy + ch),
                    (mid_x - cur_mid_x).abs(),
                ),
            };
            if !in_dir {
                continue;
            }
            let score = primary.max(0.0) * 4.0 + secondary;
            if best.is_none_or(|(_, best_score)| score < best_score) {
                best = Some((id, score));
            }
        }
        best.map(|(id, _)| id)
    }

    fn collect_rects(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        out: &mut Vec<(PaneId, f32, f32, f32, f32)>,
    ) {
        match self {
            Self::Leaf(id) => out.push((*id, x, y, w, h)),
            Self::Split {
                axis,
                first,
                second,
                ratio,
            } => {
                let r = ratio.clamp(0.15, 0.85);
                match axis {
                    SplitAxis::Horizontal => {
                        let w1 = w * r;
                        first.collect_rects(x, y, w1, h, out);
                        second.collect_rects(x + w1, y, w - w1, h, out);
                    }
                    SplitAxis::Vertical => {
                        let h1 = h * r;
                        first.collect_rects(x, y, w, h1, out);
                        second.collect_rects(x, y + h1, w, h - h1, out);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_navigate_and_remove() {
        let mut tree = PaneNode::Leaf(PaneId(1));
        assert!(tree.split(PaneId(1), SplitAxis::Horizontal, PaneId(2)));
        assert!(tree.split(PaneId(2), SplitAxis::Vertical, PaneId(3)));
        assert_eq!(tree.leaf_ids(), vec![PaneId(1), PaneId(2), PaneId(3)]);

        assert_eq!(
            tree.neighbor(PaneId(1), FocusDirection::Right),
            Some(PaneId(2))
        );
        assert_eq!(
            tree.neighbor(PaneId(2), FocusDirection::Down),
            Some(PaneId(3))
        );
        assert_eq!(
            tree.neighbor(PaneId(3), FocusDirection::Up),
            Some(PaneId(2))
        );
        assert_eq!(
            tree.neighbor(PaneId(3), FocusDirection::Left),
            Some(PaneId(1))
        );

        let tree = tree.remove(PaneId(2));
        assert!(tree.is_some());
        if let Some(tree) = tree {
            assert_eq!(tree.leaf_ids(), vec![PaneId(1), PaneId(3)]);
            assert!(
                tree.remove(PaneId(1))
                    .and_then(|t| t.remove(PaneId(3)))
                    .is_none()
            );
        }
    }
}
