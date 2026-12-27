//! Painting into memory: shapes, words, glyphs and pictures. No Wayland in here, so that views can be tested as pictures.
use crate::glyphs;
use cosmic_text::{Attrs, Buffer, CacheKey, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap};
use resvg::tiny_skia::{
    self, BlendMode, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point, PremultipliedColorU8, SpreadMode, Stroke, Transform,
};
use resvg::usvg;
use smooth_core::color::Color;
use smooth_core::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;

/// Words that were laid out before. Thrown away as a whole when there are too many.
struct Words {
    glyphs: Vec<(CacheKey, i32, i32)>,
    width: f32,
}
#[derive(PartialEq, Eq, Hash)]
struct WordsKey {
    text: String,
    size: u32,
    weight: u16,
    width: Option<u32>,
}

const WORDS_KEPT: usize = 600;

/// What painting needs and what is expensive to make. There is one for the whole program.
pub struct Painter {
    fonts: FontSystem,
    swash: SwashCache,
    family: String,
    words: HashMap<WordsKey, Rc<Words>>,
    glyphs: HashMap<(usize, u32, String), Rc<Pixmap>>,
}

impl Painter {
    /// `Err` when there is no font at all: nothing could be shown then.
    pub fn new(family: &str) -> Result<Painter, String> {
        let mut fonts = FontSystem::new();
        // The Nix package brings a font of its own, for a system that has none.
        if let Some(dir) = option_env!("SMOOTH_FONTS") {
            fonts.db_mut().load_fonts_dir(dir);
        }
        if fonts.db().is_empty() {
            return Err("no fonts are installed".into());
        }
        let mut p = Painter { fonts, swash: SwashCache::new(), family: String::new(), words: HashMap::new(), glyphs: HashMap::new() };
        p.set_family(family);
        Ok(p)
    }
    /// The first one of these that is installed: the user's, Inter, what the system calls sans-serif.
    pub fn set_family(&mut self, family: &str) {
        let has = |name: &str| self.fonts.db().faces().any(|f| f.families.iter().any(|n| n.0.eq_ignore_ascii_case(name)));
        self.family = [family.trim(), "Inter", "Inter Variable"].into_iter().find(|f| !f.is_empty() && has(f)).unwrap_or_default().to_string();
        self.words.clear();
    }
    fn words(&mut self, text: &str, size: f32, weight: u16, width: Option<f32>) -> Rc<Words> {
        let key = WordsKey { text: text.to_string(), size: (size * 16.0) as u32, weight, width: width.map(|w| w.max(0.0) as u32) };
        if let Some(w) = self.words.get(&key) {
            return w.clone();
        }
        let family = if self.family.is_empty() { Family::SansSerif } else { Family::Name(&self.family) };
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
        buffer.set_wrap(Wrap::None);
        if width.is_some() {
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        }
        buffer.set_size(width, None);
        // One line: a line break in the title of a window must not make a second one.
        let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        buffer.set_text(&line, &Attrs::new().family(family).weight(Weight(weight)), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut out = Words { glyphs: vec![], width: 0.0 };
        if let Some(run) = buffer.layout_runs().next() {
            out.width = run.line_w;
            for g in run.glyphs {
                let p = g.physical((0.0, 0.0), 1.0);
                out.glyphs.push((p.cache_key, p.x, p.y));
            }
        }
        if self.words.len() >= WORDS_KEPT {
            self.words.clear();
        }
        let out = Rc::new(out);
        self.words.insert(key, out.clone());
        out
    }
    fn glyph(&mut self, body: &'static str, px: u32, colour: Color) -> Option<Rc<Pixmap>> {
        let key = (body.as_ptr() as usize, px, colour.hex());
        if let Some(p) = self.glyphs.get(&key) {
            return Some(p.clone());
        }
        let pic = Rc::new(svg(glyphs::svg(body, &key.2).as_bytes(), px)?);
        self.glyphs.insert(key, pic.clone());
        Some(pic)
    }
}

/// An SVG picture as large as fits into a square.
pub fn svg(data: &[u8], px: u32) -> Option<Pixmap> {
    let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let mut out = Pixmap::new(px, px)?;
    let size = tree.size();
    let k = (px as f32 / size.width()).min(px as f32 / size.height());
    let at = Transform::from_translate((px as f32 - size.width() * k) / 2.0, (px as f32 - size.height() * k) / 2.0).pre_scale(k, k);
    resvg::render(&tree, at, &mut out.as_mut());
    Some(out)
}

/// A picture made of plain RGBA, brought to a square of that size.
pub fn fit(pic: image::RgbaImage, px: u32) -> Option<Pixmap> {
    if pic.width() == 0 || pic.height() == 0 || px == 0 {
        return None;
    }
    let k = (px as f32 / pic.width() as f32).min(px as f32 / pic.height() as f32);
    let (w, h) = (((pic.width() as f32 * k).round() as u32).clamp(1, px), ((pic.height() as f32 * k).round() as u32).clamp(1, px));
    let small = if (w, h) == pic.dimensions() { pic } else { image::imageops::resize(&pic, w, h, image::imageops::FilterType::Triangle) };
    let mut out = Pixmap::new(px, px)?;
    let (left, top) = ((px - w) / 2, (px - h) / 2);
    for (x, y, p) in small.enumerate_pixels() {
        out.pixels_mut()[((y + top) * px + x + left) as usize] = tiny_skia::ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
    }
    Some(out)
}

fn sk(c: Color) -> tiny_skia::Color {
    let q = |v: f32| v.clamp(0.0, 1.0);
    tiny_skia::Color::from_rgba(q(c.r), q(c.g), q(c.b), q(c.a)).unwrap_or(tiny_skia::Color::TRANSPARENT)
}

fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let q = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    // How far the handles of a quarter circle reach.
    let k = q * 0.552_284_8;
    let (l, t, right, b) = (r.x, r.y, r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + q, t);
    p.line_to(right - q, t);
    p.cubic_to(right - q + k, t, right, t + q - k, right, t + q);
    p.line_to(right, b - q);
    p.cubic_to(right, b - q + k, right - q + k, b, right - q, b);
    p.line_to(l + q, b);
    p.cubic_to(l + q - k, b, l, b - q + k, l, b - q);
    p.line_to(l, t + q);
    p.cubic_to(l, t + q - k, l + q - k, t, l + q, t);
    p.close();
    p.finish()
}

/// Something to paint on. Everything is given in units of the interface; `k` turns them into pixels.
pub struct Canvas {
    pub pic: Pixmap,
    pub k: f32,
    /// What the left upper corner shows. Only a scrolled list starts elsewhere than at zero.
    from: (f32, f32),
}

impl Canvas {
    pub fn new(w: f32, h: f32, k: f32) -> Option<Canvas> {
        Some(Canvas { pic: Pixmap::new((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32)?, k, from: (0.0, 0.0) })
    }
    /// Another one that shows `r` of this one, for a list that is cut off at its edges.
    pub fn window(&self, r: Rect) -> Option<Canvas> {
        Some(Canvas { from: (r.x, r.y), ..Canvas::new(r.w, r.h, self.k)? })
    }
    pub fn put(&mut self, window: &Canvas) {
        let at = self.px(rect(window.from.0, window.from.1, 0.0, 0.0));
        self.pic.draw_pixmap(at.x.round() as i32, at.y.round() as i32, window.pic.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    fn px(&self, r: Rect) -> Rect {
        r.offset(-self.from.0, -self.from.1).scale(self.k)
    }
    pub fn fill(&mut self, r: Rect, radius: f32, c: Color) {
        self.shade(r, radius, c, c);
    }
    /// A colour at the top that becomes another one at the bottom.
    pub fn shade(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let q = self.px(r);
        let Some(path) = rounded(q, radius * self.k) else { return };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        let stops = vec![GradientStop::new(0.0, sk(top)), GradientStop::new(1.0, sk(bottom))];
        let blend = (top != bottom).then(|| LinearGradient::new(Point::from_xy(0.0, q.y), Point::from_xy(0.0, q.bottom()), stops, SpreadMode::Pad, Transform::identity())).flatten();
        match blend {
            Some(s) => paint.shader = s,
            None => paint.set_color(sk(top)),
        }
        self.pic.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    pub fn outline(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let half = width / 2.0;
        let Some(path) = rounded(self.px(r.inset(half, half)), (radius - half) * self.k) else { return };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(sk(c));
        self.pic.stroke_path(&path, &paint, &Stroke { width: width * self.k, ..Stroke::default() }, Transform::identity(), None);
    }
    /// Part of a circle, from the top and clockwise. `share` is 0 to 1.
    pub fn ring(&mut self, r: Rect, width: f32, share: f32, c: Color) {
        let q = self.px(r);
        let radius = (q.w.min(q.h) - width * self.k) / 2.0;
        let steps = (48.0 * share.clamp(0.0, 1.0)).ceil() as usize;
        if steps == 0 || radius <= 0.0 {
            return;
        }
        let mut p = PathBuilder::new();
        for i in 0..=steps {
            let a = std::f32::consts::TAU * share.min(1.0) * i as f32 / steps as f32;
            let (x, y) = (q.cx() + radius * a.sin(), q.cy() - radius * a.cos());
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
        self.stroke(p, width, c);
    }
    /// A line through values from 0 to 1, spread over the width.
    pub fn graph(&mut self, r: Rect, values: &[f32], c: Color) {
        if values.len() < 2 {
            return;
        }
        let q = self.px(r);
        let mut p = PathBuilder::new();
        for (i, v) in values.iter().enumerate() {
            let (x, y) = (q.x + q.w * i as f32 / (values.len() - 1) as f32, q.bottom() - q.h * v.clamp(0.0, 1.0));
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
        self.stroke(p, 1.5, c);
    }
    fn stroke(&mut self, p: PathBuilder, width: f32, c: Color) {
        let Some(path) = p.finish() else { return };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(sk(c));
        self.pic.stroke_path(&path, &paint, &Stroke { width: width * self.k, line_cap: LineCap::Round, ..Stroke::default() }, Transform::identity(), None);
    }
    pub fn glyph(&mut self, p: &mut Painter, body: &'static str, r: Rect, size: f32, c: Color) {
        let px = (size * self.k).round().max(1.0) as u32;
        // The colour without its opacity, or every shade of a fading glyph would be kept.
        let Some(pic) = p.glyph(body, px, c.alpha(1.0)) else { return };
        self.stamp(&pic, r, c.a);
    }
    /// A picture in the middle of `r`, pixel by pixel.
    pub fn stamp(&mut self, pic: &Pixmap, r: Rect, opacity: f32) {
        let q = self.px(r);
        let (x, y) = ((q.cx() - pic.width() as f32 / 2.0).round() as i32, (q.cy() - pic.height() as f32 / 2.0).round() as i32);
        let paint = PixmapPaint { opacity, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Nearest };
        self.pic.draw_pixmap(x, y, pic.as_ref(), &paint, Transform::identity(), None);
    }
    /// The width of the words, without cutting them.
    pub fn measure(&self, p: &mut Painter, text: &str, size: f32, weight: u16) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        p.words(text, size * self.k, weight, None).width / self.k
    }
    /// One line, cut with an ellipsis where it does not fit. `align` is 0 for left, 0.5 for the middle, 1 for right.
    pub fn text(&mut self, p: &mut Painter, text: &str, r: Rect, (size, weight): (f32, u16), c: Color, align: f32) {
        if text.is_empty() || r.w < 1.0 {
            return;
        }
        let q = self.px(r);
        let mut words = p.words(text, size * self.k, weight, None);
        if words.width > q.w {
            words = p.words(text, size * self.k, weight, Some(q.w));
        }
        let left = (q.x + (q.w - words.width).max(0.0) * align).round() as i32;
        // The line is 1.25 high; its middle is the middle of the place.
        let top = (q.cy() - size * self.k * 0.625).round() as i32;
        let base = top + baseline(size * self.k);
        for (key, x, y) in &words.glyphs {
            let Some(image) = p.swash.get_image(&mut p.fonts, *key) else { continue };
            let at = (left + x + image.placement.left, base + y - image.placement.top);
            blend(&mut self.pic, at, image, c);
        }
    }
}

/// From the top of the line to the feet of the letters.
fn baseline(size: f32) -> i32 {
    (size * 0.98).round() as i32
}

/// Puts one letter on the picture, in the colour given or, for an emoji, in its own.
fn blend(pic: &mut Pixmap, at: (i32, i32), image: &cosmic_text::SwashImage, c: Color) {
    let (w, h) = (pic.width() as i32, pic.height() as i32);
    let (iw, ih) = (image.placement.width as i32, image.placement.height as i32);
    let over = |under: PremultipliedColorU8, r: f32, g: f32, b: f32, a: f32| {
        let m = |s: f32, d: u8| (s * 255.0 + d as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        let alpha = m(a, under.alpha());
        PremultipliedColorU8::from_rgba(m(r, under.red()).min(alpha), m(g, under.green()).min(alpha), m(b, under.blue()).min(alpha), alpha).unwrap_or(under)
    };
    let pixels = pic.pixels_mut();
    for y in 0..ih {
        for x in 0..iw {
            let (px, py) = (at.0 + x, at.1 + y);
            if px < 0 || py < 0 || px >= w || py >= h {
                continue;
            }
            let i = (y * iw + x) as usize;
            let to = &mut pixels[(py * w + px) as usize];
            match image.content {
                SwashContent::Mask => {
                    let Some(m) = image.data.get(i).filter(|m| **m > 0) else { continue };
                    let a = *m as f32 / 255.0 * c.a;
                    *to = over(*to, c.r * a, c.g * a, c.b * a, a);
                }
                SwashContent::Color | SwashContent::SubpixelMask => {
                    let Some(p) = image.data.get(i * 4..i * 4 + 4) else { continue };
                    let a = p[3] as f32 / 255.0 * c.a;
                    let f = |v: u8| v as f32 / 255.0 * a;
                    *to = over(*to, f(p[0]), f(p[1]), f(p[2]), a);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_a_picture() {
        for g in [glyphs::APPS, glyphs::PIN, glyphs::POWER, glyphs::PREVIOUS, glyphs::WIFI, glyphs::SUN, glyphs::TARGET, glyphs::RESTART, glyphs::WIRED, glyphs::CHIP] {
            let pic = svg(glyphs::svg(g, "#ffffff").as_bytes(), 24).expect(g);
            assert!(pic.pixels().iter().any(|p| p.alpha() > 0), "{g}");
        }
    }
    #[test]
    fn a_rounded_box_leaves_its_corners_free() {
        let mut c = Canvas::new(40.0, 20.0, 2.0).unwrap();
        c.fill(rect(0.0, 0.0, 40.0, 20.0), 10.0, Color::WHITE);
        assert_eq!((c.pic.width(), c.pic.height()), (80, 40));
        assert_eq!(c.pic.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(c.pic.pixel(40, 20).unwrap().alpha(), 255);
        c.fill(rect(5.0, 5.0, -3.0, 4.0), 2.0, Color::WHITE);
    }
    #[test]
    fn a_wide_picture_keeps_its_shape() {
        let pic = image::RgbaImage::from_pixel(200, 100, image::Rgba([255, 0, 0, 255]));
        let out = fit(pic, 32).unwrap();
        assert_eq!((out.pixel(16, 2).unwrap().alpha(), out.pixel(16, 16).unwrap().red()), (0, 255));
        assert!(fit(image::RgbaImage::new(0, 4), 32).is_none());
    }
}
