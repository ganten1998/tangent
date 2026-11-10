//! **Melody's first milestone, "Melody hears": what it has to prove.**
//!
//! The analysis half of the crate, against the synthetic singer and its
//! answer key: a pitch per hop, a voicing decision, notes with centres, a
//! streaming form that ends on the same bits, and a note taken apart into
//! centre, vibrato and drift. The bars are the design's own (the handoff's
//! DESIGN-INPUTS 3.3: F1, F5, F7, N2, R3's analysis half, R7), measured the
//! way `mir_eval` measures them.
//!
//! **This file is the contract and is not the builder's to edit.** A bar
//! that cannot be met is reported with the measurement that shows why, and
//! the owner or the lead moves it; it is never loosened to go green.
//!
//! Everything here runs in the ordinary suite except the two tests marked
//! `#[ignore]`, which are measurements (speed, and the scorecard) to run in
//! release on a quiet machine:
//!
//! ```text
//! cargo test --release -p tangent-melody --test m1_hears -- --ignored --nocapture
//! ```

use tangent_melody::analysis::{analyse, hop_count, Analysis, Options, Streaming};
use tangent_melody::shape;
use tangent_melody::synth::{sing, to_interleaved_stereo, Event, Lcg, Onset, SynthNote, Truth, Vibrato, VoiceSpec};

// ── the material ───────────────────────────────────────────────────────────

/// A sung phrase with everything a real one has: soft, plosive and sibilant
/// onsets, a scoop, an overshoot, a slow drift, vibrato on the long notes, a
/// legato pair with no gap in the voicing, a breath, and rests. Thirteen
/// notes from G3 to E5.
fn phrase(rate: u32) -> VoiceSpec {
    let vib = Vibrato { rate_hz: 5.5, extent_c: 40.0, delay_s: 0.15, ramp_s: 0.10, phase: 0.0 };
    VoiceSpec::new(rate)
        .note(SynthNote::new(5500.0, 0.45))
        .rest(0.12)
        .note(SynthNote::new(5700.0, 0.40).onset(Onset::Plosive))
        .rest(0.10)
        .note(SynthNote::new(6000.0, 0.90).vibrato(vib))
        .rest(0.15)
        .note(SynthNote::new(6200.0, 0.35).onset(Onset::Sibilant(0.09)).scoop(80.0))
        .rest(0.10)
        .event(Event::Breath { dur_s: 0.30, level_db: -24.0 })
        .rest(0.08)
        .note(SynthNote::new(6400.0, 0.50).overshoot(30.0))
        .note(SynthNote::new(6700.0, 0.60).onset(Onset::Legato(0.06)))
        .rest(0.14)
        .note(SynthNote::new(6900.0, 1.10).vibrato(vib).drift(25.0))
        .rest(0.12)
        .note(SynthNote::new(7200.0, 0.30).onset(Onset::Plosive))
        .rest(0.08)
        .note(SynthNote::new(7600.0, 0.55))
        .rest(0.10)
        .note(SynthNote::new(7400.0, 0.40).onset(Onset::Sibilant(0.07)))
        .rest(0.12)
        .note(SynthNote::new(6900.0, 0.45).onset(Onset::Plosive))
        .rest(0.10)
        .note(SynthNote::new(6200.0, 0.70).vibrato(vib))
        .rest(0.15)
        .note(SynthNote::new(5500.0, 0.80))
}

fn whole(mono: &[f32], rate: u32) -> Analysis {
    analyse(mono, 1, rate, &[], &Options::default())
}

// ── the measures ───────────────────────────────────────────────────────────

/// The f0 measures of `mir_eval`, over the hops the truth has.
#[derive(Debug, Clone, Copy)]
struct F0Score {
    /// Raw pitch accuracy at 50 cents: of the hops the truth voices, the
    /// share the analysis voices within 50 cents.
    rpa50: f64,
    /// The same at 10 cents.
    rpa10: f64,
    /// Gross pitch error: of the hops both voice, the share more than 50
    /// cents off.
    gpe: f64,
    /// Of the hops both voice, the share within 50 cents of a whole number
    /// of octaves off (and not within 50 cents of the truth).
    octave: f64,
    /// Fine pitch error: the mean absolute error, cents, over the hops both
    /// voice within 50 cents.
    fpe_c: f64,
    /// Voicing decision error: the share of all hops where the two disagree
    /// about whether there is a pitch.
    vde: f64,
}

fn f0_score(a: &Analysis, t: &Truth) -> F0Score {
    let n = t.f0_cents.len();
    assert_eq!(a.f0_cents.len(), n, "a finished analysis has a pitch for every hop of the decode");
    let (mut voiced_true, mut both, mut ok50, mut ok10, mut gross, mut oct, mut wrong) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let mut fine = 0.0f64;
    for h in 0..n {
        let (tru, est) = (t.f0_cents[h], a.f0_cents[h]);
        let (tv, ev) = (t.voiced[h] && tru.is_finite(), est.is_finite());
        wrong += u32::from(tv != ev);
        if !tv {
            continue;
        }
        voiced_true += 1;
        if !ev {
            continue;
        }
        both += 1;
        let err = f64::from(est) - f64::from(tru);
        if err.abs() <= 50.0 {
            ok50 += 1;
            fine += err.abs();
        } else {
            gross += 1;
            let octaves = (err / 1200.0).round();
            oct += u32::from(octaves != 0.0 && (err - octaves * 1200.0).abs() <= 50.0);
        }
        ok10 += u32::from(err.abs() <= 10.0);
    }
    let share = |x: u32, of: u32| if of == 0 { 0.0 } else { f64::from(x) / f64::from(of) };
    F0Score {
        rpa50: share(ok50, voiced_true),
        rpa10: share(ok10, voiced_true),
        gpe: share(gross, both),
        octave: share(oct, both),
        fpe_c: if ok50 == 0 { 0.0 } else { fine / f64::from(ok50) },
        vde: share(wrong, n as u32),
    }
}

fn assert_f1(score: F0Score, what: &str) {
    assert!(score.rpa50 >= 0.98, "{what}: RPA@50c {:.4} is under 0.98 ({score:?})", score.rpa50);
    assert!(score.rpa10 >= 0.90, "{what}: RPA@10c {:.4} is under 0.90 ({score:?})", score.rpa10);
    assert!(score.gpe <= 0.01, "{what}: gross pitch errors {:.4} are over 1 % ({score:?})", score.gpe);
    assert!(score.octave <= 0.005, "{what}: octave errors {:.4} are over 0.5 % ({score:?})", score.octave);
    assert!(score.fpe_c <= 10.0, "{what}: fine pitch error {:.2} c is over 10 c ({score:?})", score.fpe_c);
    assert!(score.vde <= 0.03, "{what}: voicing decision error {:.4} is over 3 % ({score:?})", score.vde);
}

/// The curves and notes of two analyses, bit for bit. `content` is left out
/// on purpose: it hashes the interleaved input, and a stereo copy of a mono
/// take is another input with the same analysis.
fn assert_same_bits(a: &Analysis, b: &Analysis, what: &str) {
    assert_eq!((a.rate, a.frames, a.done), (b.rate, b.frames, b.done), "{what}: the headers differ");
    assert_eq!(a.f0_cents.len(), b.f0_cents.len(), "{what}: the curves differ in length");
    for h in 0..a.f0_cents.len() {
        assert_eq!(a.f0_cents[h].to_bits(), b.f0_cents[h].to_bits(), "{what}: the pitch differs at hop {h}");
    }
    assert_eq!(&a.voiced[..], &b.voiced[..], "{what}: the voicing differs");
    assert_eq!(&a.energy_db[..], &b.energy_db[..], "{what}: the level differs");
    assert_eq!(a.notes.len(), b.notes.len(), "{what}: the note counts differ");
    for (x, y) in a.notes.iter().zip(b.notes.iter()) {
        assert_eq!((x.start, x.vowel, x.end), (y.start, y.vowel, y.end), "{what}: a note moved");
        assert_eq!(x.centre_c.to_bits(), y.centre_c.to_bits(), "{what}: a note's centre differs");
    }
    match (&a.alt_cents, &b.alt_cents) {
        (Some(x), Some(y)) => {
            assert!(x.iter().zip(y.iter()).all(|(p, q)| p.to_bits() == q.to_bits()), "{what}: the runner-up pitch differs");
        }
        (None, None) => {}
        _ => panic!("{what}: one analysis kept a runner-up pitch and the other did not"),
    }
}

/// The detected note that shares the most frames with `[start, end)`.
fn best_match(a: &Analysis, start: u64, end: u64) -> Option<tangent_melody::analysis::Detected> {
    a.notes
        .iter()
        .copied()
        .max_by_key(|d| d.end.min(end).saturating_sub(d.start.max(start)))
        .filter(|d| d.end.min(end) > d.start.max(start))
}

// ── F1: the pitch of a clean voice ─────────────────────────────────────────

/// **F1.** A clean synthetic phrase at the two rates a session runs at: the
/// pitch is right to 50 cents on 98 % of the voiced hops and to 10 cents on
/// 90 %, almost never a gross or an octave error, and the voicing decision
/// is wrong on at most 3 % of all hops.
#[test]
fn f1_the_pitch_of_a_clean_phrase_is_the_pitch_it_was_sung_at() {
    for rate in [48_000u32, 44_100] {
        let (mono, truth) = sing(&phrase(rate));
        let a = whole(&mono, rate);
        assert!(a.done, "{rate} Hz: a whole analysis is a finished one");
        assert_eq!(a.f0_cents.len(), hop_count(a.frames, a.rate, a.hop_s), "{rate} Hz: not every hop was analysed");
        assert_f1(f0_score(&a, &truth), &format!("{rate} Hz"));
    }
}

/// **F1 at the corpus's rate**, and through a stereo decode: the owner's
/// test vocals are 96 kHz, and the decode road hands over two equal
/// channels. The fold to mono is exact, so the stereo copy analyses to the
/// mono take's bits.
#[test]
fn f1_holds_at_ninety_six_and_a_stereo_copy_is_the_same_analysis() {
    let (mono, truth) = sing(&phrase(96_000));
    let a = whole(&mono, 96_000);
    assert_f1(f0_score(&a, &truth), "96000 Hz");
    let stereo = analyse(&to_interleaved_stereo(&mono), 2, 96_000, &[], &Options::default());
    assert_same_bits(&a, &stereo, "a stereo copy of a mono take");
}

/// **F1 with a noise floor.** A real take has one: white noise 50 dB under
/// the voice's peak changes none of the bars.
#[test]
fn f1_holds_over_a_noise_floor() {
    let mut spec = phrase(48_000);
    spec.noise_db = Some(spec.level_db - 50.0);
    spec.jitter_c = 4.0;
    let (mono, truth) = sing(&spec);
    assert_f1(f0_score(&whole(&mono, 48_000), &truth), "a voice over its noise floor");
}

// ── F5 and silence: what is not a note ─────────────────────────────────────

/// **F5.** Breaths and sibilants are sound and are not notes: none is
/// detected, and at most 2 % of the hops are called voiced. Digital silence
/// is nothing at all.
#[test]
fn f5_breaths_sibilants_and_silence_are_not_notes() {
    let spec = VoiceSpec::new(48_000)
        .event(Event::Breath { dur_s: 0.45, level_db: -18.0 })
        .rest(0.2)
        .event(Event::Sibilant { dur_s: 0.25, level_db: -14.0 })
        .rest(0.15)
        .event(Event::Breath { dur_s: 0.30, level_db: -26.0 })
        .rest(0.1)
        .event(Event::Sibilant { dur_s: 0.12, level_db: -10.0 })
        .rest(0.3);
    let (mono, _) = sing(&spec);
    let a = whole(&mono, 48_000);
    assert_eq!(a.notes.len(), 0, "a breath or a sibilant was called a note: {:?}", a.notes);
    let voiced = a.f0_cents.iter().filter(|c| c.is_finite()).count();
    assert!(
        voiced * 50 <= a.f0_cents.len(),
        "{voiced} of {} hops of breath and sibilant were given a pitch (over 2 %)",
        a.f0_cents.len()
    );

    let silence = vec![0.0f32; 48_000 * 2];
    let a = whole(&silence, 48_000);
    assert!(a.done && a.notes.is_empty(), "silence holds a note");
    assert!(a.f0_cents.iter().all(|c| c.is_nan()), "silence was given a pitch");
    assert!(a.energy_db.iter().all(|e| *e == i8::MIN), "digital silence has a level");
}

// ── F7: polarity ───────────────────────────────────────────────────────────

/// **F7.** The same voice with its polarity flipped is the same melody: the
/// same notes, the same voicing on all but a sliver of hops, and the same
/// pitch to a cent wherever both are voiced.
#[test]
fn f7_an_inverted_copy_is_the_same_melody() {
    let spec = phrase(48_000);
    let (up, _) = sing(&spec);
    let (down, _) = sing(&VoiceSpec { invert: true, ..spec });
    let (a, b) = (whole(&up, 48_000), whole(&down, 48_000));
    assert_eq!(a.notes.len(), b.notes.len(), "the inverted copy has other notes");
    for (x, y) in a.notes.iter().zip(b.notes.iter()) {
        assert!((x.centre_c - y.centre_c).abs() <= 1.0, "a note's centre moved with the polarity: {x:?} against {y:?}");
    }
    let (mut differ, mut worst) = (0usize, 0.0f32);
    for (p, q) in a.f0_cents.iter().zip(b.f0_cents.iter()) {
        match (p.is_finite(), q.is_finite()) {
            (true, true) => worst = worst.max((p - q).abs()),
            (false, false) => {}
            _ => differ += 1,
        }
    }
    assert!(differ * 100 <= a.f0_cents.len(), "the voicing differs on {differ} hops (over 1 %) with the polarity");
    assert!(worst <= 1.0, "the pitch moved {worst} cents with the polarity");
}

// ── N2: notes ──────────────────────────────────────────────────────────────

/// **N2, centres.** Six long notes with a 5.5 Hz vibrato of plus and minus
/// 60 cents: six notes are detected, each centred within 3 cents of the
/// pitch it was sung at. A centre read off the raw curve wanders with the
/// vibrato's phase; this is the bar the weighted centre exists for.
#[test]
fn n2_a_notes_centre_is_where_it_was_sung_through_a_wide_vibrato() {
    let mut spec = VoiceSpec::new(48_000);
    spec.vibrato = Vibrato::new(5.5, 60.0);
    let pitches = [5700.0f32, 6000.0, 6400.0, 6900.0, 7100.0, 6600.0];
    let spec = pitches.iter().fold(spec, |s, &c| s.note(SynthNote::new(c, 0.9)).rest(0.18));
    let (mono, truth) = sing(&spec);
    let a = whole(&mono, 48_000);
    assert_eq!(a.notes.len(), truth.notes.len(), "detected {:?}", a.notes);
    for t in &truth.notes {
        let d = best_match(&a, t.start, t.end).expect("every sung note has a detected one over it");
        assert!(
            (d.centre_c - t.centre_c).abs() <= 3.0,
            "a note sung at {} cents is centred at {} (over 3 cents off)",
            t.centre_c,
            d.centre_c
        );
    }
}

/// **N2, repeated syllables.** The same pitch five times, each begun with a
/// plosive: five notes, and each vowel onset within 10 ms of where the
/// vowel began. Then the same five run together with sibilants and no gap in
/// the sound, split at the onsets the host's transient detector hands over.
#[test]
fn n2_repeated_syllables_on_one_pitch_are_split_at_their_onsets() {
    const RATE: u32 = 48_000;
    let ten_ms = u64::from(RATE) / 100;
    let plosives = (0..5).fold(VoiceSpec::new(RATE), |s, _| {
        s.note(SynthNote::new(6400.0, 0.32).onset(Onset::Plosive)).rest(0.03)
    });
    let (mono, truth) = sing(&plosives);
    let a = whole(&mono, RATE);
    assert_eq!(a.notes.len(), 5, "five syllables on one pitch are {} notes: {:?}", a.notes.len(), a.notes);
    for t in &truth.notes {
        let d = best_match(&a, t.start, t.end).expect("every syllable has a note over it");
        assert!(
            d.vowel.abs_diff(t.vowel) <= ten_ms,
            "a vowel that began at frame {} was placed at {} (over 10 ms off)",
            t.vowel,
            d.vowel
        );
        assert!(d.start <= d.vowel && d.vowel < d.end, "a note's parts are out of order: {d:?}");
    }

    let sibilants = (0..5).fold(VoiceSpec::new(RATE), |s, _| {
        s.note(SynthNote::new(6400.0, 0.34).onset(Onset::Sibilant(0.06)))
    });
    let (mono, truth) = sing(&sibilants);
    let onsets: Vec<f64> = truth.notes.iter().map(|n| n.start as f64 / f64::from(RATE)).collect();
    let a = analyse(&mono, 1, RATE, &onsets, &Options::default());
    assert_eq!(a.notes.len(), 5, "five run-together syllables are {} notes: {:?}", a.notes.len(), a.notes);
    for pair in a.notes.windows(2) {
        assert!(pair[0].end <= pair[1].start, "two notes overlap: {pair:?}");
    }
}

/// **The host's onsets split what the pitch alone cannot.** Five syllables
/// sung on one pitch with no gap in the voicing and no change of pitch are,
/// to a pitch tracker, one long note; the host's transient detector hears
/// the five attacks and hands them over. With its onsets there are five
/// notes, each beginning within 15 ms of its onset; without them, one. (The
/// lane's builder found that no test here made the onsets change a note,
/// and it was right.)
#[test]
fn the_hosts_onsets_split_syllables_the_pitch_cannot() {
    const RATE: u32 = 48_000;
    let spec = (0..5).fold(VoiceSpec::new(RATE), |s, k| {
        let note = SynthNote::new(6400.0, 0.36);
        s.note(if k == 0 { note } else { note.onset(Onset::Legato(0.02)) })
    });
    let (mono, truth) = sing(&spec);
    let alone = whole(&mono, RATE);
    assert_eq!(alone.notes.len(), 1, "one unbroken pitch with no onsets is {} notes: {:?}", alone.notes.len(), alone.notes);
    let onsets: Vec<f64> = truth.notes.iter().skip(1).map(|n| n.start as f64 / f64::from(RATE)).collect();
    let split = analyse(&mono, 1, RATE, &onsets, &Options::default());
    assert_eq!(split.notes.len(), 5, "five syllables with their onsets handed over are {} notes: {:?}", split.notes.len(), split.notes);
    let fifteen_ms = u64::from(RATE) * 15 / 1000;
    for (d, t) in split.notes.iter().zip(&truth.notes).skip(1) {
        assert!(
            d.start.abs_diff(t.start) <= fifteen_ms,
            "a syllable that began at frame {} was split at {} (over 15 ms off)",
            t.start,
            d.start
        );
    }
    for pair in split.notes.windows(2) {
        assert!(pair[0].end <= pair[1].start, "two notes overlap: {pair:?}");
    }
}

/// **A legato pair is two notes.** A glide of 60 ms between two pitches a
/// tone apart, the voicing never stopping (the corpus's v09 in miniature):
/// two notes, split inside the glide.
#[test]
fn n3_a_legato_step_with_no_gap_in_the_voicing_is_two_notes() {
    let spec = VoiceSpec::new(48_000)
        .note(SynthNote::new(5200.0, 0.8))
        .note(SynthNote::new(5100.0, 0.8).onset(Onset::Legato(0.06)));
    let (mono, truth) = sing(&spec);
    let a = whole(&mono, 48_000);
    assert_eq!(a.notes.len(), 2, "a legato semitone step is {} notes: {:?}", a.notes.len(), a.notes);
    let boundary = truth.notes[1].start;
    let forty_ms = 48_000 / 25;
    assert!(
        a.notes[0].end.abs_diff(boundary) <= forty_ms,
        "the split is at frame {} and the step at {boundary} (over 40 ms apart)",
        a.notes[0].end
    );
    for (d, t) in a.notes.iter().zip(&truth.notes) {
        assert!((d.centre_c - t.centre_c).abs() <= 5.0, "{d:?} against {t:?}");
    }
}

// ── R7 and the stream ──────────────────────────────────────────────────────

/// **R7.** The same audio analyses to the same bits, every time.
#[test]
fn r7_the_same_audio_is_the_same_analysis_bit_for_bit() {
    let (mono, _) = sing(&phrase(48_000));
    assert_same_bits(&whole(&mono, 48_000), &whole(&mono, 48_000), "the same audio twice");
}

/// **A take analysed as it arrives ends on the bits of the take analysed
/// whole**, however it was cut into pushes: a frame at a time, in a
/// callback's blocks, in ragged pieces. The handover at Stop must not move
/// a note.
#[test]
fn a_stream_finishes_on_the_bits_of_the_whole_whatever_the_chunking() {
    const RATE: u32 = 48_000;
    let (mono, truth) = sing(&phrase(RATE));
    let onsets: Vec<f64> = truth.notes.iter().map(|n| n.start as f64 / f64::from(RATE)).collect();
    let want = analyse(&mono, 1, RATE, &onsets, &Options::default());
    let mut dice = Lcg::new(7);
    let chunkings: [Box<dyn FnMut() -> usize>; 4] = [
        Box::new(|| 256),
        Box::new(|| 4_800),
        Box::new(|| 37),
        Box::new(move || 1 + (dice.next_u32() % 9_000) as usize),
    ];
    for (k, mut next) in chunkings.into_iter().enumerate() {
        let mut s = Streaming::new(1, RATE, Options::default());
        let mut at = 0usize;
        while at < mono.len() {
            let n = next().min(mono.len() - at);
            s.push(&mono[at..at + n]);
            at += n;
        }
        assert_eq!(s.frames(), mono.len() as u64, "chunking {k}: the stream lost count of its frames");
        assert_same_bits(&want, &s.finish(&onsets), &format!("chunking {k}"));
    }
}

/// **What a stream shows while it runs is true and stays true.** Every
/// snapshot is unfinished, its edge never goes back, it keeps up with the
/// audio to within the fixed lag and a window, and a note it shows is in
/// the final analysis as shown: notes appear progressively and never jump.
#[test]
fn a_running_stream_shows_notes_that_do_not_move_afterwards() {
    const RATE: u32 = 48_000;
    let (mono, _) = sing(&phrase(RATE));
    let opts = Options::default();
    let lag_s = opts.lag_hops as f64 * 0.005;
    let mut s = Streaming::new(1, RATE, opts);
    let mut shown: Vec<tangent_melody::analysis::Detected> = Vec::new();
    let (mut edge, mut at) = (0.0f64, 0usize);
    while at < mono.len() {
        let n = 4_096.min(mono.len() - at);
        s.push(&mono[at..at + n]);
        at += n;
        let snap = s.snapshot();
        assert!(!snap.done, "a snapshot of a running stream claims to be finished");
        assert!(snap.analysed_to_s >= edge, "the progress edge went back from {edge} to {}", snap.analysed_to_s);
        edge = snap.analysed_to_s;
        let pushed_s = at as f64 / f64::from(RATE);
        assert!(edge <= pushed_s + 1e-9, "the edge {edge} is ahead of the audio pushed ({pushed_s})");
        assert!(
            edge >= pushed_s - lag_s - 0.15,
            "the edge {edge} is more than the lag and a window behind the audio pushed ({pushed_s})"
        );
        for d in snap.notes.iter() {
            assert!(d.end as f64 / f64::from(RATE) <= edge + 1e-9, "a snapshot shows a note that ends past its own edge: {d:?}");
            if !shown.iter().any(|x| x.start == d.start) {
                shown.push(*d);
            }
        }
    }
    assert!(shown.len() >= 8, "only {} notes were shown before the stream ended", shown.len());
    let last = s.finish(&[]);
    for d in &shown {
        let kept = last.notes.iter().find(|x| x.start == d.start);
        assert!(
            kept.is_some_and(|x| x.vowel == d.vowel && x.end == d.end && (x.centre_c - d.centre_c).abs() <= 1.0),
            "a note the stream showed ({d:?}) is not in the final analysis as shown ({kept:?})"
        );
    }
}

// ── the note taken apart ───────────────────────────────────────────────────

/// **A note is a centre, a vibrato and a slow drift, and taking it apart
/// finds each** (the analysis half of R3). On the answer key itself, so the
/// decomposition is tested apart from the tracker: a vibrato of 60 cents at
/// 4, 5.5 and 7 Hz over a drift of 40 cents. The fitted rate is within 0.2
/// Hz, the extent within 10 %, the centre within 3 cents, and the drift is
/// the line that was sung and holds no vibrato. A plain note has no vibrato
/// worth the name and no drift.
#[test]
fn a_note_comes_apart_into_its_centre_its_vibrato_and_its_drift() {
    const RATE: u32 = 48_000;
    for rate_hz in [4.0f64, 5.5, 7.0] {
        let spec = VoiceSpec::new(RATE).note(SynthNote::new(6400.0, 1.6).vibrato(Vibrato::new(rate_hz, 60.0)).drift(40.0));
        let (_, truth) = sing(&spec);
        let a = truth.to_analysis(RATE);
        let n = truth.notes[0];
        let s = shape::decompose(&a, n.vowel, n.end);
        assert!(s.vib.valid, "{rate_hz} Hz: a 60 cent vibrato was not found");
        assert!((f64::from(s.vib.rate_hz) - rate_hz).abs() <= 0.2, "{rate_hz} Hz: fitted at {} Hz", s.vib.rate_hz);
        assert!((s.vib.extent_c - 60.0).abs() <= 6.0, "{rate_hz} Hz: an extent of 60 cents fitted as {}", s.vib.extent_c);
        assert!((s.centre_c - 6400.0).abs() <= 3.0, "{rate_hz} Hz: centred at {}", s.centre_c);
        assert_eq!(s.drift.len(), a.hops_in(n.vowel, n.end).len(), "{rate_hz} Hz: the drift does not cover the note");
        // The drift is the sung line, -20 to +20 cents: compare the middle
        // 80 %, where no filter's ends are, with the line itself.
        let len = s.drift.len();
        let mut worst = 0.0f32;
        for (i, d) in s.drift.iter().enumerate().skip(len / 10).take(len * 8 / 10) {
            let line = -20.0 + 40.0 * i as f32 / (len - 1) as f32;
            worst = worst.max((d - line).abs());
        }
        assert!(worst <= 6.0, "{rate_hz} Hz: the drift is {worst} cents off the line that was sung (vibrato left in it, or the line lost)");
    }
    let (_, truth) = sing(&VoiceSpec::new(RATE).note(SynthNote::new(6000.0, 1.0)));
    let a = truth.to_analysis(RATE);
    let n = truth.notes[0];
    let s = shape::decompose(&a, n.vowel, n.end);
    assert!(!s.vib.valid, "a plain note was given a vibrato: {:?}", s.vib);
    assert!(s.drift.iter().all(|d| d.abs() <= 2.0), "a plain note was given a drift");
    assert!((s.centre_c - 6000.0).abs() <= 1.0);
}

// ── measurements ───────────────────────────────────────────────────────────

/// **S1.** Three minutes of mono at 48 kHz analyse in 2.5 s, and thirty
/// seconds in 0.35 s, in a release build on one thread of an idle machine.
/// A measurement, because a clock is not an assertion on a busy one: it
/// prints, and fails only at twice the bar.
#[test]
#[ignore = "a measurement: run in release on a quiet machine"]
fn s1_three_minutes_analyse_in_two_and_a_half_seconds() {
    let (mono, _) = sing(&phrase(48_000));
    for (seconds, bar) in [(30usize, 0.35f64), (180, 2.5)] {
        let take: Vec<f32> = mono.iter().copied().cycle().take(48_000 * seconds).collect();
        let t0 = std::time::Instant::now();
        let a = whole(&take, 48_000);
        let took = t0.elapsed().as_secs_f64();
        println!("{seconds} s of 48 kHz mono: {took:.3} s ({:.0}x real time), {} notes; the bar is {bar} s", seconds as f64 / took, a.notes.len());
        assert!(took <= bar * 2.0, "{seconds} s of audio took {took:.2} s, over twice the bar of {bar} s");
    }
}

/// The scorecard: every F1 measure at every rate, printed.
#[test]
#[ignore = "a measurement: prints the f0 scorecard"]
fn the_scorecard() {
    for rate in [44_100u32, 48_000, 96_000] {
        let (mono, truth) = sing(&phrase(rate));
        let a = whole(&mono, rate);
        println!("{rate} Hz: {:?}; {} notes detected of {}", f0_score(&a, &truth), a.notes.len(), truth.notes.len());
    }
}
