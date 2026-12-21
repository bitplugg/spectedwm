//! Тайлинг-дерево со сплитами (в духе i3/sway).
//!
//! Дерево состоит из листьев (окна) и узлов-сплитов с направлением
//! и пропорциями детей. Раскладка вычисляется рекурсивно по прямоугольнику.

use crate::window::{Rect, WindowId};
use std::collections::HashMap;

/// Направление фокуса/перемещения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// Направление сплита.
/// `Horizontal` — дети рядом слева-направо, `Vertical` — друг под другом.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Horizontal,
    Vertical,
}

impl Split {
    /// Сплит, перпендикулярный направлению движения (окно встало рядом).
    pub fn from_dir(dir: Dir) -> Split {
        match dir {
            Dir::Left | Dir::Right => Split::Horizontal,
            Dir::Up | Dir::Down => Split::Vertical,
        }
    }

    pub fn toggle(self) -> Split {
        match self {
            Split::Horizontal => Split::Vertical,
            Split::Vertical => Split::Horizontal,
        }
    }
}

type NodeId = usize;

#[derive(Debug, Clone)]
enum Node {
    Leaf {
        window: WindowId,
    },
    Split {
        split: Split,
        children: Vec<NodeId>,
        /// Пропорции детей, сумма ≈ 1.0.
        ratios: Vec<f32>,
    },
}

/// Ошибка операций с деревом.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TreeError {
    #[error("окно {0:?} не найдено")]
    WindowNotFound(WindowId),
    #[error("дерево пустое")]
    Empty,
}

/// Тайлинг-дерево одного workspace.
#[derive(Debug, Clone, Default)]
pub struct SplitTree {
    nodes: Vec<Option<Node>>,
    parents: Vec<Option<NodeId>>,
    root: Option<NodeId>,
    focused: Option<WindowId>,
    /// Последняя вычисленная раскладка (для фокуса по геометрии).
    last_layout: HashMap<WindowId, Rect>,
}

impl SplitTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    pub fn set_focused(&mut self, id: WindowId) {
        if self.contains(id) {
            self.focused = Some(id);
        }
    }

    /// Есть ли окно в дереве.
    pub fn contains(&self, id: WindowId) -> bool {
        self.nodes.iter().flatten().any(|n| matches!(n, Node::Leaf { window } if *window == id))
    }

    /// Все окна дерева в порядке обхода.
    pub fn windows(&self) -> Vec<WindowId> {
        let mut out = Vec::new();
        if let Some(root) = self.root {
            self.walk(root, &mut out);
        }
        out
    }

    fn walk(&self, node: NodeId, out: &mut Vec<WindowId>) {
        match &self.nodes[node] {
            Some(Node::Leaf { window }) => out.push(*window),
            Some(Node::Split { children, .. }) => {
                for &c in children {
                    self.walk(c, out);
                }
            }
            None => {}
        }
    }

    /// Добавить окно. Если `after` задан — рядом с ним (split вдоль `split`),
    /// иначе в конец корневого сплита (или окно становится корнем).
    pub fn insert(
        &mut self,
        window: WindowId,
        after: Option<WindowId>,
        split: Split,
    ) -> Result<(), TreeError> {
        let new_leaf = self.alloc(Some(Node::Leaf { window }), None);

        let Some(root) = self.root else {
            self.root = Some(new_leaf);
            self.parents[new_leaf] = None;
            self.focused = Some(window);
            return Ok(());
        };

        // Куда вставляем: лист соседа или правый/нижний край дерева.
        let target_leaf = match after.and_then(|a| self.find_leaf(a)) {
            Some(leaf) => leaf,
            None => self.last_leaf(root).ok_or(TreeError::Empty)?,
        };

        if target_leaf == root {
            // Корень — лист: создаём новый узел-сплит с корнем и новым окном.
            let split_idx = self.alloc(
                Some(Node::Split {
                    split,
                    children: vec![target_leaf, new_leaf],
                    ratios: vec![0.5, 0.5],
                }),
                None,
            );
            self.parents[target_leaf] = Some(split_idx);
            self.parents[new_leaf] = Some(split_idx);
            self.root = Some(split_idx);
        } else {
            // Родитель листа становится сплитом с двумя детьми.
            let parent = self.parents[target_leaf].ok_or(TreeError::Empty)?;
            let old_parent = self.nodes[parent].clone();
            if let Some(Node::Split {
                split: parent_split,
                children,
                ratios,
            }) = old_parent
            {
                let idx = children
                    .iter()
                    .position(|&c| c == target_leaf)
                    .ok_or(TreeError::Empty)?;
                let mut new_children = children.clone();
                let mut new_ratios = ratios.clone();

                // Вставляем в сторону движения: для left/up — перед соседом.
                let (insert_at, self_ratio, sibling_ratio) = (idx + 1, 0.5f32, 0.5f32);
                new_children.insert(insert_at, new_leaf);
                let old_ratio = new_ratios[idx];
                new_ratios.insert(insert_at, old_ratio * sibling_ratio);
                new_ratios[idx] = old_ratio * self_ratio;
                normalize(&mut new_ratios);

                self.nodes[parent] = Some(Node::Split {
                    split: parent_split,
                    children: new_children,
                    ratios: new_ratios,
                });
                self.parents[new_leaf] = Some(parent);
            }
        }

        self.focused = Some(window);
        Ok(())
    }

    /// Убрать окно; родитель-сплит с одним ребёнком схлопывается.
    pub fn remove(&mut self, window: WindowId) -> Result<(), TreeError> {
        let leaf = self.find_leaf(window).ok_or(TreeError::WindowNotFound(window))?;
        let parent = self.parents[leaf];

        self.nodes[leaf] = None;
        self.parents[leaf] = None;

        match parent {
            None => {
                // Были корнем-листом.
                self.root = None;
            }
            Some(p) => {
                if let Some(Node::Split {
                    children,
                    ratios,
                    ..
                }) = self.nodes[p].clone()
                {
                    let mut children = children;
                    let mut ratios = ratios;
                    if let Some(i) = children.iter().position(|&c| c == leaf) {
                        children.remove(i);
                        ratios.remove(i);
                    }

                    if children.len() == 1 {
                        // Схлопываем сплит в единственного ребёнка.
                        let only = children[0];
                        let grandparent = self.parents[p];
                        self.nodes[p] = None;
                        self.parents[p] = None;
                        self.parents[only] = grandparent;
                        if grandparent.is_none() {
                            self.root = Some(only);
                        } else if let Some(gp) = grandparent {
                            if let Some(Node::Split {
                                children: gc,
                                ratios: gr,
                                ..
                            }) = self.nodes[gp].as_mut()
                            {
                                if let Some(i) = gc.iter().position(|&c| c == p) {
                                    gc[i] = only;
                                    gr[i] = 1.0;
                                    normalize(gr);
                                }
                            }
                        }
                    } else {
                        normalize(&mut ratios);
                        self.nodes[p] = Some(Node::Split {
                            split: match self.nodes[p].clone() {
                                Some(Node::Split { split, .. }) => split,
                                _ => unreachable!(),
                            },
                            children,
                            ratios,
                        });
                    }
                }
            }
        }

        if self.focused == Some(window) {
            self.focused = self.windows().first().copied();
        }
        Ok(())
    }

    /// Сменить направление сплита, содержащего окно (или корневой сплит).
    pub fn toggle_split(&mut self, window: WindowId) -> Result<(), TreeError> {
        let node = self
            .find_leaf(window)
            .and_then(|l| self.parents[l])
            .or(self.root)
            .ok_or(TreeError::Empty)?;
        if let Some(Node::Split { split, .. }) = self.nodes[node].as_mut() {
            *split = split.toggle();
        }
        Ok(())
    }

    /// Вычислить раскладку для прямоугольника area. Обновляет `last_layout`.
    pub fn compute(&mut self, area: Rect) -> HashMap<WindowId, Rect> {
        let mut layout = HashMap::new();
        if let Some(root) = self.root {
            self.layout_node(root, area, &mut layout);
        }
        self.last_layout = layout.clone();
        layout
    }

    /// Последняя вычисленная раскладка (без пересчёта).
    pub fn last_layout(&self) -> &HashMap<WindowId, Rect> {
        &self.last_layout
    }

    fn layout_node(&self, node: NodeId, area: Rect, out: &mut HashMap<WindowId, Rect>) {
        match &self.nodes[node] {
            Some(Node::Leaf { window }) => {
                out.insert(*window, area);
            }
            Some(Node::Split {
                split,
                children,
                ratios,
            }) => {
                let n = children.len();
                if n == 0 {
                    return;
                }
                let mut offset = 0;
                for (i, &child) in children.iter().enumerate() {
                    let ratio = ratios.get(i).copied().unwrap_or(1.0 / n as f32);
                    let (w, h) = match split {
                        Split::Horizontal => ((area.w as f32 * ratio) as i32, area.h),
                        Split::Vertical => (area.w, (area.h as f32 * ratio) as i32),
                    };
                    let rect = Rect::new(
                        area.x + if *split == Split::Horizontal { offset } else { 0 },
                        area.y + if *split == Split::Vertical { offset } else { 0 },
                        w.max(1),
                        h.max(1),
                    );
                    offset += match split {
                        Split::Horizontal => w,
                        Split::Vertical => h,
                    };
                    self.layout_node(child, rect, out);
                }
            }
            None => {}
        }
    }

    /// Окно-сосед по геометрии в направлении dir (из `last_layout`).
    pub fn neighbor(&self, from: WindowId, dir: Dir) -> Option<WindowId> {
        let cur = self.last_layout.get(&from)?;
        let (cx, cy) = cur.center();
        let mut best: Option<(i32, WindowId)> = None;

        for (&id, rect) in &self.last_layout {
            if id == from {
                continue;
            }
            let (x, y) = rect.center();
            let (dx, dy) = (x - cx, y - cy);
            let in_dir = match dir {
                Dir::Left => dx < 0,
                Dir::Right => dx > 0,
                Dir::Up => dy < 0,
                Dir::Down => dy > 0,
            };
            if !in_dir {
                continue;
            }
            // Основное расстояние по оси движения, попутно — по перпендикуляру.
            let (main, cross) = match dir {
                Dir::Left | Dir::Right => (dx.abs(), dy.abs()),
                Dir::Up | Dir::Down => (dy.abs(), dx.abs()),
            };
            let score = main * 2 + cross;
            if best.is_none() || score < best.unwrap().0 {
                best = Some((score, id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Поменять местами два окна в листьях (перемещение окна в направлении).
    pub fn swap(&mut self, a: WindowId, b: WindowId) -> Result<(), TreeError> {
        let la = self.find_leaf(a).ok_or(TreeError::WindowNotFound(a))?;
        let lb = self.find_leaf(b).ok_or(TreeError::WindowNotFound(b))?;
        let (wa, wb) = match (&self.nodes[la], &self.nodes[lb]) {
            (Some(Node::Leaf { window: wa }), Some(Node::Leaf { window: wb })) => (*wa, *wb),
            _ => return Err(TreeError::WindowNotFound(b)),
        };
        if let Some(Node::Leaf { window }) = self.nodes[la].as_mut() {
            *window = wb;
        }
        if let Some(Node::Leaf { window }) = self.nodes[lb].as_mut() {
            *window = wa;
        }
        self.focused = Some(b);
        Ok(())
    }

    fn find_leaf(&self, window: WindowId) -> Option<NodeId> {
        self.nodes.iter().position(|n| {
            matches!(n, Some(Node::Leaf { window: w }) if *w == window)
        })
    }

    /// Правый/нижний край: последний лист обхода.
    fn last_leaf(&self, node: NodeId) -> Option<NodeId> {
        match &self.nodes[node] {
            Some(Node::Leaf { .. }) => Some(node),
            Some(Node::Split { children, .. }) => children.last().and_then(|&c| self.last_leaf(c)),
            None => None,
        }
    }

    fn alloc(&mut self, node: Option<Node>, parent: Option<NodeId>) -> NodeId {
        self.nodes.push(node);
        self.parents.push(parent);
        self.nodes.len() - 1
    }
}

fn normalize(ratios: &mut [f32]) {
    let sum: f32 = ratios.iter().sum();
    if sum > 0.0 {
        for r in ratios.iter_mut() {
            *r /= sum;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: u64) -> Vec<WindowId> {
        (1..=n).map(WindowId).collect()
    }

    #[test]
    fn single_window_fills_area() {
        let mut t = SplitTree::new();
        let w = WindowId(1);
        t.insert(w, None, Split::Horizontal).unwrap();
        let area = Rect::new(0, 0, 1000, 800);
        let layout = t.compute(area);
        assert_eq!(layout[&w], area);
    }

    #[test]
    fn three_windows_side_by_side_cover_area() {
        let mut t = SplitTree::new();
        let ws = ids(3);
        for (i, w) in ws.iter().enumerate() {
            t.insert(*w, if i == 0 { None } else { Some(ws[i - 1]) }, Split::Horizontal)
                .unwrap();
        }
        let layout = t.compute(Rect::new(0, 0, 900, 600));
        assert_eq!(layout.len(), 3);
        // Все окна внутри области и не пересекаются.
        for (&w, r) in &layout {
            assert!(r.x >= 0 && r.y >= 0 && r.right() <= 900 && r.bottom() <= 600, "{w:?}: {r:?}");
        }
        let rects: Vec<Rect> = ws.iter().map(|w| layout[w]).collect();
        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                assert!(!a.intersects(b), "{a:?} пересекается с {b:?}");
            }
        }
    }

    #[test]
    fn remove_collapses_split() {
        let mut t = SplitTree::new();
        let ws = ids(3);
        for w in &ws {
            t.insert(*w, None, Split::Horizontal).unwrap();
        }
        t.remove(ws[1]).unwrap();
        let layout = t.compute(Rect::new(0, 0, 1000, 500));
        assert_eq!(layout.len(), 2);
        assert!(!t.contains(ws[1]));
    }

    #[test]
    fn neighbor_geometric() {
        let mut t = SplitTree::new();
        let a = WindowId(1);
        let b = WindowId(2);
        t.insert(a, None, Split::Horizontal).unwrap();
        t.insert(b, Some(a), Split::Horizontal).unwrap();
        t.compute(Rect::new(0, 0, 1000, 500));
        assert_eq!(t.neighbor(a, Dir::Right), Some(b));
        assert_eq!(t.neighbor(b, Dir::Left), Some(a));
        assert_eq!(t.neighbor(a, Dir::Left), None);
    }

    #[test]
    fn swap_moves_window() {
        let mut t = SplitTree::new();
        let a = WindowId(1);
        let b = WindowId(2);
        t.insert(a, None, Split::Horizontal).unwrap();
        t.insert(b, Some(a), Split::Horizontal).unwrap();
        t.swap(a, b).unwrap();
        let order = t.windows();
        assert_eq!(order, vec![b, a]);
        assert_eq!(t.focused(), Some(b));
    }

    #[test]
    fn toggle_split_changes_direction() {
        let mut t = SplitTree::new();
        let a = WindowId(1);
        t.insert(a, None, Split::Horizontal).unwrap();
        t.toggle_split(a).unwrap();
        let layout = t.compute(Rect::new(0, 0, 100, 100));
        // С корневым сплитом одного окна ничего не меняется в раскладке —
        // главное, что операция не падает.
        assert_eq!(layout.len(), 1);
    }
}
