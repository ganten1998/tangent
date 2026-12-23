//! **Whether a pointer is on its way to the presets**, over the categories it
//! crosses to get there.
//!
//! The preset menu's list has its categories on the left and the presets of the
//! lit one on the right. A hand on its way from the closed menu, or from a
//! category, to a preset crosses other categories, and lighting those would put
//! other presets where it is going. So the way it goes is looked at, over the
//! last stretch of it and not over one report of the pointer: those come in
//! whole points, and a slow slant is told as straight down, straight down,
//! right.

use egui::{Pos2, Rect};

/// How far back the way is looked at, in points: about a row, so that a hand
/// that turns is seen to turn within one.
const BACK: f32 = 24.0;
/// How far a hand has come before its way says anything. Less is the grain of
/// whole points.
const TELLS: f32 = 6.0;
/// How much a hand going right may drift back before it has turned.
const DRIFT: f32 = 1.0;
/// How long the pointer rests on a category, on its way to a preset, before
/// it is taken to mean it. In seconds.
pub(crate) const REST: f32 = 0.12;

/// The last stretch of a pointer's way.
#[derive(Clone, Debug, Default)]
pub(crate) struct Way {
    /// Where it has been, the oldest first, each a little way from the last.
    trail: Vec<Pos2>,
    /// Whether it has moved since it was last known to lie still.
    moves: bool,
}

impl Way {
    /// A pointer lying at `at` when the list opens: where its way sets out
    /// from, and no way yet.
    pub(crate) fn from(at: Option<Pos2>) -> Self {
        Way { trail: at.into_iter().collect(), moves: false }
    }

    /// The pointer has come to `at`.
    pub(crate) fn to(&mut self, at: Pos2) {
        self.moves = true;
        if self.trail.last().is_none_or(|last| last.distance(at) >= 0.5) {
            self.trail.push(at);
        }
        // One place at the end of the stretch or past it, and all since.
        while self.trail.len() > 2 && self.trail[1].distance(at) >= BACK {
            self.trail.remove(0);
        }
    }

    /// Whether it has moved here and then lain still, `since` seconds ago.
    pub(crate) fn rests(&self, since: f32) -> bool {
        self.moves && since >= REST
    }

    /// **Whether it goes to `column`**: right, along a line that meets the
    /// column somewhere in its height. A hand that has hardly set out may yet
    /// be going there, unless it has just turned back.
    pub(crate) fn is_to(&self, column: Rect) -> bool {
        let Some(&at) = self.trail.last().filter(|_| self.moves) else {
            return false;
        };
        let (mut from, mut least, mut turned) = (at, at.x, false);
        for &p in self.trail.iter().rev() {
            if p.x > least + DRIFT {
                turned = true;
                break;
            }
            least = least.min(p.x);
            from = p;
        }
        let d = at - from;
        if d.length() < TELLS {
            return !turned || d.x > 0.0;
        }
        d.x > 0.0 && column.y_range().contains(from.y + d.y * (column.left() - from.x) / d.x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    /// A row's height, and a list as the menu lays one out: categories from
    /// the left edge to 110, presets from there on.
    const ROW: f32 = 22.0;
    const LEFT: f32 = 110.0;

    fn column(rows: usize) -> Rect {
        Rect::from_min_size(pos2(LEFT, 0.0), vec2(190.0, rows as f32 * ROW))
    }

    /// The places a pointer is reported at on a straight way that starts and
    /// ends slowly, as a hand's does: `frames` of them, in whole points.
    fn reports(from: Pos2, to: Pos2, frames: usize) -> Vec<Pos2> {
        (0..=frames)
            .map(|k| {
                let t = k as f32 / frames as f32;
                (from + (to - from) * (t * t * t * (10.0 - 15.0 * t + 6.0 * t * t))).round()
            })
            .collect()
    }

    /// Which category is lit when the pointer reaches the presets, or the last
    /// place it was told at: the menu's own rule, over `groups` categories with
    /// `lit` lit as it sets out.
    fn ends_on(way: &[Pos2], groups: usize, rows: usize, mut lit: usize, dt: f32) -> usize {
        let (mut way_, mut still) = (Way::from(way.first().copied()), 0.0);
        for pair in way.windows(2) {
            let at = pair[1];
            if at == pair[0] {
                still += dt;
            } else {
                still = 0.0;
                way_.to(at);
            }
            if at.x >= LEFT {
                break;
            }
            let over = (at.y / ROW).floor();
            if at.y >= 0.0 && over < groups as f32 && over as usize != lit {
                let moved = at != pair[0];
                if way_.rests(still) || moved && !way_.is_to(column(rows)) {
                    lit = over as usize;
                }
            }
        }
        lit
    }

    /// **A straight way to a preset keeps its category**, from every category
    /// and from under the list, where the closed menu is, and over it, where a
    /// hanging one is; slow and fast, at 60 and at 120 reports a second, in
    /// whole points. A way as steep as a wall may light one: a hand that crawls
    /// up five rows at the column's very edge.
    ///
    /// Undone (the way judged over its last two reports), a slow slant from the
    /// first category to a preset four rows down lights the second.
    #[test]
    fn a_straight_way_to_a_preset_keeps_its_category() {
        let (groups, rows) = (6, 8);
        let mut bad = Vec::new();
        let mut all = 0;
        for x in [15.0, 30.0, 53.0, 70.0, 95.0] {
            let within = (0..groups).map(|c| (c, pos2(x, c as f32 * ROW + 9.0)));
            let menu = [rows as f32 * ROW + 16.0, -16.0].into_iter().flat_map(|y| (0..groups).map(move |c| (c, pos2(x, y))));
            for (lit, from) in within.chain(menu) {
                for row in 0..rows {
                    for to in [LEFT + 15.0, LEFT + 60.0, LEFT + 120.0] {
                        let to = pos2(to, row as f32 * ROW + 11.0);
                        for (hz, secs) in [(60.0, 0.15), (60.0, 0.5), (120.0, 0.15), (120.0, 0.5), (120.0, 0.9)] {
                            let way = reports(from, to, (hz * secs) as usize);
                            all += 1;
                            let end = ends_on(&way, groups, rows, lit, 1.0 / hz);
                            if end != lit {
                                bad.push(format!("{from:?} to {to:?} in {secs} s at {hz}: {lit} became {end}"));
                            }
                        }
                    }
                }
            }
        }
        assert!(bad.len() * 200 < all, "{} of {all}:\n  {}", bad.len(), bad[..bad.len().min(12)].join("\n  "));
    }

    /// **Going along the categories lights each of them as it is reached**,
    /// down and up, though the hand drifts a little to either side.
    ///
    /// Undone (every way to the right taken for one to the presets), a hand that
    /// drifts right lights none until it rests.
    #[test]
    fn going_along_the_categories_lights_each_at_once() {
        for (down, drift) in [(true, 0.0), (true, 6.0), (true, -6.0), (false, 0.0), (false, 6.0), (false, -6.0)] {
            let y = |c: usize| if down { c as f32 * ROW + 11.0 } else { (5 - c) as f32 * ROW + 11.0 };
            let way = reports(pos2(45.0, y(0)), pos2(45.0 + drift, y(5)), 60);
            let mut way_ = Way::from(way.first().copied());
            for pair in way.windows(2).filter(|p| p[0] != p[1]) {
                way_.to(pair[1]);
                let gone = (pair[1].y - way[0].y).abs();
                assert!(gone < 11.0 || !way_.is_to(column(6)), "down {down}, drift {drift}: held off at {:?}", pair[1]);
            }
        }
    }

    /// **A pointer that has not moved is on no way**, and lying still means
    /// nothing until it has: the keys may have the list.
    #[test]
    fn a_pointer_lying_still_goes_nowhere() {
        let mut way = Way::from(Some(pos2(30.0, 11.0)));
        assert!(!way.rests(1.0) && !way.is_to(column(4)));
        way.to(pos2(31.0, 11.0));
        assert!(way.is_to(column(4)), "a hand that has hardly set out lights what it crosses");
        assert!(!way.rests(REST * 0.5) && way.rests(REST));
        way.to(pos2(60.0, 14.0));
        way.to(pos2(57.0, 30.0));
        assert!(!way.is_to(column(4)), "a hand that turned back is still held off");
    }
}
