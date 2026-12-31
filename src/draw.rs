//! Vector primitives in 96-DPI layout units. Also used to draw the embedded artwork.
#![allow(dead_code)]
use tiny_skia::*;

pub type Ink = u32;
pub fn color(c: Ink) -> Color {
    Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)
}
pub fn paint(c: Ink) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p
}
pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w * 0.5).min(h * 0.5);
    if r <= 0. {
        return PathBuilder::from_rect(Rect::from_xywh(x, y, w, h).unwrap());
    }
    let d = r * 0.5522848;
    let (b, t) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(b - r, y);
    p.cubic_to(b - r + d, y, b, y + r - d, b, y + r);
    p.line_to(b, t - r);
    p.cubic_to(b, t - r + d, b - r + d, t, b - r, t);
    p.line_to(x + r, t);
    p.cubic_to(x + r - d, t, x, t - r + d, x, t - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - d, x + r - d, y, x + r, y);
    p.close();
    p.finish().unwrap()
}
pub fn lines(points: &[(f32, f32)], close: bool) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        p.line_to(x, y)
    }
    if close {
        p.close()
    }
    p.finish().unwrap()
}
pub struct Canvas {
    pub img: Pixmap,
    pub scale: f32,
}
impl Canvas {
    pub fn new(w: u32, h: u32, scale: f32) -> Self {
        Self {
            img: Pixmap::new(w, h).unwrap(),
            scale,
        }
    }
    pub fn trans(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }
    pub fn shape(&mut self, path: &Path, p: &Paint<'_>) {
        self.img
            .fill_path(path, p, FillRule::Winding, self.trans(), None);
    }
    pub fn fill(&mut self, path: &Path, c: Ink) {
        self.shape(path, &paint(c))
    }
    pub fn alpha(&mut self, path: &Path, c: Ink, a: f32) {
        let mut p = paint(c);
        let mut tint = color(c);
        tint.set_alpha(a);
        p.set_color(tint);
        self.shape(path, &p)
    }
    pub fn stroke(&mut self, path: &Path, c: Ink, w: f32) {
        let s = Stroke {
            width: w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.img
            .stroke_path(path, &paint(c), &s, self.trans(), None)
    }
    pub fn line(&mut self, points: &[(f32, f32)], c: Ink, w: f32) {
        self.stroke(&lines(points, false), c, w)
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Ink) {
        self.fill(&rounded(x, y, w, h, r), c)
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        self.fill(&PathBuilder::from_circle(x, y, r).unwrap(), c)
    }
    pub fn grad(&mut self, path: &Path, a: (f32, f32), b: (f32, f32), stops: &[(f32, Ink)]) {
        let sh = LinearGradient::new(
            Point::from_xy(a.0, a.1),
            Point::from_xy(b.0, b.1),
            stops
                .iter()
                .map(|&(t, c)| GradientStop::new(t, color(c)))
                .collect(),
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap();
        self.shape(
            path,
            &Paint {
                shader: sh,
                ..Default::default()
            },
        )
    }
    pub fn star(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        let d = r * 0.23;
        self.fill(
            &lines(
                &[
                    (x, y - r),
                    (x + d, y - d),
                    (x + r, y),
                    (x + d, y + d),
                    (x, y + r),
                    (x - d, y + d),
                    (x - r, y),
                    (x - d, y - d),
                ],
                true,
            ),
            c,
        )
    }
    pub fn moon(&mut self, x: f32, y: f32, r: f32, c: Ink) {
        let mut p = PathBuilder::new();
        p.move_to(x + 0.22 * r, y - r);
        p.cubic_to(
            x - 0.95 * r,
            y - 1.22 * r,
            x - 1.5 * r,
            y + 0.34 * r,
            x - 0.48 * r,
            y + 0.89 * r,
        );
        p.cubic_to(
            x + 0.2 * r,
            y + 1.25 * r,
            x + 0.92 * r,
            y + 0.84 * r,
            x + r,
            y + 0.19 * r,
        );
        p.cubic_to(
            x + 0.3 * r,
            y + 0.46 * r,
            x - 0.22 * r,
            y - 0.42 * r,
            x + 0.22 * r,
            y - r,
        );
        p.close();
        self.fill(&p.finish().unwrap(), c)
    }
}
