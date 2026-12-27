//! Drawing a view and, in the same pass, writing down what can be clicked in it.
use crate::draw::{Canvas, Painter};
use crate::glyphs as g;
use crate::state::*;
use smooth_core::color::{Color, Palette};
use smooth_core::edit::TextBox;
use smooth_core::{rect, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub r: Rect,
    pub radius: f32,
    pub label: String,
    pub act: Act,
    /// The right button.
    pub alt: Act,
}

/// What a pass of drawing leaves behind.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub spots: Vec<Spot>,
    /// How far the list in it can be scrolled.
    pub scroll_max: f32,
}

pub struct Ui<'a> {
    pub st: &'a State,
    pub p: &'a mut Painter,
    pub canvas: Canvas,
    pub c: Palette,
    /// Where the pointer is, in the units of this canvas.
    pub pointer: Option<(f32, f32)>,
    /// The place the keyboard is at.
    pub focus: Option<usize>,
    pub scroll: f32,
    /// The width of the pill while it is on its way to another one.
    pub pill: Option<f32>,
    /// The part that can be seen. What is outside of it cannot be clicked.
    clip: Option<Rect>,
    pub out: Out,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    Primary,
}

impl<'a> Ui<'a> {
    pub fn new(st: &'a State, p: &'a mut Painter, canvas: Canvas) -> Ui<'a> {
        Ui { st, p, canvas, c: st.palette, pointer: None, focus: None, scroll: 0.0, pill: None, clip: None, out: Out::default() }
    }
    pub fn text(&mut self, t: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.canvas.text(self.p, t, r, (size, weight), c, 0.0);
    }
    pub fn center(&mut self, t: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.canvas.text(self.p, t, r, (size, weight), c, 0.5);
    }
    pub fn right(&mut self, t: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.canvas.text(self.p, t, r, (size, weight), c, 1.0);
    }
    pub fn measure(&mut self, t: &str, size: f32, weight: u16) -> f32 {
        self.canvas.measure(self.p, t, size, weight)
    }
    pub fn glyph(&mut self, glyph: &'static str, r: Rect, size: f32, c: Color) {
        self.canvas.glyph(self.p, glyph, r, size, c);
    }
    pub fn card(&mut self, r: Rect, radius: f32) {
        self.canvas.fill(r, radius, self.c.card);
    }
    /// Somewhere to click. Lights up under the pointer.
    pub fn spot(&mut self, r: Rect, radius: f32, label: &str, act: Act) -> &mut Spot {
        let seen = self.clip.map_or(r, |c| {
            let (x, y) = (r.x.max(c.x), r.y.max(c.y));
            rect(x, y, (r.right().min(c.right()) - x).max(0.0), (r.bottom().min(c.bottom()) - y).max(0.0))
        });
        if self.pointer.is_some_and(|(x, y)| seen.contains(x, y)) {
            self.canvas.fill(r, radius, self.c.glow);
        }
        if self.focus == Some(self.out.spots.len()) {
            self.canvas.outline(r, radius, 2.0, self.c.accent);
        }
        self.out.spots.push(Spot { r: seen, radius, label: label.into(), act, alt: Act::None });
        let last = self.out.spots.len() - 1;
        &mut self.out.spots[last]
    }
    pub fn icon_button(&mut self, r: Rect, glyph: &'static str, label: &str, act: Act) -> &mut Spot {
        let c = self.c.text;
        self.glyph(glyph, r, 17.0, c);
        self.spot(r, r.h / 2.0, label, act)
    }
    pub fn button(&mut self, r: Rect, glyph: Option<&'static str>, label: &str, kind: Kind, act: Act) {
        let (back, fore) = if kind == Kind::Primary { (self.c.accent, self.c.on_accent) } else { (self.c.track, self.c.text) };
        self.canvas.fill(r, r.h / 2.0, back);
        let w = self.measure(label, 12.5, 600).min(r.w - 16.0);
        let mut x = r.cx() - w / 2.0;
        if let Some(gl) = glyph {
            self.glyph(gl, rect(x - 11.0, r.y, 15.0, r.h), 15.0, fore);
            x += 9.0;
        }
        self.text(label, rect(x, r.y, w + 1.0, r.h), 12.5, 600, fore);
        self.spot(r, r.h / 2.0, label, act);
    }
    pub fn slider(&mut self, r: Rect, v: f32, glyph: &'static str, label: &str, slide: Slide) {
        self.canvas.fill(r, r.h / 2.0, self.c.track);
        let w = r.h + (r.w - r.h) * v.clamp(0.0, 1.0);
        self.canvas.fill(rect(r.x, r.y, w, r.h), r.h / 2.0, self.c.accent);
        self.glyph(glyph, rect(r.x, r.y, r.h, r.h), 17.0, self.c.on_accent);
        self.spot(r, r.h / 2.0, label, Act::Slide(slide));
    }
    /// A line to write in.
    pub fn field(&mut self, r: Rect, f: Field, hint: &str, glyph: Option<&'static str>, size: f32) {
        let on = self.st.field == Some(f);
        self.canvas.fill(r, 13.0, self.c.well);
        if on {
            self.canvas.outline(r, 13.0, 1.0, self.c.accent.alpha(0.55));
        }
        self.spot(r, 13.0, hint, Act::Field(f));
        let mut a = r.inset(12.0, 0.0);
        if let Some(gl) = glyph {
            self.glyph(gl, a.cut_left(18.0), 17.0, self.c.dim);
            a.cut_left(9.0);
        }
        let empty = TextBox::default();
        let t = self.st.drafts.get(&f).unwrap_or(&empty);
        if t.is_empty() {
            self.text(hint, a, size, 400, self.c.faint);
        }
        let shown = t.display_text();
        let caret = self.measure(&t.before(t.caret), size, 400);
        // What is longer than the field moves along with the caret.
        let shift = (caret + 2.0 - a.w).max(0.0);
        if on {
            let (from, to) = t.selection();
            if from != to {
                let (x, end) = (self.measure(&t.before(from), size, 400), self.measure(&t.before(to), size, 400));
                let (x, end) = ((x - shift).max(0.0), (end - shift).min(a.w));
                self.canvas.fill(rect(a.x + x, r.cy() - 11.0, end - x, 22.0), 3.0, self.c.accent.alpha(0.4));
            }
        }
        if shift == 0.0 {
            self.text(&shown, a, size, 400, self.c.text);
        } else if let Some(window) = self.canvas.window(a) {
            let whole = std::mem::replace(&mut self.canvas, window);
            let w = self.measure(&shown, size, 400) + 4.0;
            self.text(&shown, rect(a.x - shift, a.y, w, a.h), size, 400, self.c.text);
            let window = std::mem::replace(&mut self.canvas, whole);
            self.canvas.put(&window);
        }
        if on {
            self.canvas.fill(rect(a.x + caret - shift, r.cy() - 9.0, 1.5, 18.0), 0.7, self.c.accent);
        }
    }
    /// A list that is longer than its place. `body` draws all of it, from the top of the place it gets.
    pub fn list(&mut self, r: Rect, height: f32, body: impl FnOnce(&mut Ui, Rect)) {
        let max = (height - r.h).max(0.0);
        self.out.scroll_max = max;
        let scroll = self.scroll.clamp(0.0, max);
        let Some(window) = self.canvas.window(r) else { return };
        let whole = std::mem::replace(&mut self.canvas, window);
        self.clip = Some(r);
        body(self, rect(r.x, r.y - scroll, r.w, height));
        self.clip = None;
        let window = std::mem::replace(&mut self.canvas, whole);
        self.canvas.put(&window);
        if max > 0.0 {
            let h = (r.h * r.h / height).max(24.0);
            self.canvas.fill(rect(r.right() + 4.0, r.y + (r.h - h) * scroll / max, 3.0, h), 1.5, self.c.track);
        }
    }
    /// Whether a line of a list can be seen at all. Of hundreds of apps only those are drawn.
    pub fn visible(&self, r: Rect) -> bool {
        self.clip.is_none_or(|c| r.bottom() > c.y && r.y < c.bottom())
    }
    /// The picture of an app, or its first letter while there is none.
    pub fn app(&mut self, id: &str, r: Rect) {
        let px = (r.w * self.canvas.k).round() as u32;
        if let Some(pic) = self.st.picture(self.st.app_icon(id), px) {
            return self.canvas.stamp(&pic, r, 1.0);
        }
        let name = self.st.app_name(id);
        self.letter(&name, r);
    }
    pub fn letter(&mut self, name: &str, r: Rect) {
        self.canvas.fill(r, r.w * 0.28, self.c.track);
        let first: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        self.center(&first, r, r.w * 0.48, 600, self.c.text);
    }
    pub fn icon(&mut self, i: &Icon, r: Rect) {
        match i {
            Icon::App(id) => self.app(id, r),
            Icon::Glyph(gl) => {
                self.canvas.fill(r, r.w * 0.28, self.c.track);
                self.glyph(gl, r, r.w * 0.58, self.c.text);
            }
        }
    }
    pub fn close(&mut self, r: Rect, label: &str, act: Act) {
        self.glyph(g::CLOSE, r, 13.0, self.c.dim);
        self.spot(r.center(24.0, 24.0), 12.0, label, act);
    }
}
