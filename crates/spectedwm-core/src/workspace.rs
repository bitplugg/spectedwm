//! Workspace'ы и состояние WM.

use crate::layout::{Dir, Split, SplitTree};
use crate::window::{Rect, Window, WindowId};
use std::collections::HashMap;

/// Рабочий стол (workspace).
#[derive(Debug, Clone)]
pub struct Workspace {
    /// Глобальный номер (1, 2, 3...).
    pub index: usize,
    pub tree: SplitTree,
    /// Плавающие окна.
    pub floating: Vec<Window>,
    /// Последнее фокусное окно (в любом контейнере: тайлинг или floating).
    pub focused: Option<WindowId>,
}

impl Workspace {
    pub fn new(index: usize) -> Self {
        Self {
            index,
            tree: SplitTree::new(),
            floating: Vec::new(),
            focused: None,
        }
    }

    /// Текущий фокус: последний, иначе первый.
    pub fn focused_id(&self) -> Option<WindowId> {
        if let Some(id) = self.focused {
            if self.tree.contains(id) || self.floating.iter().any(|w| w.id == id) {
                return Some(id);
            }
        }
        if let Some(id) = self.tree.focused() {
            return Some(id);
        }
        self.floating.last().map(|w| w.id)
    }
}

/// Состояние всех workspace'ов.
#[derive(Debug, Clone, Default)]
pub struct WmState {
    workspaces: Vec<Workspace>,
    current: usize,
    page_size: usize,
    next_id: u64,
    /// Метаданные окон (app_id, title) по id — для бара/статуса/IPC.
    meta: HashMap<WindowId, (String, String)>,
}

impl WmState {
    pub fn new(page_size: usize) -> Self {
        let mut s = Self {
            page_size,
            current: 1,
            next_id: 1,
            ..Default::default()
        };
        s.ensure_current();
        s
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    /// Пересоздать workspace'ы под новый page_size.
    pub fn resize_workspaces(&mut self, new_size: usize) {
        if new_size == 0 {
            return;
        }
        self.workspaces.clear();
        for i in 1..=new_size {
            self.create_workspace(i);
        }
        self.current = 1;
        self.ensure_current();
    }

    fn ensure_current(&mut self) {
        if !self.workspaces.iter().any(|w| w.index == self.current) {
            self.create_workspace(self.current);
        }
    }

    /// Создать (или получить) workspace с номером `index` (0 означает page_size).
    pub fn goto(&mut self, index: usize) -> Option<&Workspace> {
        let idx = if index == 0 { self.page_size } else { index };
        if !self.workspaces.iter().any(|w| w.index == idx) {
            self.create_workspace(idx);
        }
        if self.workspaces.iter().any(|w| w.index == idx) {
            self.current = idx;
        }
        self.workspaces.iter().find(|w| w.index == idx)
    }

    /// Перейти к текущему workspace.
    pub fn current(&self) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.index == self.current)
    }

    fn current_mut(&mut self) -> Option<&mut Workspace> {
        if let Some(i) = self
            .workspaces
            .iter()
            .position(|w| w.index == self.current)
        {
            return self.workspaces.get_mut(i);
        }
        None
    }

    pub fn create_workspace(&mut self, index: usize) -> Workspace {
        let w = Workspace::new(index);
        self.workspaces.push(w.clone());
        w
    }

    /// Следующий id окна.
    fn next_window_id(&mut self) -> WindowId {
        let id = WindowId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Создать окно (показать в текущем workspace).
    pub fn spawn(&mut self, app_id: impl Into<String>) -> WindowId {
        let id = self.next_window_id();
        let app_id = app_id.into();
        let mut w = Window::new(id, app_id.clone());
        w.title = app_id.clone();
        self.meta.insert(id, (app_id, w.title.clone()));

        let after = self.current().and_then(|ws| ws.focused_id());

        if let Some(ws) = self.current_mut() {
            match after {
                Some(a) if ws.tree.contains(a) => {
                    ws.tree
                        .insert(id, Some(a), Split::Horizontal)
                        .unwrap();
                }
                _ => {
                    ws.tree.insert(id, None, Split::Horizontal).unwrap();
                }
            }
            ws.focused = Some(id);
        }
        id
    }

    /// Закрыть фокусируемое окно.
    pub fn close_focused(&mut self) {
        if let Some(id) = self.current().and_then(|ws| ws.focused_id()) {
            self.remove_window(id);
        }
    }

    /// Удалить окно по id (из любого workspace'а).
    pub fn remove_window(&mut self, id: WindowId) {
        self.meta.remove(&id);
        for ws in self.workspaces.iter_mut() {
            if ws.tree.remove(id).is_ok() {
                return;
            }
        }
        for ws in self.workspaces.iter_mut() {
            ws.floating.retain(|w| w.id != id);
        }
    }

    /// Метаданные окна (app_id, title), если известны.
    pub fn window_meta(&self, id: WindowId) -> Option<(String, String)> {
        self.meta.get(&id).cloned()
    }

    /// Обновить title окна (например, из xdg_toplevel.set_title).
    pub fn set_window_title(&mut self, id: WindowId, title: impl Into<String>) {
        let title = title.into();
        if let Some(m) = self.meta.get_mut(&id) {
            m.1 = title.clone();
        }
        for ws in self.workspaces.iter_mut() {
            if let Some(w) = ws.floating.iter_mut().find(|w| w.id == id) {
                w.title = title.clone();
            }
        }
    }

    /// Обновить app_id окна (например, из xdg_toplevel.set_app_id).
    pub fn set_window_app_id(&mut self, id: WindowId, app_id: impl Into<String>) {
        let app_id = app_id.into();
        if let Some(m) = self.meta.get_mut(&id) {
            m.0 = app_id.clone();
        }
        for ws in self.workspaces.iter_mut() {
            if let Some(w) = ws.floating.iter_mut().find(|w| w.id == id) {
                w.app_id = app_id.clone();
            }
        }
    }

    /// Раскладка текущего workspace'а для прямоугольника area
    /// (тайлинг + прямоугольники floating-окон).
    pub fn compute_current_layout(&mut self, area: Rect) -> HashMap<WindowId, Rect> {
        let mut out = HashMap::new();
        if let Some(ws) = self.current_mut() {
            out = ws.tree.compute(area);
            for f in ws.floating.iter_mut() {
                if f.rect.w <= 0 || f.rect.h <= 0 {
                    // Окно только что стало плавающим — центрируем (60% area).
                    let w = (area.w * 3 / 5).max(100);
                    let h = (area.h * 3 / 5).max(100);
                    f.rect = Rect::new(
                        area.x + (area.w - w) / 2,
                        area.y + (area.h - h) / 2,
                        w,
                        h,
                    );
                }
                out.insert(f.id, f.rect);
            }
        }
        out
    }

    /// Плавающее ли окно (в любом workspace).
    pub fn is_floating(&self, id: WindowId) -> bool {
        self.workspaces
            .iter()
            .any(|ws| ws.floating.iter().any(|w| w.id == id))
    }

    /// Прямоугольник плавающего окна (None — окно не плавающее).
    pub fn floating_rect(&self, id: WindowId) -> Option<Rect> {
        self.workspaces
            .iter()
            .find_map(|ws| ws.floating.iter().find(|w| w.id == id).map(|w| w.rect))
    }

    /// Сдвинуть плавающее окно на (dx, dy).
    pub fn move_floating(&mut self, id: WindowId, dx: i32, dy: i32) {
        for ws in self.workspaces.iter_mut() {
            if let Some(w) = ws.floating.iter_mut().find(|w| w.id == id) {
                w.rect.x += dx;
                w.rect.y += dy;
                return;
            }
        }
    }

    /// Задать прямоугольник плавающего окна (resize/перетаскивание).
    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) {
        for ws in self.workspaces.iter_mut() {
            if let Some(w) = ws.floating.iter_mut().find(|w| w.id == id) {
                w.rect = rect;
                return;
            }
        }
    }

    /// Переключить фокусное окно между tiling и floating.
    pub fn toggle_floating_focused(&mut self) {
        let Some(id) = self.current().and_then(|ws| ws.focused_id()) else {
            return;
        };
        if self.is_floating(id) {
            self.tile_window(id);
        } else {
            self.float_window(id);
        }
    }

    /// Перенести окно в floating (геометрию задаст раскладка — центр).
    pub fn float_window(&mut self, id: WindowId) {
        if self.is_floating(id) {
            return;
        }
        let meta = self.meta.get(&id).cloned();
        if let Some(ws) = self.current_mut() {
            if ws.tree.remove(id).is_ok() {
                let (app_id, title) = meta.unwrap_or_default();
                ws.floating.push(Window {
                    id,
                    app_id,
                    title,
                    floating: true,
                    rect: Rect::new(0, 0, 0, 0),
                    urgent: false,
                });
                ws.focused = Some(id);
            }
        }
    }

    /// Вернуть окно из floating в тайлинг.
    pub fn tile_window(&mut self, id: WindowId) {
        if !self.is_floating(id) {
            return;
        }
        if let Some(ws) = self.current_mut() {
            ws.floating.retain(|w| w.id != id);
            ws.tree.insert(id, None, Split::Horizontal).ok();
            ws.focused = Some(id);
        }
    }

    /// Фокусное окно в направлении dir (смена фокуса).
    pub fn focus_dir(&mut self, dir: Dir) {
        let Some(from) = self.current().and_then(|ws| ws.focused_id()) else {
            return;
        };
        let Some(ws) = self.current_mut() else { return };
        if let Some(neighbor) = ws.tree.neighbor(from, dir) {
            ws.tree.set_focused(neighbor);
            ws.focused = Some(neighbor);
        }
    }

    /// Переместить фокусное окно в направлении dir.
    pub fn move_dir(&mut self, dir: Dir) {
        let Some(from) = self.current().and_then(|ws| ws.focused_id()) else {
            return;
        };
        let Some(ws) = self.current_mut() else { return };
        if let Some(to) = ws.tree.neighbor(from, dir) {
            ws.tree.swap(from, to).ok();
            ws.tree.set_focused(to);
            ws.focused = Some(to);
        }
    }

    pub fn workspace_count(&self) -> usize {
        self.workspaces.len()
    }

    pub fn window_count(&self) -> usize {
        self.workspaces
            .iter()
            .map(|ws| ws.tree.windows().len() + ws.floating.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ten_workspaces() {
        let mut s = WmState::new(10);
        assert_eq!(s.current().unwrap().index, 1);
        for i in 1..=10 {
            assert!(s.goto(i).is_some());
        }
    }

    #[test]
    fn spawn_and_close() {
        let mut s = WmState::new(10);
        s.spawn("alacritty");
        s.spawn("firefox");
        assert_eq!(s.window_count(), 2);
        s.close_focused();
        assert_eq!(s.window_count(), 1);
    }

    #[test]
    fn toggle_floating_moves_window() {
        let mut s = WmState::new(10);
        let a = s.spawn("alacritty");
        let id = s.current().unwrap().tree.focused().unwrap();
        assert_eq!(id, a);
        s.toggle_floating_focused();
        let ws = s.current().unwrap();
        assert!(ws.floating.iter().any(|w| w.id == id));
        s.toggle_floating_focused();
        let ws = s.current().unwrap();
        assert!(ws.tree.contains(id));
    }

    #[test]
    fn next_page_creates_workspace_11() {
        let mut s = WmState::new(10);
        assert!(s.goto(11).is_some());
        assert_eq!(s.current().unwrap().index, 11);
    }

    #[test]
    fn remove_window_by_id() {
        let mut s = WmState::new(10);
        let a = s.spawn("alacritty");
        let b = s.spawn("firefox");
        assert_eq!(s.window_count(), 2);
        s.remove_window(a);
        assert_eq!(s.window_count(), 1);
        assert!(s.current().unwrap().tree.contains(b));
        // удаление из floating
        s.toggle_floating_focused();
        let c = s.spawn("mpv");
        assert_eq!(s.window_count(), 2);
        s.remove_window(c);
        assert_eq!(s.window_count(), 1);
    }

    #[test]
    fn window_meta_and_layout() {
        let mut s = WmState::new(10);
        let a = s.spawn("alacritty");
        let b = s.spawn("firefox");
        let (app_id, title) = s.window_meta(a).unwrap();
        assert_eq!(app_id, "alacritty");
        assert_eq!(title, "alacritty");
        s.set_window_title(a, "bash");
        s.set_window_app_id(b, "org.mozilla.firefox");
        assert_eq!(s.window_meta(a).unwrap().1, "bash");
        assert_eq!(s.window_meta(b).unwrap().0, "org.mozilla.firefox");

        let layout = s.compute_current_layout(Rect::new(0, 0, 1920, 1080));
        assert_eq!(layout.len(), 2);
        let ra = layout[&a];
        let rb = layout[&b];
        assert_eq!(ra.x + ra.w, rb.x);
        assert_eq!(ra.w + rb.w, 1920);
        assert!(ra.contains(0, 0));
        assert!(rb.contains(1919, 1079));

        // удаление чистит метаданные
        s.remove_window(a);
        assert!(s.window_meta(a).is_none());
        assert_eq!(s.window_count(), 1);
    }

    #[test]
    fn floating_geometry_and_drag() {
        let mut s = WmState::new(10);
        let a = s.spawn("alacritty");
        let b = s.spawn("firefox");
        s.toggle_floating_focused(); // b -> floating
        assert!(s.is_floating(b));
        assert!(!s.is_floating(a));
        assert!(s.floating_rect(a).is_none());

        // первая раскладка задаёт центрированный rect и сохраняет его
        let area = Rect::new(0, 0, 1920, 1080);
        let layout = s.compute_current_layout(area);
        let rb = layout[&b];
        assert!(rb.w > 0 && rb.h > 0);
        assert_eq!(s.floating_rect(b), Some(rb));

        // перетаскивание
        s.move_floating(b, 100, 50);
        let moved = s.floating_rect(b).unwrap();
        assert_eq!(moved.x, rb.x + 100);
        assert_eq!(moved.y, rb.y + 50);

        // ресайз
        s.set_floating_rect(b, Rect::new(10, 10, 640, 480));
        assert_eq!(s.floating_rect(b), Some(Rect::new(10, 10, 640, 480)));
        let layout = s.compute_current_layout(area);
        assert_eq!(layout[&b], Rect::new(10, 10, 640, 480));

        // возврат в тайлинг
        s.toggle_floating_focused();
        assert!(!s.is_floating(b));
        assert!(s.floating_rect(b).is_none());
    }

    #[test]
    fn float_and_tile_window() {
        let mut s = WmState::new(10);
        let a = s.spawn("alacritty");
        let b = s.spawn("firefox");
        s.float_window(a);
        assert!(s.is_floating(a));
        assert!(!s.is_floating(b));
        assert_eq!(s.window_count(), 2);
        // повторный вызов — no-op
        s.float_window(a);
        assert_eq!(s.window_count(), 2);

        s.tile_window(a);
        assert!(!s.is_floating(a));
        assert!(s.current().unwrap().tree.contains(a));
        // tile для уже тайлового — no-op
        s.tile_window(b);
        assert!(!s.is_floating(b));
        assert_eq!(s.window_count(), 2);
    }

    #[test]
    fn resize_workspaces() {
        let mut s = WmState::new(10);
        s.spawn("xterm");
        assert_eq!(s.window_count(), 1);
        s.resize_workspaces(5);
        assert_eq!(s.current().unwrap().index, 1);
        assert_eq!(s.workspace_count(), 5);
    }

    #[test]
    fn goto_zero_means_last_of_page() {
        let mut s = WmState::new(10);
        assert!(s.goto(0).is_some());
        assert_eq!(s.current().unwrap().index, 10);
    }
}
