//! **Small moulded parts**: the transport row's buttons, and the frames and
//! note discs of the theory view, drawn by one hand.
//!
//! A part is a silhouette and a few rings of it: a soft shadow on the panel it
//! stands on, a wall in shade, a chamfer that catches the light by the way it
//! faces, and a face. The light comes from straight above, as it does on every
//! knob and recess in the app, so the tone of a facet is nothing but how far
//! up it points.
//!
//! Every tone is a MEASURED contrast step from the surface it belongs to, and
//! the lit side never steps further than the shaded side can. That is
//! `recorder_panel::recess_bevel`'s rule, for the reason written there: a fixed
//! multiplier is not a fixed amount of shading, and a part shaded by one looks
//! deep on some themes and flat on the rest.
//!
//! No clock, no input, no texture: one mesh per list of parts, with its own
//! antialiasing. egui feathers the shapes it tessellates itself and leaves a
//! mesh alone, so every outline here ends in one more ring half a pixel out
//! with no colour in it.

use crate::recorder_panel::{contrast_ratio, toward};
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};

/// `c` moved toward `to` until it stands `want`:1 off where it started, or as
/// far as there is to go.
///
/// Found by halving, from the colour itself. `recess_bevel` walks in steps of
/// a hundredth, which is right for the hair of shading it wants and cannot
/// make a bigger one: a hundredth of a dark channel rounds to nothing, and the
/// walk stands still.
pub fn step(c: Color32, to: Color32, want: f32) -> Color32 {
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..8 {
        let t = (lo + hi) * 0.5;
        if contrast_ratio(toward(c, to, t), c) >= want {
            hi = t;
        } else {
            lo = t;
        }
    }
    toward(c, to, hi)
}

/// The lit and the shaded tone of `c`, equally far from it on every theme.
/// The shadow says how far: next to black there is little room under a colour,
/// and a light edge with no dark one opposite is a drawn line and not a slope.
pub fn tones(c: Color32, want: f32) -> (Color32, Color32) {
    let lo = step(c, Color32::BLACK, want);
    (step(c, Color32::WHITE, contrast_ratio(lo, c).min(want)), lo)
}

/// The shadow that takes `ground` down by `want`:1, as black to lay over it.
/// Capped at 60 percent: on a near-black panel no shadow reaches the step, and
/// a black smudge that tries is worse than none.
pub fn shadow_on(ground: Color32, want: f32) -> Color32 {
    let (mut lo, mut hi) = (0.0_f32, 0.6_f32);
    for _ in 0..7 {
        let t = (lo + hi) * 0.5;
        if contrast_ratio(toward(ground, Color32::BLACK, t), ground) >= want {
            hi = t;
        } else {
            lo = t;
        }
    }
    Color32::from_black_alpha((hi * 255.0) as u8)
}

/// `r` on the pixel grid, so its straight edges are one pixel sharp. The SIZE
/// is rounded and then placed: rounding the four edges instead lands a square
/// one pixel off square every other time.
pub fn snap(r: Rect, px: f32) -> Rect {
    let on = |v: f32| (v / px).round() * px;
    let size = Vec2::new(on(r.width()), on(r.height()));
    Rect::from_min_size(
        Pos2::new(on(r.center().x - size.x * 0.5), on(r.center().y - size.y * 0.5)),
        size,
    )
}

/// One device pixel, in points.
pub fn pixel(painter: &Painter) -> f32 {
    1.0 / painter.ctx().pixels_per_point().max(0.5)
}

/// One vertex of a silhouette, measured from the silhouette's own origin.
#[derive(Clone, Copy)]
struct Pt {
    /// Where the corner would be if it were sharp.
    v: Vec2,
    /// Which way, and how far per point of inset, that corner moves.
    miter: Vec2,
    /// Which way the surface faces here.
    n: Vec2,
    /// The corner's radius: it grows as the outline moves out and is used up as
    /// it moves in. Negative for a corner that folds INWARD, like the root of a
    /// gear's tooth, which has none and stays sharp either way.
    r: f32,
}

/// A closed outline that knows its own insets, so a rim is one width all the
/// way round any shape and a chamfer follows every corner.
pub struct Sil {
    pts: Vec<Pt>,
    c: Pos2,
}

impl Sil {
    /// A circle, in enough flats that none of them stands a quarter of a pixel
    /// off it.
    pub fn circle(c: Pos2, r: f32, px: f32) -> Self {
        let flats = (std::f32::consts::PI / (1.0 - 0.25 / (r / px).max(1.0)).acos()).ceil();
        let n = flats.clamp(10.0, 64.0) as usize;
        let pts = (0..n)
            .map(|i| {
                let (s, k) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
                Pt { v: Vec2::ZERO, miter: Vec2::ZERO, n: Vec2::new(s, -k), r }
            })
            .collect();
        Self { pts, c }
    }

    /// Corners clockwise on the screen, each with its radius and `flats` flats
    /// round it. `c` is any point that sees the whole outline.
    pub fn poly(corners: &[(Pos2, f32)], flats: usize, c: Pos2) -> Self {
        let n = corners.len();
        let mut pts = Vec::with_capacity(n * (flats + 1));
        for i in 0..n {
            let (v, r) = corners[i];
            let d0 = (v - corners[(i + n - 1) % n].0).normalized();
            let d1 = (corners[(i + 1) % n].0 - v).normalized();
            // Clockwise with y down: the outside is to the left of travel.
            let (n0, n1) = (Vec2::new(d0.y, -d0.x), Vec2::new(d1.y, -d1.x));
            let miter = (n0 + n1) / (1.0 + n0.dot(n1)).max(0.2);
            let r = if d0.x * d1.y - d0.y * d1.x < 0.0 { -1.0 } else { r };
            for k in 0..=flats {
                let t = k as f32 / flats.max(1) as f32;
                let nk = (n0 * (1.0 - t) + n1 * t).normalized();
                pts.push(Pt { v: v - c, miter, n: nk, r });
            }
        }
        Self { pts, c }
    }

    pub fn rect(r: Rect, radius: f32, flats: usize) -> Self {
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
        Self::poly(&corners.map(|p| (p, radius)), flats, r.center())
    }

    /// The same outline somewhere else, for a diagram whose notes are thirty of
    /// one disc.
    pub fn move_to(&mut self, c: Pos2) {
        self.c = c;
    }
}

/// What a part is made of, in this light.
#[derive(Clone, Copy)]
pub struct Mat {
    pub face: Color32,
    pub wall: Color32,
    hi: Color32,
    lo: Color32,
    crown_hi: Color32,
    crown_lo: Color32,
}

impl Mat {
    /// `bevel`: how far a facet that points straight up steps from the face.
    /// `crown`: the same for the face's own swell, from its middle to its edge.
    pub fn new(face: Color32, wall: Color32, bevel: f32, crown: f32) -> Self {
        let (hi, lo) = tones(face, bevel);
        let (crown_hi, crown_lo) = tones(face, crown);
        Self { face, wall, hi, lo, crown_hi, crown_lo }
    }

    /// The same part with the top of its face carried `t` of the way to white:
    /// what a lamp behind a coloured cap looks like, where a painted face only
    /// turns a little to the light.
    pub fn glowing(self, t: f32) -> Self {
        Self { crown_hi: toward(self.face, Color32::WHITE, t), ..self }
    }

    /// The same part pushed in: a hollow is lit along its foot, where the light
    /// still reaches, and dark along its top.
    pub fn turned(self) -> Self {
        Self { hi: self.lo, lo: self.hi, crown_hi: self.crown_lo, crown_lo: self.crown_hi, ..self }
    }

    /// The same part in another wall.
    pub fn walled(self, wall: Color32) -> Self {
        Self { wall, ..self }
    }

    /// A slope's tone, by the way it faces: straight up is lit, straight down
    /// is shaded, and a side that faces neither turns away a little.
    fn facet(&self, n: Vec2) -> Color32 {
        let k = -n.y - 0.22 * (1.0 - n.y.abs());
        if k >= 0.0 {
            toward(self.face, self.hi, k)
        } else {
            toward(self.face, self.lo, (-k).min(1.0))
        }
    }

    /// The face's tone `k` of the way from its middle to its foot, or to its
    /// top where `k` is negative.
    fn crown(&self, k: f32) -> Color32 {
        let k = k.clamp(-1.0, 1.0);
        if k <= 0.0 {
            toward(self.face, self.crown_hi, -k)
        } else {
            toward(self.face, self.crown_lo, k)
        }
    }
}

/// The mesh a list of parts is built in.
pub struct Cast {
    mesh: Mesh,
    px: f32,
}

impl Cast {
    pub fn new(painter: &Painter) -> Self {
        Self::at_pixel(pixel(painter))
    }

    /// A cast for a screen whose pixels are `px` points across.
    pub fn at_pixel(px: f32) -> Self {
        Self { mesh: Mesh::default(), px }
    }

    /// One device pixel, in points: what the smallest wall and chamfer are.
    pub fn px(&self) -> f32 {
        self.px
    }

    pub fn finish(self, painter: &Painter) {
        if !self.mesh.is_empty() {
            painter.add(Shape::mesh(self.mesh));
        }
    }

    /// Everything painted so far, edge to edge, the transparent outer rings
    /// included.
    #[cfg(test)]
    pub fn bounds(&self) -> Rect {
        self.mesh.vertices.iter().fold(Rect::NOTHING, |mut r, v| {
            r.extend_with(v.pos);
            r
        })
    }

    /// The paint itself, for a test to read the tones off.
    #[cfg(test)]
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    #[cfg(test)]
    pub fn triangles(&self) -> usize {
        self.mesh.indices.len() / 3
    }

    /// The outline `inset` inside itself and `dy` lower, each vertex coloured
    /// by the way it faces and where it is.
    fn ring(&mut self, s: &Sil, inset: f32, dy: f32, tone: impl Fn(Vec2, Pos2) -> Color32) -> u32 {
        let at = self.mesh.vertices.len() as u32;
        for p in &s.pts {
            let r = if p.r < 0.0 { 0.0 } else { (p.r - inset).max(0.0) };
            let pos = s.c + p.v - p.miter * (inset + r) + p.n * r + Vec2::new(0.0, dy);
            self.mesh.colored_vertex(pos, tone(p.n, pos));
        }
        at
    }

    fn apart(&self, a: u32, b: u32) -> bool {
        self.mesh.vertices[a as usize].pos != self.mesh.vertices[b as usize].pos
    }

    fn bridge(&mut self, a: u32, b: u32, n: usize) {
        let n = n as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            // A corner with no radius puts its vertices in one place, and a
            // face with no width is a triangle nobody sees.
            let (outer, inner) = (self.apart(a + i, a + j), self.apart(b + i, b + j));
            if outer {
                self.mesh.add_triangle(a + i, a + j, b + i);
            }
            if inner {
                self.mesh.add_triangle(a + j, b + j, b + i);
            }
        }
    }

    fn cap(&mut self, ring: u32, n: usize, c: Pos2, tone: Color32) {
        let hub = self.mesh.vertices.len() as u32;
        self.mesh.colored_vertex(c, tone);
        for i in 0..n as u32 {
            let j = (i + 1) % n as u32;
            if self.apart(ring + i, ring + j) {
                self.mesh.add_triangle(ring + i, ring + j, hub);
            }
        }
    }

    /// A soft edge round a silhouette, `reach` wide and `drop` lower: the
    /// shadow a part throws on its panel, or the light it spills there.
    pub fn soft(&mut self, s: &Sil, reach: f32, drop: f32, c: Color32) {
        let a = self.ring(s, -reach, drop, |_, _| Color32::TRANSPARENT);
        // From under the part's own edge, or a dropped shadow leaves a sliver
        // of bare panel along the top.
        let b = self.ring(s, drop + self.px * 0.5, drop, |_, _| c);
        self.bridge(a, b, s.pts.len());
    }

    /// A flat shape with clean edges, in one colour or a ramp from its top to
    /// its foot. `grow` as in [`Cast::part`].
    pub fn flat(&mut self, s: &Sil, grow: f32, top: Color32, foot: Color32) {
        let (n, h) = (s.pts.len(), self.px * 0.5);
        let a = self.ring(s, -grow - h, 0.0, |_, _| Color32::TRANSPARENT);
        let b = self.ring(s, h - grow, 0.0, |v, _| toward(foot, top, 0.5 - 0.5 * v.y));
        self.bridge(a, b, n);
        self.cap(b, n, s.c, toward(top, foot, 0.5));
    }

    /// A silhouette in one colour, `dy` lower than it is. Behind a part that
    /// has gone down into a well, and a little above it, this is the shade on
    /// the wall it has left.
    pub fn flat_at(&mut self, s: &Sil, dy: f32, c: Color32) {
        let (n, h) = (s.pts.len(), self.px * 0.5);
        let a = self.ring(s, -h, dy, |_, _| Color32::TRANSPARENT);
        let b = self.ring(s, h, dy, |_, _| c);
        self.bridge(a, b, n);
        self.cap(b, n, s.c + Vec2::new(0.0, dy), c);
    }

    /// **A line round a silhouette**, `gap` clear of it and `w` wide, each
    /// place on it in the tone of the way it faces. Both belong on the pixel
    /// grid, as a rail's width does.
    pub fn line(&mut self, s: &Sil, gap: f32, w: f32, tone: impl Fn(Vec2) -> Color32) {
        let (n, h, px) = (s.pts.len(), self.px * 0.5, self.px);
        let mut last = self.ring(s, -(gap + w + h), 0.0, |_, _| Color32::TRANSPARENT);
        let mut to = |me: &mut Self, out: f32, tone: &dyn Fn(Vec2) -> Color32| {
            let r = me.ring(s, -out, 0.0, |v, _| tone(v));
            me.bridge(last, r, n);
            last = r;
        };
        to(self, gap + w - h, &tone);
        if w > px * 1.5 {
            to(self, gap + h, &tone);
        }
        to(self, gap - h, &|_| Color32::TRANSPARENT);
    }

    /// The part itself: wall, chamfer, face. `grow` moves the whole of it
    /// outward, so one silhouette serves a disc and the same disc in a collar.
    pub fn part(&mut self, s: &Sil, m: &Mat, wall: f32, chamfer: f32, grow: f32) {
        let (n, h, px) = (s.pts.len(), self.px * 0.5, self.px);
        // The face's swell goes by HEIGHT on the part and not by which corner a
        // vertex belongs to: one straight ramp, with no creases in it.
        let (top, foot) = s.pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| {
            let r = p.r.max(0.0);
            let y = (s.c + p.v - p.miter * r + p.n * r).y;
            (a.min(y), b.max(y))
        });
        let mid = (top + foot) * 0.5;
        let half = ((foot - top) * 0.5 + grow - wall - chamfer).max(0.1);
        let crown = |y: f32| m.crown((y - mid) / half);
        let mut last = self.ring(s, -grow - h, 0.0, |_, _| Color32::TRANSPARENT);
        let mut to = |me: &mut Self, inset: f32, tone: &dyn Fn(Vec2, Pos2) -> Color32| {
            let r = me.ring(s, inset - grow, 0.0, tone);
            me.bridge(last, r, n);
            last = r;
        };
        // Each band of tone is two rings, one pixel of blend between it and the
        // next. A band too narrow to hold two is one ring and all blend.
        to(self, h, &|_, _| m.wall);
        if wall > px * 2.2 {
            to(self, wall - h, &|_, _| m.wall);
        }
        if chamfer > 0.0 {
            to(self, wall + h, &|v, _| m.facet(v));
            if chamfer > px * 3.0 {
                to(self, wall + chamfer - h, &|v, _| m.facet(v));
            }
        }
        to(self, wall + chamfer + h, &|_, at| crown(at.y));
        self.cap(last, n, s.c, crown(s.c.y));
    }

    /// **A frame rail**: a moulding `w` wide round `outer`, standing proud of
    /// the panel. Its outer slopes catch the light along the top and its inner
    /// ones along the foot, and under its top edge it shades the page it holds.
    ///
    /// `outer` and `w` belong on the pixel grid (see [`snap`]): at two pixels
    /// this is one lit line against one dark one, and half a pixel off it is
    /// two grey ones.
    pub fn rail(&mut self, outer: Rect, radius: f32, w: f32, m: &Mat, shade: Color32) {
        let s = Sil::rect(outer, radius, 4);
        let (n, h, px) = (s.pts.len(), self.px * 0.5, self.px);
        let slope = (w * 0.34 / px).round().max(1.0) * px;
        // The shade first, so that the rail lies over its upper edge.
        let page = outer.shrink(w);
        let drop = (w * 1.6).max(px * 2.0);
        self.quad(Rect::from_min_size(page.min, Vec2::new(page.width(), drop)), shade, Color32::TRANSPARENT);
        let mut last = self.ring(&s, -h, 0.0, |_, _| Color32::TRANSPARENT);
        let mut to = |me: &mut Self, inset: f32, tone: &dyn Fn(Vec2) -> Color32| {
            let r = me.ring(&s, inset, 0.0, |v, _| tone(v));
            me.bridge(last, r, n);
            last = r;
        };
        to(self, h, &|v| m.facet(v));
        if slope > px * 1.6 {
            to(self, slope - h, &|v| m.facet(v));
        }
        if w - slope * 2.0 > px * 0.5 {
            to(self, slope + h, &|_| m.face);
            to(self, w - slope - h, &|_| m.face);
        }
        to(self, w - slope + h, &|v| m.facet(-v));
        if slope > px * 1.6 {
            to(self, w - h, &|v| m.facet(-v));
        }
        to(self, w + h, &|_| Color32::TRANSPARENT);
    }

    /// Four hard corners and a ramp from the top of them to the foot.
    pub fn quad(&mut self, r: Rect, top: Color32, foot: Color32) {
        self.patch(r, [top, top, foot, foot]);
    }

    /// Four hard corners, each its own colour, clockwise from the top left.
    pub fn patch(&mut self, r: Rect, c: [Color32; 4]) {
        let at = self.mesh.vertices.len() as u32;
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
        for (p, c) in corners.into_iter().zip(c) {
            self.mesh.colored_vertex(p, c);
        }
        self.mesh.add_triangle(at, at + 1, at + 2);
        self.mesh.add_triangle(at, at + 2, at + 3);
    }
}

/// Pixels to the point, from the furthest a 1x window zooms out to the furthest
/// it zooms in: what every painter of these parts has to survive.
#[cfg(test)]
pub(crate) const ZOOMS: [f32; 13] = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.25, 2.0, 3.0, 5.0];

/// Where every vertex of every part in a frame was put.
#[cfg(test)]
pub(crate) fn vertices(shapes: &[egui::epaint::ClippedShape]) -> Vec<Pos2> {
    let meshes = shapes.iter().filter_map(|c| match &c.shape {
        Shape::Mesh(m) => Some(m),
        _ => None,
    });
    meshes.flat_map(|m| m.vertices.iter().map(|v| v.pos)).collect()
}

/// What a painter was asked for, as one number for everything that is not a
/// place (which shapes, their colours, their widths, their words) and one
/// sum for everything that is. Two, because an angle's sine differs in its
/// last bit from one processor to the next, and that is no difference.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Asked {
    kind: u64,
    place: f64,
    n: u32,
}

#[cfg(test)]
impl Asked {
    /// Both numbers, for a test to hold on to.
    pub(crate) fn sum(&self) -> (u64, f64) {
        (self.kind, self.place)
    }

    pub(crate) fn is(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.kind = (self.kind ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn at(&mut self, v: f32) {
        // Weighted, so that two numbers changing places is a change.
        self.n = self.n % 97 + 1;
        self.place += f64::from(v) * f64::from(self.n);
    }
    fn point(&mut self, p: Pos2) {
        self.at(p.x);
        self.at(p.y);
    }
    fn stroke(&mut self, s: egui::Stroke) {
        self.is(&s.color.to_array());
        self.is(&s.width.to_le_bytes());
    }
    pub(crate) fn shape(&mut self, clip: Rect, s: &Shape) {
        self.point(clip.min.max(Pos2::ZERO));
        self.point(clip.max.min(Pos2::new(1e4, 1e4)));
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| self.shape(clip, s)),
            Shape::LineSegment { points, stroke } => {
                self.is(b"line");
                points.iter().for_each(|&p| self.point(p));
                self.stroke(*stroke);
            }
            Shape::Circle(c) => {
                self.is(b"circle");
                self.point(c.center);
                self.at(c.radius);
                self.is(&c.fill.to_array());
                self.stroke(c.stroke);
            }
            Shape::Path(p) => {
                self.is(b"path");
                self.is(&[u8::from(p.closed)]);
                p.points.iter().for_each(|&p| self.point(p));
                self.is(&p.fill.to_array());
                self.is(format!("{:?}", p.stroke).as_bytes());
            }
            Shape::Rect(r) => {
                self.is(b"rect");
                self.point(r.rect.min);
                self.point(r.rect.max);
                self.is(&r.fill.to_array());
                self.stroke(r.stroke);
            }
            Shape::Text(t) => {
                self.is(b"text");
                self.is(t.galley.job.text.as_bytes());
                self.point(t.pos);
                for part in &t.galley.job.sections {
                    self.at(part.format.font_id.size);
                    self.is(format!("{:?}", part.format.font_id.family).as_bytes());
                    self.is(&part.format.color.to_array());
                }
            }
            Shape::Mesh(m) => {
                self.is(b"mesh");
                for v in &m.vertices {
                    self.point(v.pos);
                    self.is(&v.color.to_array());
                }
            }
            Shape::Noop => {}
            other => panic!("neither painter ever drew one of these: {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A step is the step that was asked for, on a dark part as on a pale
    /// one.** Every edge in the row and the theory view is one of these, and a
    /// near-black key whose lit edge stalls after two steps of eight is a flat
    /// key.
    ///
    /// Proof it bites: walk it in hundredths, as `recess_bevel` does, and the
    /// near-black has no shaded tone at all.
    #[test]
    fn a_step_is_the_step_that_was_asked_for() {
        for grey in [0x14_u8, 0x30, 0x55, 0x80, 0xB0, 0xE0] {
            for want in [1.2_f32, 1.45, 2.2] {
                let c = Color32::from_rgb(grey, grey.saturating_sub(2), grey.saturating_sub(2));
                for to in [Color32::WHITE, Color32::BLACK] {
                    let got = contrast_ratio(step(c, to, want), c);
                    let most = contrast_ratio(to, c);
                    assert!(
                        (got / want.min(most) - 1.0).abs() < 0.04,
                        "{c:?} toward {to:?}: {got:.3}:1, not {want}:1"
                    );
                }
            }
        }
    }

    /// Every ring of a part turns the same way and is closed, at the sizes
    /// where its edges are thicker than half of it and the inner rings cross too
    /// (a pause bar three pixels wide): no triangle reaches outside the outline
    /// it was given.
    #[test]
    fn a_part_stays_inside_its_own_outline() {
        let at = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(12.0, 9.0));
        let m = Mat::new(Color32::from_gray(0x90), Color32::from_gray(0x20), 1.4, 1.1);
        for wall in [0.5_f32, 2.0, 4.0] {
            let mut cast = Cast::at_pixel(1.0);
            cast.part(&Sil::rect(at, 2.0, 2), &m, wall, wall, 0.0);
            assert!(at.expand(0.51).contains_rect(cast.bounds()), "at {wall}: {:?}", cast.bounds());
            assert!(cast.triangles() > 0);
        }
    }
}
