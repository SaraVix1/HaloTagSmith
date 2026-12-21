//! The picture in the crop dialog with the box over it. What a drag does to the
//! box is up to `tagsmith_core::crop`.

use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Stroke};
use iced::widget::{image, stack, Canvas};
use iced::{mouse, Color, Element, Point, Rectangle, Renderer, Size, Theme};
use tagsmith_core::crop::{Area, Crop, Grip};

use crate::app::Message;
use crate::theme::a;

/// The picture's room on screen.
pub const MOST: Size = Size::new(620.0, 380.0);
const HANDLE: f32 = 10.0;

pub fn view<'a>(picture: &image::Handle, crop: &Crop) -> Element<'a, Message> {
    let scale = (MOST.width / crop.width).min(MOST.height / crop.height);
    let (w, h) = (crop.width * scale, crop.height * scale);
    let shown = image(picture.clone()).width(w).height(h).content_fit(iced::ContentFit::Fill);
    stack![shown, Canvas::new(CropBox { crop: *crop, scale }).width(w).height(h)].into()
}

struct CropBox {
    crop: Crop,
    /// Screen pixels to one of the picture.
    scale: f32,
}

impl CropBox {
    /// On screen.
    fn area(&self) -> Rectangle {
        let Area { x, y, w, h } = self.crop.area;
        Rectangle::new(Point::new(x * self.scale, y * self.scale), Size::new(w * self.scale, h * self.scale))
    }

    fn handle(&self, g: Grip) -> Point {
        let r = self.area();
        Point::new(r.center_x() + g.h as f32 * r.width / 2.0, r.center_y() + g.v as f32 * r.height / 2.0)
    }

    fn hit(&self, p: Point) -> Option<Grip> {
        const REACH: f32 = HANDLE / 2.0 + 3.0;
        let r = self.area();
        let near = |g: &Grip| {
            let c = self.handle(*g);
            // The whole length of a side can be dragged, not only its handle.
            let x = if g.h == 0 { p.x >= r.x && p.x <= r.x + r.width } else { (p.x - c.x).abs() <= REACH };
            let y = if g.v == 0 { p.y >= r.y && p.y <= r.y + r.height } else { (p.y - c.y).abs() <= REACH };
            x && y
        };
        // (Corners come first.)
        Grip::SIDES.into_iter().find(near).or_else(|| r.contains(p).then_some(Grip::MOVE))
    }
}

impl canvas::Program<Message> for CropBox {
    /// What is dragged, from where, and the area then.
    type State = Option<(Grip, Point, Area)>;

    fn update(&self, drag: &mut Self::State, event: &iced::Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Message>> {
        let iced::Event::Mouse(event) = event else { return None };
        match event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let p = cursor.position_in(bounds)?;
                *drag = Some((self.hit(p)?, p, self.crop.area));
                Some(Action::capture())
            }
            mouse::Event::CursorMoved { .. } => {
                let (grip, from, area) = (*drag)?;
                let p = cursor.position_from(bounds.position())?;
                let mut c = self.crop;
                c.drag(grip, area, (p.x - from.x) / self.scale, (p.y - from.y) / self.scale);
                Some(Action::publish(Message::CropTo(c.area)).and_capture())
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => drag.take().map(|_| Action::capture()),
            _ => None,
        }
    }

    fn draw(&self, _: &Self::State, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let r = self.area();
        let (w, h) = (bounds.width, bounds.height);
        let mut veil = |x, y, w: f32, h: f32| f.fill_rectangle(Point::new(x, y), Size::new(w.max(0.0), h.max(0.0)), a(Color::BLACK, 0.55));
        veil(0.0, 0.0, w, r.y);
        veil(0.0, r.y + r.height, w, h - r.y - r.height);
        veil(0.0, r.y, r.x, r.height);
        veil(r.x + r.width, r.y, w - r.x - r.width, r.height);
        f.stroke(&Path::rectangle(r.position(), r.size()), Stroke::default().with_width(1.0).with_color(a(Color::WHITE, 0.8)));
        for g in Grip::SIDES {
            let c = self.handle(g);
            // Those at the picture's edge stay whole.
            let at = |c: f32, of: f32| (c - HANDLE / 2.0).clamp(0.0, (of - HANDLE).max(0.0));
            f.fill_rectangle(Point::new(at(c.x, w), at(c.y, h)), Size::new(HANDLE, HANDLE), Color::WHITE);
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, drag: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let over = || cursor.position_in(bounds).and_then(|p| self.hit(p));
        match drag.map(|d| d.0).or_else(over) {
            None => mouse::Interaction::default(),
            Some(Grip::MOVE) => mouse::Interaction::Grab,
            Some(Grip { v: 0, .. }) => mouse::Interaction::ResizingHorizontally,
            Some(Grip { h: 0, .. }) => mouse::Interaction::ResizingVertically,
            Some(g) if g.h == g.v => mouse::Interaction::ResizingDiagonallyDown,
            Some(_) => mouse::Interaction::ResizingDiagonallyUp,
        }
    }
}
