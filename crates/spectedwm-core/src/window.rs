//! Окна и геометрия.

/// Идентификатор окна внутри WM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

/// Прямоугольник в экранных координатах.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Центр прямоугольника.
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// Содержит ли точка (x, y) (правая/нижняя граница — исключительно).
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Пересекаются ли два прямоугольники (с общими границами — нет).
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }
}

/// Окно в WM: либо в тайлинг-дереве, либо плавающее.
#[derive(Debug, Clone)]
pub struct Window {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    /// Плавающее окно (не участвует в сплитах).
    pub floating: bool,
    /// Текущая геометрия (для floating — свободная).
    pub rect: Rect,
    /// Требует внимания (мигает на панели).
    pub urgent: bool,
}

impl Window {
    pub fn new(id: WindowId, app_id: impl Into<String>) -> Self {
        Self {
            id,
            app_id: app_id.into(),
            title: String::new(),
            floating: false,
            rect: Rect::default(),
            urgent: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_point() {
        let r = Rect::new(10, 10, 100, 50);
        assert!(r.contains(10, 10));
        assert!(r.contains(109, 59));
        assert!(!r.contains(110, 10));
        assert!(!r.contains(10, 60));
        assert!(!r.contains(9, 9));
    }
}
