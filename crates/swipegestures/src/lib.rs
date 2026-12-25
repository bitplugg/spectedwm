//! Жесты тачпада для spectedwm.
//!
//! Минимальный распознатель свайпа на основе последовательности точек координат.

/// Распознанный жест тачпада.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    /// Свайп вверх
    SwipeUp,
    /// Свайп вниз
    SwipeDown,
    /// Свайп влево
    SwipeLeft,
    /// Свайп вправо
    SwipeRight,
    /// Кастомный жест
    Custom(String),
}

/// Распознает направление свайпа из двух точек (начало и конец).
/// `points` — минимум 2 точки [(x1, y1), (x2, y2)] в физических пикселях.
pub fn recognize_gesture(points: &[(f64, f64)]) -> Gesture {
    if points.len() < 2 {
        return Gesture::Custom("not enough points".into());
    }
    let (x1, y1) = points[0];
    let (x2, y2) = points[points.len() - 1];
    let dx = (x2 - x1).abs();
    let dy = (y2 - y1).abs();
    let dist = (dx * dx + dy * dy).sqrt();
    let min_dist = 30.0f64;
    if dist < min_dist {
        return Gesture::Custom("too short".into());
    }
    if dx > dy {
        if x2 > x1 { Gesture::SwipeRight } else { Gesture::SwipeLeft }
    } else if dy > dx {
        if y2 > y1 { Gesture::SwipeDown } else { Gesture::SwipeUp }
    } else {
        Gesture::Custom("indeterminate".into())
    }
}
