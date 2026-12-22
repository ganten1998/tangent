//! **What was sung: the pitch curve, the voicing, and the notes.**
//!
//! The pipeline (DESIGN-INPUTS 3.1, stages 1 to 9): fold to mono, decimate
//! to about 16 kHz, the YIN difference with the pYIN threshold prior
//! (`front`), the pYIN pitch-and-voicing HMM, which answers the exact
//! interpolated candidate in the decoded bin and never a bin centre, with
//! an octave prior (`pitch`), then a three-state note HMM with the host's
//! onsets folded in, a short prune and a same-pitch merge, and each note's
//! centre from [`crate::shape::centre`] (`notes`). Everything is
//! implemented from the papers (de Cheveigne and Kawahara 2002; Mauch and
//! Dixon 2014; Mauch et al. 2015); no GPL code is read, let alone ported.
//!
//! **One pipeline, fixed lag** (`core`). Both HMMs decide hop `t` once hop
//! `t + Options::lag_hops` has been seen, and decide the last hops of a
//! decode at its end. [`analyse`] is a stream pushed the whole decode at
//! once, so a stream finished after any chunking is the same analysis bit
//! for bit, and a note a running stream shows is final.
//!
//! **The same bits on any machine.** No threads, no hash maps, no fused
//! multiply-add, and every exponential, logarithm, sine and cosine through
//! `crate::detmath` rather than the platform's library.
//!
//! **Derived data**: an [`Analysis`] is never stored in the document. The
//! host keeps one per resolved FILE (not per clip: a split or a duplicate
//! mints a new clip over the same audio), checks it with [`Analysis::fits`]
//! and [`Analysis::content`] before reading it back, and sweeps it with the
//! decode it came from.
//!
//! **Two roads in.** [`analyse`] for a whole decode, and [`Streaming`] for a
//! take that is still being recorded or a decode analysed progressively:
//! notes appear a fixed lag behind what was pushed, and
//! [`Streaming::finish`] gives the final answer.
//!
//! Ownership: the analysis lane, except where a body says "real now"; those
//! are contract arithmetic other lanes already lean on, and their meaning
//! may not change (their speed may).

use std::ops::Range as Span;
use std::sync::Arc;

use crate::HOP_S;

mod core;
mod front;
mod notes;
mod pitch;

/// **Which instrument the tracker listens for**, per track (D16): the f0
/// search range and the priors tuned to it. Voice is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Range {
    /// A singer: 55 to 1400 Hz.
    #[default]
    Voice,
    /// A bass line, down to about 30 Hz: a longer lag range and a 2048-point
    /// transform, so it costs more and is chosen, never guessed.
    Bass,
    /// A monophonic instrument with a wider top.
    Instrument,
}

impl Range {
    /// Every range, in the order a menu offers them.
    pub const ALL: [Range; 3] = [Range::Voice, Range::Bass, Range::Instrument];

    /// **The search range, in hertz**: `(lowest, highest)`. The analysis
    /// lane owns the numbers and may tune them against its tests.
    #[must_use]
    pub fn hz(self) -> (f32, f32) {
        match self {
            Range::Voice => (55.0, 1400.0),
            Range::Bass => (28.0, 420.0),
            Range::Instrument => (40.0, 2000.0),
        }
    }
}

/// **How to analyse.** Callers build it with `..Default::default()`, so the
/// analysis lane may APPEND fields (with defaults) without a contract change;
/// removing or retyping one is a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// What the track holds.
    pub range: Range,
    /// The streaming decoder's fixed lag, in hops: how far behind the pushed
    /// audio a note may still change. 50 hops is 250 ms.
    pub lag_hops: usize,
    /// The pitch HMM's bin width in cents: 10 (the default) or 20, which is
    /// about eight times cheaper.
    pub bin_c: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self { range: Range::Voice, lag_hops: 50, bin_c: 10.0 }
    }
}

/// **One detected note.** Frames are SOURCE frames at [`Analysis::rate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detected {
    /// Where the note starts: the consonant's start when it has one.
    pub start: u64,
    /// Where the voiced vowel begins: the rhythm macro's anchor (D7).
    /// `start <= vowel < end`.
    pub vowel: u64,
    /// One past the last frame of the note.
    pub end: u64,
    /// The note's centre in cents of MIDI ([`crate::shape::centre`] of its
    /// body: a scoop into the note or a fall out of it that the analysis
    /// joined to it counts as its attack or release, and is left out).
    pub centre_c: f32,
    /// How sure the note HMM is, 0 to 1. Drawn, never used to drop a note.
    pub confidence: f32,
}

/// **The analysis of one decode.** Curves are per hop (see the crate
/// header: hop `h` is centred on source time `h * hop_s`).
///
/// While an analysis is in progress the curves hold only the hops analysed
/// so far ([`Self::hops`] `<=` [`hop_count`]`(frames, rate, hop_s)`), and
/// [`Self::analysed_to_s`] says where the edge is. Once [`Self::done`], every
/// hop whose centre lies inside the decode is present.
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The decode rate the frames below count at.
    pub rate: u32,
    /// The decode's length in frames.
    pub frames: u64,
    /// [`content_hash`] of the decode: a take may reuse a path, so a cache
    /// keyed on the path alone would hand an old take's notes to a new one.
    pub content: u64,
    /// The hop, in seconds: [`HOP_S`].
    pub hop_s: f64,
    /// The pitch per hop, cents of MIDI; `NaN` where unvoiced.
    pub f0_cents: Arc<[f32]>,
    /// P(voiced) per hop, scaled to `0..=255`.
    pub voiced: Arc<[u8]>,
    /// RMS level per hop, dBFS rounded to whole decibels; `i8::MIN` for
    /// digital silence.
    pub energy_db: Arc<[i8]>,
    /// The second-best candidate per hop (cents, `NaN` where none), for the
    /// octave fix; `None` when the analysis kept none.
    pub alt_cents: Option<Arc<[f32]>>,
    /// The detected notes, sorted by `start`, not overlapping.
    pub notes: Arc<[Detected]>,
    /// The progress edge, in source seconds: the duration when done.
    pub analysed_to_s: f64,
    /// Whether this is final.
    pub done: bool,
}

impl Analysis {
    /// **Nothing analysed yet**, of a decode of `frames` at `rate`: what the
    /// editor draws its "analysing" veil over. Real now.
    #[must_use]
    pub fn empty(rate: u32, frames: u64, content: u64) -> Self {
        Self {
            rate,
            frames,
            content,
            hop_s: HOP_S,
            f0_cents: Arc::from(Vec::new()),
            voiced: Arc::from(Vec::new()),
            energy_db: Arc::from(Vec::new()),
            alt_cents: None,
            notes: Arc::from(Vec::new()),
            analysed_to_s: 0.0,
            done: false,
        }
    }

    /// **Whether this was made from a decode like that one**: the same rate
    /// and the same length, as `transient::Analysis::fits` asks. Frames of
    /// one decode mean nothing against another. Real now.
    #[must_use]
    pub fn fits(&self, rate: u32, frames: u64) -> bool {
        self.rate == rate && self.frames == frames
    }

    /// How many hops the curves hold now. Real now.
    #[must_use]
    pub fn hops(&self) -> usize {
        self.f0_cents.len()
    }

    /// One hop's length in source frames (not an integer at 44.1 kHz).
    /// Real now.
    #[must_use]
    pub fn hop_frames(&self) -> f64 {
        self.hop_s * f64::from(self.rate)
    }

    /// The source frame hop `h` is centred on, rounded. Real now.
    #[must_use]
    pub fn frame_of(&self, hop: usize) -> u64 {
        (hop as f64 * self.hop_frames()).round() as u64
    }

    /// **The hop nearest a source frame**, clamped to the hops present (0
    /// when there are none). Real now.
    #[must_use]
    pub fn hop_of(&self, frame: u64) -> usize {
        let h = (frame as f64 / self.hop_frames()).round() as usize;
        h.min(self.hops().saturating_sub(1))
    }

    /// **The hops whose centres lie in `[start, end)`**, clamped to the hops
    /// present: the span every per-note curve in this crate is indexed by
    /// (index 0 of a note's curve is hop `hops_in(..).start`). Real now.
    #[must_use]
    pub fn hops_in(&self, start: u64, end: u64) -> Span<usize> {
        hops_span(self.hop_frames(), self.hops(), start, end)
    }

    /// The decode's length in seconds. Real now.
    #[must_use]
    pub fn duration_s(&self) -> f64 {
        if self.rate == 0 { 0.0 } else { self.frames as f64 / f64::from(self.rate) }
    }

    /// **The same analysis, counted in the frames of another decode of the
    /// same audio**: `frames` frames at `rate`, which it then
    /// [`fits`](Self::fits). What an export at another rate renders with, so
    /// it hears the notes the live render heard instead of detecting its own
    /// (R10).
    ///
    /// Hops are seconds, so the curves are the same curves (the same `Arc`s,
    /// unless the other decode holds a hop more or fewer) and only the notes'
    /// frames move. `content` stays the key of the decode that was analysed:
    /// nobody has analysed the other one. An analysis that already fits is
    /// handed back as it is.
    #[must_use]
    pub fn at_rate(&self, rate: u32, frames: u64) -> Analysis {
        if self.fits(rate, frames) || self.rate == 0 {
            return Self { rate, frames, ..self.clone() };
        }
        let there = |f: u64| rescale(f, self.rate, rate).min(frames);
        let notes: Vec<Detected> = self
            .notes
            .iter()
            .map(|d| Detected { start: there(d.start), vowel: there(d.vowel), end: there(d.end), ..*d })
            .filter(|d| d.start <= d.vowel && d.vowel < d.end)
            .collect();
        let whole = hop_count(frames, rate, self.hop_s);
        let hops = if self.done { whole } else { self.hops().min(whole) };
        let seconds = if rate == 0 { 0.0 } else { frames as f64 / f64::from(rate) };
        Self {
            rate,
            frames,
            content: self.content,
            hop_s: self.hop_s,
            f0_cents: with_len(&self.f0_cents, hops, f32::NAN),
            voiced: with_len(&self.voiced, hops, 0),
            energy_db: with_len(&self.energy_db, hops, i8::MIN),
            alt_cents: self.alt_cents.as_ref().map(|a| with_len(a, hops, f32::NAN)),
            notes: Arc::from(notes),
            analysed_to_s: if self.done { seconds } else { self.analysed_to_s.min(seconds) },
            done: self.done,
        }
    }
}

/// A curve of exactly `n` hops: itself when it is, else cut or filled out.
fn with_len<T: Copy>(curve: &Arc<[T]>, n: usize, fill: T) -> Arc<[T]> {
    if curve.len() == n {
        return Arc::clone(curve);
    }
    curve.iter().copied().chain(std::iter::repeat(fill)).take(n).collect()
}

/// **A frame counted at `from`, counted at `to`**: the same instant, to the
/// nearest frame (halves up). In integers, so it is exact at any length and
/// never puts two frames out of order.
pub(crate) fn rescale(frame: u64, from: u32, to: u32) -> u64 {
    if from == to || from == 0 {
        return frame;
    }
    let (from, to) = (u128::from(from), u128::from(to));
    u64::try_from((u128::from(frame) * to + from / 2) / from).unwrap_or(u64::MAX)
}

/// [`Analysis::hops_in`] for curves of `hops` hops of `hop_frames` frames,
/// for the stages that build an analysis before there is one.
pub(crate) fn hops_span(hop_frames: f64, hops: usize, start: u64, end: u64) -> Span<usize> {
    if hop_frames <= 0.0 || end <= start {
        return 0..0;
    }
    let first = (start as f64 / hop_frames).ceil() as usize;
    let past = (end as f64 / hop_frames).ceil() as usize;
    let past = past.min(hops);
    first.min(past)..past
}

/// **How many hops a finished analysis of `frames` holds**: every hop whose
/// centre lies inside the decode, `floor((frames - 1) / (hop_s * rate)) + 1`,
/// and none for an empty decode. Real now.
#[must_use]
pub fn hop_count(frames: u64, rate: u32, hop_s: f64) -> usize {
    let hf = hop_s * f64::from(rate);
    if frames == 0 || hf <= 0.0 {
        return 0;
    }
    ((frames - 1) as f64 / hf).floor() as usize + 1
}

/// **A left fold over a decode's bits**, so a stream can carry the hash as
/// it grows instead of re-reading the take. Real now: what it computes is
/// the cache key's meaning, and a change to it orphans every cached
/// analysis (and, once D20 lands, every one on disk).
#[derive(Debug, Clone, Copy)]
pub struct ContentHasher {
    h: u64,
}

impl ContentHasher {
    const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    /// A fold over a decode of `channels` channels.
    #[must_use]
    pub fn new(channels: usize) -> Self {
        let mut s = Self { h: Self::BASIS };
        s.word(channels as u64);
        s
    }

    fn word(&mut self, w: u64) {
        self.h = (self.h ^ w).wrapping_mul(Self::PRIME);
    }

    /// Fold in more interleaved samples, by their bit patterns.
    pub fn push(&mut self, interleaved: &[f32]) {
        for s in interleaved {
            self.word(u64::from(s.to_bits()));
        }
    }

    /// The hash of everything pushed so far.
    #[must_use]
    pub fn finish(&self) -> u64 {
        self.h
    }
}

/// **The content key of a decode**: an FNV-1a-style fold over the channel
/// count and every sample's bit pattern, one word at a time. Bit-identical
/// audio gives the same key; anything else almost surely does not. Real
/// now (see [`ContentHasher`]).
#[must_use]
pub fn content_hash(interleaved: &[f32], channels: usize) -> u64 {
    let mut h = ContentHasher::new(channels);
    h.push(interleaved);
    h.finish()
}

/// **Analyse a whole decode.** `interleaved` holds `channels` channels at
/// `rate`; `onsets_s` are the host's transient onsets in source seconds
/// (sorted; may be empty), which the note HMM may split at. The result is
/// [`Analysis::done`], deterministic (identical bits on any machine and
/// any worker count), and its `content` is [`content_hash`] of the input.
#[must_use]
pub fn analyse(interleaved: &[f32], channels: usize, rate: u32, onsets_s: &[f64], opts: &Options) -> Analysis {
    // The stream, pushed the whole decode at once: one pipeline, so a take
    // analysed as it arrives cannot end anywhere else.
    let mut s = Streaming::new(channels, rate, opts.clone());
    s.push(interleaved);
    s.finish(onsets_s)
}

/// **Analysis of audio that arrives in pieces**: a take while it records
/// (the host copies `ArrRecAudio.frames[sent..]` each frame; it never reads
/// the capture rings), or a decode analysed progressively so notes appear
/// while the rest is worked on.
///
/// The private fields are the analysis lane's to replace.
#[derive(Debug)]
pub struct Streaming {
    channels: usize,
    rate: u32,
    opts: Options,
    frames: u64,
    core: Box<core::Core>,
}

impl Streaming {
    /// A stream of `channels`-channel audio at `rate`. Real now.
    #[must_use]
    pub fn new(channels: usize, rate: u32, opts: Options) -> Self {
        let core = Box::new(core::Core::new(channels, rate, &opts));
        Self { channels: channels.max(1), rate, opts, frames: 0, core }
    }

    /// The channel count it was made for. Real now.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The rate it was made for. Real now.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The options it was made with. Real now.
    #[must_use]
    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// How many frames have been pushed. Real now (the lane keeps it
    /// counting).
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// **More audio**, interleaved, any length (a partial frame is a
    /// caller's bug). Cheap enough to call sixty times a second from the
    /// host's crew; never blocks, never allocates per sample.
    pub fn push(&mut self, interleaved: &[f32]) {
        self.core.push(interleaved);
        self.frames = self.core.frames();
    }

    /// **What is known so far**, as an [`Analysis`] that is not done: the
    /// curves up to the fixed lag, the notes that have ended before it.
    /// `frames` is what has been pushed.
    #[must_use]
    pub fn snapshot(&self) -> Analysis {
        self.core.snapshot()
    }

    /// **The final answer**, with the host's onsets for the whole take (it
    /// runs its transient detector once the take is written). Equal, bit for
    /// bit, to [`analyse`] of the same audio with the same onsets: the
    /// at-Stop handover must not move a single note.
    #[must_use]
    pub fn finish(self, onsets_s: &[f64]) -> Analysis {
        self.core.finish(onsets_s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hop_arithmetic_is_one_rule() {
        // 44.1 kHz: a hop is 220.5 frames, the awkward case.
        let mut a = Analysis::empty(44_100, 44_100, 0);
        let n = hop_count(a.frames, a.rate, a.hop_s);
        assert_eq!(n, 200, "hops 0..=199 centre inside one second");
        a.f0_cents = Arc::from(vec![f32::NAN; n]);
        assert_eq!(a.frame_of(1), 221, "220.5 rounds up");
        assert_eq!(a.hop_of(220), 1);
        assert_eq!(a.hop_of(1_000_000), n - 1, "clamped to the hops present");
        assert_eq!(a.hops_in(0, 221), 0..2, "hops 0 (frame 0) and 1 (220.5)");
        assert_eq!(a.hops_in(221, 441), 2..2, "no centre in [221, 441): hop 2 is at 441");
        assert_eq!(a.hops_in(500, 400), 0..0);
        assert_eq!(hop_count(0, 48_000, HOP_S), 0);
        assert_eq!(hop_count(1, 48_000, HOP_S), 1);
        assert_eq!(hop_count(240, 48_000, HOP_S), 1);
        assert_eq!(hop_count(241, 48_000, HOP_S), 2);
    }

    #[test]
    fn fits_asks_rate_and_length_and_nothing_else() {
        let a = Analysis::empty(48_000, 1_000, 7);
        assert!(a.fits(48_000, 1_000));
        assert!(!a.fits(44_100, 1_000));
        assert!(!a.fits(48_000, 999));
        assert!((a.duration_s() - 1_000.0 / 48_000.0).abs() < 1e-12);
    }

    #[test]
    fn the_content_hash_is_a_fold_and_sees_every_bit() {
        let x: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.01).sin()).collect();
        let whole = content_hash(&x, 2);
        let mut h = ContentHasher::new(2);
        h.push(&x[..333]);
        h.push(&x[333..]);
        assert_eq!(h.finish(), whole, "pieces fold to the whole");
        assert_ne!(content_hash(&x, 1), whole, "the channel count is in the key");
        let mut y = x.clone();
        y[500] = f32::from_bits(y[500].to_bits() ^ 1);
        assert_ne!(content_hash(&y, 2), whole, "one bit moves it");
    }

    #[test]
    fn a_stream_remembers_what_it_was_made_for() {
        let s = Streaming::new(0, 48_000, Options::default());
        assert_eq!((s.channels(), s.rate(), s.frames()), (1, 48_000, 0));
        assert_eq!(s.options().range, Range::Voice);
    }
}
