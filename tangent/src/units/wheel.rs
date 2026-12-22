//! **The pitch wheel of a built-in instrument**: the one definition the DX7,
//! the Analog and the sampler share.
//!
//! Each kept its own copy of these figures and its own reading of the edges,
//! and the three had come apart there: the DX7 froze its glide through a
//! silence and sent the wheel home on all-notes-off, and the other two did
//! neither. A wheel moved over a layered track has to bend every voice on it
//! alike, so the figures and the rule are here, once.
//!
//! **The rule: a wheel is a physical position.** It stands where it was last
//! put until something moves it, and only a message moves it.
//!
//! * **While something sounds the pitch glides to it** ([`GLIDE_SECS`]),
//!   landing on it exactly ([`LANDS`]).
//! * **After a silence it is taken at once.** When nothing sounded on the
//!   frame before there is nothing to hear a step, and a key struck with the
//!   wheel already up has to start bent rather than scoop up to it. A glide
//!   the silence cut short is over: the next key never plays the rest of it.
//! * **All notes off does not move it.** It ends notes, and a hand holding a
//!   wheel up is still holding it up. That is what Stop does too: the engine
//!   takes a clip's own wheel out by saying so and leaves the live one where
//!   the hand has it (`Renderer::cue_bend`), and it is the engine, which
//!   knows whether the track still listens, that sends the wheel home when a
//!   track stops listening.
//!
//! `the_three_wheels_agree_at_the_edges` holds all three to it.

/// **The glide's one-pole time constant, in seconds.**
///
/// A wheel arrives as a stream of messages, a millisecond or more apart and
/// each a small step, and a keyboard that sends seven bits steps by a
/// hundred and twenty-seventh of the travel. Taken as they come, a sweep is
/// a staircase of pitches. Five milliseconds is long against the gap between
/// messages, so the steps fuse into one glide, and short against anything a
/// hand does with a wheel: a six hertz vibrato on it keeps 98 percent of its
/// depth.
pub const GLIDE_SECS: f32 = 0.005;

/// **Where the glide lands**: within this many semitones of the wheel (a
/// hundredth of a cent) it is the wheel, exactly. A one-pole only ever
/// approaches, and a wheel back at centre has to be centre to the bit, so
/// the instrument at rest is the instrument it was rather than a hair off
/// it for good.
pub const LANDS: f32 = 1.0e-4;

/// One instrument's wheel: where it stands, and how far the pitch has got
/// on the way there.
#[derive(Clone, Copy, Debug)]
pub struct PitchWheel {
    /// Where it stands, -1..1 of its travel either side of centre.
    travel: f32,
    /// Where the glide has reached, in semitones: exactly zero for as long
    /// as the wheel has never left centre.
    at: f32,
    /// The glide's one-pole step per frame ([`GLIDE_SECS`]).
    coef: f32,
}

impl PitchWheel {
    pub fn new(rate: f32) -> Self {
        Self { travel: 0.0, at: 0.0, coef: 1.0 - (-1.0 / (GLIDE_SECS * rate)).exp() }
    }

    /// The wheel moved to `amount`, -1..1 of its travel. One that is not a
    /// number is a wheel at rest: a NaN kept here would stay in every
    /// voice's pitch for good.
    pub fn set(&mut self, amount: f32) {
        self.travel = if amount.is_finite() { amount.clamp(-1.0, 1.0) } else { 0.0 };
    }

    /// The pitch the wheel is putting on every voice, in semitones.
    #[inline]
    pub fn at(&self) -> f32 {
        self.at
    }

    /// **One frame**: the pitch this frame plays, in semitones, over a full
    /// travel of `range` semitones. `sounded` is whether any voice sounded
    /// on the frame before; when none did, the wheel is taken at once.
    /// Moved by frames and by nothing else, so the same frames play the same
    /// pitch however the calls that render them fall.
    #[inline]
    pub fn step(&mut self, range: f32, sounded: bool) -> f32 {
        let to = self.travel * range;
        if self.at != to {
            let next = self.at + self.coef * (to - self.at);
            self.at = if !sounded || next == self.at || (to - next).abs() <= LANDS { to } else { next };
        }
        self.at
    }

    /// Taken at once: nothing sounds.
    pub fn land(&mut self, range: f32) {
        self.at = self.travel * range;
    }
}
