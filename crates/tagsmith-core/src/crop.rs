//! Choosing the part of a picture to keep, in the picture's own pixels. The app
//! draws it and passes on how far a grip was dragged.

use crate::mode::Mode;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Any rectangle.
    Free,
    /// 1:1, as covers of music and books are.
    Square,
    /// 2:3, a film poster.
    Vertical,
    /// 16:9, a scene.
    Horizontal,
}

impl Shape {
    /// The shapes to choose from.
    pub fn of(mode: Mode) -> &'static [Shape] {
        match mode {
            Mode::Video => &[Shape::Vertical, Shape::Horizontal, Shape::Free],
            _ => &[Shape::Square, Shape::Free],
        }
    }

    /// The one to begin with.
    pub fn first(mode: Mode, width: u32, height: u32) -> Shape {
        match mode {
            Mode::Video if width > height => Shape::Horizontal,
            Mode::Video => Shape::Vertical,
            _ => Shape::Square,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shape::Free => "Free",
            Shape::Square => "1:1",
            Shape::Vertical => "Vertical 2:3",
            Shape::Horizontal => "Horizontal 16:9",
        }
    }

    /// Width to height, unless any will do.
    fn ratio(self) -> Option<f32> {
        match self {
            Shape::Free => None,
            Shape::Square => Some(1.0),
            Shape::Vertical => Some(2.0 / 3.0),
            Shape::Horizontal => Some(16.0 / 9.0),
        }
    }
}

/// What is dragged: the left (-1) or right (1) side, the top (-1) or bottom (1)
/// one, a corner (both), or the whole area (neither).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grip {
    pub h: i8,
    pub v: i8,
}

impl Grip {
    pub const MOVE: Grip = Grip { h: 0, v: 0 };
    pub const SIDES: [Grip; 8] = [
        Grip { h: -1, v: -1 },
        Grip { h: 1, v: -1 },
        Grip { h: 1, v: 1 },
        Grip { h: -1, v: 1 },
        Grip { h: 0, v: -1 },
        Grip { h: 1, v: 0 },
        Grip { h: 0, v: 1 },
        Grip { h: -1, v: 0 },
    ];
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    /// Size of the picture.
    pub width: f32,
    pub height: f32,
    pub shape: Shape,
    pub area: Area,
}

impl Crop {
    /// The most of the picture that has this shape.
    pub fn new(width: u32, height: u32, shape: Shape) -> Crop {
        let (width, height) = (width as f32, height as f32);
        let mut c = Crop { width, height, shape, area: Area { x: 0.0, y: 0.0, w: width, h: height } };
        c.set_shape(shape);
        c
    }

    /// Free keeps the area; the others take the most there is around its middle.
    pub fn set_shape(&mut self, shape: Shape) {
        self.shape = shape;
        if let Some(ratio) = shape.ratio() {
            let Area { x, y, w, h } = self.area;
            let new_w = w.max(h * ratio).min(self.width).min(self.height * ratio);
            let new_h = new_w / ratio;
            let at = |middle: f32, len: f32, of: f32| (middle - len / 2.0).clamp(0.0, (of - len).max(0.0));
            self.area = Area { x: at(x + w / 2.0, new_w, self.width), y: at(y + h / 2.0, new_h, self.height), w: new_w, h: new_h };
        }
    }

    pub fn whole(&self) -> bool {
        self.pixels() == (0, 0, self.width as u32, self.height as u32)
    }

    /// The area after `grip` was dragged by (dx, dy), starting from `from`.
    pub fn drag(&mut self, grip: Grip, from: Area, dx: f32, dy: f32) {
        let least = self.width.min(self.height) / 12.0;
        self.area = if grip == Grip::MOVE {
            Area {
                x: (from.x + dx).clamp(0.0, (self.width - from.w).max(0.0)),
                y: (from.y + dy).clamp(0.0, (self.height - from.h).max(0.0)),
                ..from
            }
        } else if let Some(ratio) = self.shape.ratio() {
            // All in widths.
            let (gx, gy) = (dx * grip.h as f32, dy * grip.v as f32 * ratio);
            let grow = match (grip.h, grip.v) {
                (_, 0) => gx,
                (0, _) => gy,
                _ => gx.max(gy),
            };
            let room = room(grip.h, from.x, from.w, self.width).min(room(grip.v, from.y, from.h, self.height) * ratio);
            let w = (from.w + grow).clamp((least * ratio.max(1.0)).min(room), room);
            let h = w / ratio;
            Area { x: start(grip.h, from.x, from.w, w), y: start(grip.v, from.y, from.h, h), w, h }
        } else {
            let one = |g: i8, at: f32, len: f32, d: f32, of: f32| {
                let room = room(g, at, len, of);
                let new = if g == 0 { len } else { (len + d * g as f32).clamp(least.min(room), room) };
                (start(g, at, len, new), new)
            };
            let (x, w) = one(grip.h, from.x, from.w, dx, self.width);
            let (y, h) = one(grip.v, from.y, from.h, dy, self.height);
            Area { x, y, w, h }
        };
    }

    /// x, y, width and height in whole pixels, always inside the picture.
    pub fn pixels(&self) -> (u32, u32, u32, u32) {
        let one = |at: f32, len: f32, of: f32| {
            let len = len.round().clamp(1.0, of);
            (at.round().clamp(0.0, of - len) as u32, len as u32)
        };
        let ((x, w), (y, h)) = (one(self.area.x, self.area.w, self.width), one(self.area.y, self.area.h, self.height));
        (x, y, w, h)
    }
}

/// How long a side can get when the opposite end (or its middle) stays.
fn room(grip: i8, at: f32, len: f32, of: f32) -> f32 {
    match grip {
        -1 => at + len,
        1 => of - at,
        _ => 2.0 * (at + len / 2.0).min(of - at - len / 2.0),
    }
}

/// Where it starts at its new length.
fn start(grip: i8, at: f32, len: f32, new: f32) -> f32 {
    match grip {
        -1 => at + len - new,
        1 => at,
        _ => at + (len - new) / 2.0,
    }
    .max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_the_picture_and_in_shape() {
        for (w, h) in [(1000, 600), (400, 900), (500, 500), (1, 1), (3, 2000)] {
            for shape in [Shape::Free, Shape::Square, Shape::Vertical, Shape::Horizontal] {
                let first = Crop::new(w, h, shape);
                for grip in Grip::SIDES.into_iter().chain([Grip::MOVE]) {
                    let mut c = first;
                    // One drag after the other, wild ones included.
                    for (dx, dy) in [(-90.0, -70.0), (40.0, 65.0), (5000.0, -5000.0), (-5000.0, 5000.0), (-33.3, 12.7)] {
                        c.drag(grip, c.area, dx, dy);
                        let (x, y, pw, ph) = c.pixels();
                        assert!(pw > 0 && ph > 0 && x + pw <= w && y + ph <= h, "{c:?}");
                        let off = shape.ratio().map_or(0.0, |r| (pw as f32 - ph as f32 * r).abs());
                        assert!(off <= 1.5 || w.min(h) < 9, "{c:?}");
                        assert!(shape != Shape::Square || pw == ph, "{c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn drags_and_shapes() {
        let mut c = Crop::new(1000, 600, Shape::Square);
        assert_eq!(c.pixels(), (200, 0, 600, 600));
        c.drag(Grip { h: -1, v: -1 }, c.area, 100.0, 100.0);
        assert_eq!(c.pixels(), (300, 100, 500, 500), "the other corner stays");
        c.set_shape(Shape::Free);
        assert_eq!(c.pixels(), (300, 100, 500, 500));
        c.drag(Grip { h: 1, v: 0 }, c.area, 150.0, 99.0);
        assert_eq!(c.pixels(), (300, 100, 650, 500), "only that side");
        c.drag(Grip::MOVE, c.area, -900.0, 10.0);
        assert_eq!(c.pixels(), (0, 100, 650, 500), "already at the bottom");
        c.set_shape(Shape::Vertical);
        assert_eq!(c.pixels(), (125, 0, 400, 600));
        c.set_shape(Shape::Horizontal);
        assert_eq!(c.pixels(), (0, 19, 1000, 563));
        assert!(!c.whole() && Crop::new(1000, 600, Shape::Free).whole());
    }
}
