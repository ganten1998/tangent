//! **The one incremental pipeline** that both roads drive: [`super::analyse`]
//! pushes the whole decode and finishes, [`super::Streaming`] pushes it as
//! it arrives. Every stage computes each value once, in hop order, from
//! inputs that are final by then, so the two roads cannot disagree: there
//! is only one implementation to keep in step with itself.

use std::sync::Arc;

use super::front::{Front, Obs, Plan};
use super::notes::{Curves, NoteStage};
use super::pitch::{Decision, PitchTrack};
use super::{hop_count, Analysis, ContentHasher, Options};
use crate::HOP_S;

#[derive(Debug)]
pub(super) struct Core {
    channels: usize,
    rate: u32,
    lag: usize,
    hasher: ContentHasher,
    frames: u64,
    /// Samples of a partial frame, held until the rest arrives.
    carry: Vec<f32>,
    /// The mono fold of one push, reused.
    mono: Vec<f32>,
    front: Front,
    /// The level per hop, as far as it is known (it runs ahead of the
    /// decisions).
    levels: Vec<i8>,
    /// Observations made by one push, reused.
    obs: Vec<Obs>,
    pitch: PitchTrack,
    /// The decided curves.
    f0: Vec<f32>,
    voiced: Vec<u8>,
    pv: Vec<f32>,
    alt: Vec<f32>,
    notes: NoteStage,
}

impl Core {
    pub(super) fn new(channels: usize, rate: u32, opts: &Options) -> Self {
        let plan = Plan::new(rate, opts);
        let lag = opts.lag_hops;
        let pitch = PitchTrack::new(&plan, opts.bin_c, lag);
        let notes = NoteStage::new(&plan, lag, &[], rate);
        Self {
            channels: channels.max(1),
            rate,
            lag,
            hasher: ContentHasher::new(channels.max(1)),
            frames: 0,
            carry: Vec::new(),
            mono: Vec::new(),
            front: Front::new(plan),
            levels: Vec::new(),
            obs: Vec::new(),
            pitch,
            f0: Vec::new(),
            voiced: Vec::new(),
            pv: Vec::new(),
            alt: Vec::new(),
            notes,
        }
    }

    pub(super) fn frames(&self) -> u64 {
        self.frames
    }

    /// More interleaved audio.
    pub(super) fn push(&mut self, interleaved: &[f32]) {
        self.hasher.push(interleaved);
        let ch = self.channels;
        self.mono.clear();
        let mut rest = interleaved;
        if !self.carry.is_empty() {
            let need = ch - self.carry.len();
            let take = need.min(rest.len());
            self.carry.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.carry.len() == ch {
                let v = fold(&self.carry);
                self.mono.push(v);
                self.carry.clear();
            }
        }
        let whole = rest.len() / ch * ch;
        if ch == 1 {
            self.mono.extend_from_slice(&rest[..whole]);
        } else {
            self.mono.extend(rest[..whole].chunks_exact(ch).map(fold));
        }
        self.carry.extend_from_slice(&rest[whole..]);
        self.frames += self.mono.len() as u64;
        if self.rate == 0 {
            return;
        }
        let mono = std::mem::take(&mut self.mono);
        self.front.push(&mono, &mut self.levels, &mut self.obs);
        self.mono = mono;
        self.advance();
    }

    /// Steps the pitch HMM over new observations and the note stage over new
    /// decisions.
    fn advance(&mut self) {
        let obs = std::mem::take(&mut self.obs);
        for o in &obs {
            if let Some((h, d)) = self.pitch.step(o) {
                self.record(h, d);
            }
        }
        self.obs = obs;
        self.obs.clear();
        let n = self.f0.len();
        let curves = Curves {
            f0: &self.f0,
            voiced: &self.voiced,
            pv: &self.pv,
            energy: &self.levels[..n],
            hop_frames: self.front.plan().hop_frames,
            hop_s: HOP_S,
            frames: self.frames,
        };
        self.notes.push(&curves);
    }

    fn record(&mut self, h: usize, d: Decision) {
        debug_assert_eq!(h, self.f0.len(), "decisions arrive in hop order");
        self.f0.push(d.cents);
        self.alt.push(d.alt);
        self.pv.push(d.pv);
        self.voiced.push((d.pv.clamp(0.0, 1.0) * 255.0).round() as u8);
    }

    /// **What is known so far.**
    pub(super) fn snapshot(&self) -> Analysis {
        let n = self.f0.len();
        let pushed_s = if self.rate == 0 { 0.0 } else { self.frames as f64 / f64::from(self.rate) };
        Analysis {
            rate: self.rate,
            frames: self.frames,
            content: self.hasher.finish(),
            hop_s: HOP_S,
            f0_cents: Arc::from(&self.f0[..]),
            voiced: Arc::from(&self.voiced[..]),
            energy_db: Arc::from(&self.levels[..n]),
            alt_cents: Some(Arc::from(&self.alt[..])),
            notes: Arc::from(self.notes.notes()),
            analysed_to_s: (n as f64 * HOP_S).min(pushed_s),
            done: false,
        }
    }

    /// **The final answer.**
    pub(super) fn finish(mut self, onsets_s: &[f64]) -> Analysis {
        if self.rate == 0 {
            let mut a = Analysis::empty(0, self.frames, self.hasher.finish());
            a.done = true;
            a.alt_cents = Some(Arc::from(Vec::new()));
            return a;
        }
        self.front.finish(&mut self.levels, &mut self.obs);
        let obs = std::mem::take(&mut self.obs);
        for o in &obs {
            if let Some((h, d)) = self.pitch.step(o) {
                self.record(h, d);
            }
        }
        let mut tail = Vec::new();
        self.pitch.flush(&mut tail);
        for (h, d) in tail {
            self.record(h, d);
        }
        let n = self.f0.len();
        debug_assert_eq!(n, hop_count(self.frames, self.rate, HOP_S), "every hop of the decode is decided");
        let curves = Curves {
            f0: &self.f0,
            voiced: &self.voiced,
            pv: &self.pv,
            energy: &self.levels[..n],
            hop_frames: self.front.plan().hop_frames,
            hop_s: HOP_S,
            frames: self.frames,
        };
        // The onsets change where notes may split, so with any the note
        // stage runs again from the first hop; without, the stream's own
        // stage carries on. Both are the same code fed the same hops in the
        // same order, so they agree when there are none.
        let notes: Arc<[_]> = if onsets_s.is_empty() {
            self.notes.finish(&curves);
            Arc::from(self.notes.notes())
        } else {
            let mut stage = NoteStage::new(self.front.plan(), self.lag, onsets_s, self.rate);
            stage.finish(&curves);
            Arc::from(stage.notes())
        };
        Analysis {
            rate: self.rate,
            frames: self.frames,
            content: self.hasher.finish(),
            hop_s: HOP_S,
            f0_cents: Arc::from(self.f0),
            voiced: Arc::from(self.voiced),
            energy_db: Arc::from(&self.levels[..n]),
            alt_cents: Some(Arc::from(self.alt)),
            notes,
            analysed_to_s: self.frames as f64 / f64::from(self.rate),
            done: true,
        }
    }
}

/// **The mono fold**: the mean of a frame's channels. Exact for equal
/// channels, so a stereo copy of a mono take is the mono take.
fn fold(frame: &[f32]) -> f32 {
    match frame {
        [x] => *x,
        [l, r] => (l + r) * 0.5,
        _ => frame.iter().sum::<f32>() / frame.len() as f32,
    }
}

#[cfg(test)]
mod tests {
    use crate::analysis::{analyse, hop_count, Analysis, Options, Streaming};
    use crate::synth::{sing, Onset, SynthNote, VoiceSpec};

    fn same(a: &Analysis, b: &Analysis) -> bool {
        a.frames == b.frames
            && a.f0_cents.len() == b.f0_cents.len()
            && a.f0_cents.iter().zip(b.f0_cents.iter()).all(|(x, y)| x.to_bits() == y.to_bits())
            && a.voiced[..] == b.voiced[..]
            && a.energy_db[..] == b.energy_db[..]
            && a.notes[..] == b.notes[..]
    }

    fn little_tune(rate: u32) -> Vec<f32> {
        let spec = VoiceSpec::new(rate)
            .note(SynthNote::new(6000.0, 0.3))
            .rest(0.1)
            .note(SynthNote::new(6400.0, 0.3).onset(Onset::Plosive))
            .note(SynthNote::new(6200.0, 0.3).onset(Onset::Legato(0.05)));
        sing(&spec).0
    }

    #[test]
    fn a_frame_split_across_pushes_is_the_same_frame() {
        let mono = little_tune(48_000);
        let stereo: Vec<f32> = mono.iter().flat_map(|s| [*s, *s]).collect();
        let want = analyse(&stereo, 2, 48_000, &[], &Options::default());
        assert_eq!(want.notes.len(), 3, "{:?}", want.notes);
        // Odd pieces: every other push ends in the middle of a frame.
        let mut s = Streaming::new(2, 48_000, Options::default());
        let mut at = 0;
        for n in [1usize, 3, 7, 1000, 4097].iter().cycle() {
            if at >= stereo.len() {
                break;
            }
            let n = (*n).min(stereo.len() - at);
            s.push(&stereo[at..at + n]);
            at += n;
        }
        assert_eq!(s.frames(), mono.len() as u64);
        assert!(same(&want, &s.finish(&[])));
    }

    #[test]
    fn any_lag_agrees_with_itself_and_finds_the_notes() {
        let mono = little_tune(44_100);
        for lag in [0usize, 1, 7, 400] {
            let opts = Options { lag_hops: lag, ..Options::default() };
            let want = analyse(&mono, 1, 44_100, &[], &opts);
            assert_eq!(want.notes.len(), 3, "lag {lag}: {:?}", want.notes);
            let mut s = Streaming::new(1, 44_100, opts);
            for piece in mono.chunks(333) {
                s.push(piece);
                let snap = s.snapshot();
                assert!(snap.f0_cents.len() == snap.voiced.len() && snap.voiced.len() == snap.energy_db.len());
            }
            assert!(same(&want, &s.finish(&[])), "lag {lag}");
        }
    }

    #[test]
    fn odd_inputs_give_an_answer_and_never_a_panic() {
        let mono = little_tune(48_000);
        // Nothing at all, one sample, less than a window.
        for len in [0usize, 1, 100, 2_000] {
            let a = analyse(&mono[..len], 1, 48_000, &[], &Options::default());
            assert!(a.done && a.f0_cents.len() == hop_count(len as u64, 48_000, a.hop_s) && a.notes.is_empty());
        }
        // No rate: no hops.
        let a = analyse(&mono, 1, 0, &[], &Options::default());
        assert!(a.done && a.f0_cents.is_empty() && a.notes.is_empty());
        // Rates from a telephone to a studio, three channels, odd options.
        for rate in [8_000u32, 22_050, 32_000, 88_200, 192_000] {
            let x = little_tune(rate);
            let a = analyse(&x, 1, rate, &[], &Options::default());
            assert_eq!(a.f0_cents.len(), hop_count(x.len() as u64, rate, a.hop_s), "{rate} Hz");
            let found = a.notes.len();
            if rate >= 22_050 {
                assert_eq!(found, 3, "{rate} Hz: {:?}", a.notes);
            }
        }
        let three: Vec<f32> = mono.iter().flat_map(|s| [*s, *s, *s]).collect();
        assert_eq!(analyse(&three, 3, 48_000, &[], &Options::default()).notes.len(), 3);
        for bin_c in [20.0f32, 0.0, f32::NAN, 50.0] {
            let a = analyse(&mono, 1, 48_000, &[], &Options { bin_c, ..Options::default() });
            assert_eq!(a.notes.len(), 3, "bin_c {bin_c}");
        }
        // Onsets out of order, repeated, negative, past the end.
        let a = analyse(&mono, 1, 48_000, &[9.0, 0.5, -1.0, 0.5, f64::NAN, 0.42], &Options::default());
        assert!(a.done && a.notes.windows(2).all(|w| w[0].end <= w[1].start));
        // Garbage samples are unvoiced, not a crash.
        let mut bad = mono.clone();
        bad[20_000] = f32::NAN;
        bad[30_000] = f32::INFINITY;
        let a = analyse(&bad, 1, 48_000, &[], &Options::default());
        assert!(a.done);
    }

    #[test]
    fn every_hop_has_a_runner_up_slot_and_notes_keep_their_order() {
        let mono = little_tune(48_000);
        let a = analyse(&mono, 1, 48_000, &[], &Options::default());
        let alt = a.alt_cents.as_ref().expect("the analysis keeps the runner-up");
        assert_eq!(alt.len(), a.f0_cents.len());
        assert!(alt.iter().zip(a.f0_cents.iter()).all(|(r, f)| f.is_finite() || r.is_nan()), "an unvoiced hop has no runner-up");
        for d in a.notes.iter() {
            assert!(d.start <= d.vowel && d.vowel < d.end && d.end <= a.frames, "{d:?}");
            assert!((0.0..=1.0).contains(&d.confidence));
        }
        assert!(a.notes.windows(2).all(|w| w[0].end <= w[1].start));
    }
}
