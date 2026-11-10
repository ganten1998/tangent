//! **From what was sung and what was asked, to what to render.**
//!
//! [`compose`] is a pure function of the detection, a clip's edits, its
//! track's macros, the clip's placement and the captured grid. The editor
//! calls it for its preview and the host for its render, so what is drawn
//! is what is heard by construction. Its [`Plan`] has two halves, rendered
//! by two different stages:
//!
//! - **pitch**: per-hop deltas in cents over regions of source frames, for
//!   [`crate::render::render`] (pitch only, frame-preserving);
//! - **time**: anchors in source frames, for the host's existing warp, which
//!   composes them with the clip's own quantize warp (D9) and renders time.
//!
//! The macro math (DESIGN-INPUTS 3.2), per note `n` and voiced hop `t`:
//! `Delta_n(t) = m_n + p (T_n - (c_n + m_n)) - q g_n(t) D_n(t)`, zero on
//! unvoiced hops, with `g_n` zero over the attack and release and a raised
//! cosine to one over 30 ms, raised-cosine blends between note cores across
//! voiced transitions, and the rhythm macro moving each anchor point `o_n`
//! to `o_n + r (G(o_n) - o_n)` in HEARD time. Centering acts on the mean and
//! correction on the deviation from it, so the two commute (R8).
//!
//! Ownership: the model lane, except [`LinearMap`], [`Plan::is_identity`],
//! [`Plan::pitch_is_identity`], [`Plan::sig`] and [`Plan::pitch_sig`],
//! which are real now so the render lane and the host can key and test
//! renders before `compose` exists.

use std::sync::Arc;

use crate::analysis::Analysis;
use crate::model::{ClipEdits, TrackMacros};

/// **Source frames to heard seconds, and back.**
///
/// The host's implementation goes through the clip's placement (`start_s`,
/// `offset_s`, loop passes folded to the first), its stretch, and its warp
/// at `warp_rate`, and must agree with `warp::project_frame` (a cross-crate
/// pin in the binary). The two directions must be inverse to within a
/// frame wherever the map is monotonic.
pub trait TimeMap {
    /// Where source frame `src_frame` (at the analysis rate) is heard, in
    /// timeline seconds.
    fn heard_s(&self, src_frame: f64) -> f64;
    /// Which source frame is heard at `heard_s`.
    fn src_frame(&self, heard_s: f64) -> f64;
}

/// **A clip with no warp**: placed at `start_s`, trimmed by `offset_frames`,
/// played at `speed`. Real now; the host's warped map is wave 2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearMap {
    /// Where the clip starts on the timeline, seconds.
    pub start_s: f64,
    /// The trim: the source frame heard at `start_s`.
    pub offset_frames: f64,
    /// The analysis rate the frames count at.
    pub rate: u32,
    /// Source seconds per heard second: 1.0 unstretched, 0.5 for a clip
    /// stretched to twice its length.
    pub speed: f64,
}

impl TimeMap for LinearMap {
    fn heard_s(&self, src_frame: f64) -> f64 {
        self.start_s + (src_frame - self.offset_frames) / (f64::from(self.rate.max(1)) * self.speed)
    }

    fn src_frame(&self, heard_s: f64) -> f64 {
        self.offset_frames + (heard_s - self.start_s) * f64::from(self.rate.max(1)) * self.speed
    }
}

/// **A pitch change over a span of source frames.**
///
/// `delta_c[i]` is the change in cents at hop `hop0 + i` (centred on source
/// frame `(hop0 + i) * hop_s * rate`); between hops the renderer
/// interpolates linearly. The region is `[start, end)`; outside every region
/// the renderer returns the source bits exactly (R2). [`compose`] keeps
/// regions sorted, non-overlapping, and covered by their hops, with the
/// first and last delta 0.0 so a region never begins or ends on a step.
#[derive(Debug, Clone, PartialEq)]
pub struct PitchRegion {
    pub start: u64,
    pub end: u64,
    pub hop0: u64,
    pub delta_c: Arc<[f32]>,
}

/// **One time anchor**: source frame `src` is heard where source frame
/// `dst` is heard now. The convention of `warp::Anchor { from, to }`:
/// sorted by `src`, strictly increasing, `dst` non-decreasing (monotonic),
/// linear between anchors, the identity outside them (an empty list is no
/// time edit). Both at the analysis rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimeAnchor {
    pub src: u64,
    pub dst: u64,
}

/// **What to render for one clip.**
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub pitch: Vec<PitchRegion>,
    pub anchors: Vec<TimeAnchor>,
}

/// One step of the FNV-1a-style fold the signatures use.
fn fold(h: u64, w: u64) -> u64 {
    (h ^ w).wrapping_mul(0x0000_0100_0000_01b3)
}

const SIG_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

impl Plan {
    /// **Whether the pitch half changes nothing**: no region carries a
    /// nonzero delta. Then [`crate::render::render`] answers `None`. Real
    /// now.
    #[must_use]
    pub fn pitch_is_identity(&self) -> bool {
        self.pitch.iter().all(|r| r.delta_c.iter().all(|d| *d == 0.0))
    }

    /// **Whether the plan changes nothing at all**: no pitch, and every
    /// anchor on itself. The host then plays the decoded `Arc` with no
    /// Melody stage (R1). Real now.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.pitch_is_identity() && self.anchors.iter().all(|a| a.src == a.dst)
    }

    /// **The pitch half's signature**: the melody render's cache key (with
    /// [`crate::ALGO`], the analysis content and the rate, which the host
    /// adds). Bit-exact: equal plans give equal keys. Real now.
    #[must_use]
    pub fn pitch_sig(&self) -> u64 {
        let mut h = fold(SIG_BASIS, self.pitch.len() as u64);
        for r in &self.pitch {
            h = fold(h, r.start);
            h = fold(h, r.end);
            h = fold(h, r.hop0);
            h = fold(h, r.delta_c.len() as u64);
            for d in r.delta_c.iter() {
                h = fold(h, u64::from(d.to_bits()));
            }
        }
        h
    }

    /// **The whole plan's signature**: pitch and time. The warp and stretch
    /// keys downstream take this one, so a time edit re-keys them while the
    /// pitch render (keyed by [`Self::pitch_sig`]) is reused. Real now.
    #[must_use]
    pub fn sig(&self) -> u64 {
        let mut h = fold(self.pitch_sig(), self.anchors.len() as u64);
        for a in &self.anchors {
            h = fold(h, a.src);
            h = fold(h, a.dst);
        }
        h
    }
}

/// **The plan for one clip.**
///
/// `edits` is the clip's `extra["melody"]` (`None` while unedited: the
/// detection's own notes stand in, untouched); `macros` its track's entry
/// (`None` or neutral: no macro). `map` places the clip on the timeline;
/// `grid(t)` is the captured grid's nearest line to heard second `t`, asked
/// only while some quantize percentage is above zero. A baked clip
/// ([`ClipEdits::baked`]) takes its note edits but no macro (D14). No edits
/// and neutral macros give [`Plan::is_identity`].
#[expect(clippy::todo, reason = "a lane stub: the model lane fills it and drops this line")]
#[must_use]
pub fn compose(
    _analysis: &Analysis,
    _edits: Option<&ClipEdits>,
    _macros: Option<&TrackMacros>,
    _map: &dyn TimeMap,
    _grid: &dyn Fn(f64) -> f64,
) -> Plan {
    // MERGE-ME(melody/model): per note (edits' rows, else analysis.notes;
    // NOT_A_NOTE rows skipped by every macro), decompose (shape), target via
    // scale::target_c with macros.key (TARGET_LOCKED keeps centre + shift),
    // Delta per DESIGN-INPUTS 3.2 with the per-note overrides taking
    // precedence over the track's percentages, VibratoMode::Flatten folding
    // v into D, the g_n taper and core blends; pitch regions over voiced runs
    // with nonzero delta, padded with zero hops. Time: anchors from t_start/
    // t_end edits and the rhythm macro (anchor point per macros.anchor, heard
    // time via `map`, target via `grid`, durations kept when keep_dur, the
    // consonant and the first 30-60 ms moving rigidly, monotonic, per-segment
    // factor clamped to 0.5-2), with pin anchors where untouched neighbours
    // must stay. Deterministic; the same inputs give a bit-identical Plan.
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(delta: &[f32]) -> PitchRegion {
        PitchRegion { start: 0, end: 2400, hop0: 0, delta_c: Arc::from(delta.to_vec()) }
    }

    #[test]
    fn a_linear_map_goes_there_and_back() {
        let m = LinearMap { start_s: 10.0, offset_frames: 4800.0, rate: 48_000, speed: 0.5 };
        assert!((m.heard_s(4800.0) - 10.0).abs() < 1e-12);
        assert!((m.heard_s(4800.0 + 48_000.0) - 12.0).abs() < 1e-12, "half speed: one source second is two heard");
        for f in [0.0, 1234.5, 96_000.0] {
            assert!((m.src_frame(m.heard_s(f)) - f).abs() < 1e-6);
        }
    }

    #[test]
    fn identity_means_nothing_audible_and_the_signatures_see_everything() {
        let empty = Plan::default();
        assert!(empty.is_identity() && empty.pitch_is_identity());
        let zeros = Plan { pitch: vec![region(&[0.0, 0.0, 0.0])], anchors: vec![TimeAnchor { src: 5, dst: 5 }] };
        assert!(zeros.is_identity(), "zero deltas and anchors on themselves change nothing");
        let pitch = Plan { pitch: vec![region(&[0.0, 30.0, 0.0])], anchors: vec![] };
        assert!(!pitch.is_identity() && !pitch.pitch_is_identity());
        let time = Plan { pitch: vec![], anchors: vec![TimeAnchor { src: 5, dst: 9 }] };
        assert!(!time.is_identity() && time.pitch_is_identity());

        assert_ne!(pitch.pitch_sig(), zeros.pitch_sig());
        let mut nudged = pitch.clone();
        nudged.pitch[0].delta_c = Arc::from(vec![0.0, 30.000_002, 0.0]);
        assert_ne!(nudged.pitch_sig(), pitch.pitch_sig(), "one ulp moves the key");
        let mut timed = pitch.clone();
        timed.anchors.push(TimeAnchor { src: 1, dst: 2 });
        assert_eq!(timed.pitch_sig(), pitch.pitch_sig(), "a time edit leaves the pitch render's key alone");
        assert_ne!(timed.sig(), pitch.sig(), "and moves the whole plan's");
        assert_eq!(pitch.clone().sig(), pitch.sig());
    }
}
