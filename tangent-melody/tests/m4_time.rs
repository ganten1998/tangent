//! **A voice moved in time: what the time stage has to prove.**
//!
//! The laws of `render::time`, against the synthetic singer and its answer
//! key, each at 44.1, 48 and 96 kHz. The plans are `compose`'s own, from the
//! rhythm macro on a grid the phrase was not sung to or from a hand on one
//! note, because where the anchors stand is half of what can go wrong.
//!
//! The clicks are found by `clicks`, which is told what the take plays there
//! and so never blames the render for a singer's own closure or consonant.
//!
//! The `#[ignore]`d test is a measurement:
//!
//! ```text
//! cargo test --release -p tangent-melody --test m4_time -- --ignored --nocapture
//! ```

mod measures;
use measures::{apart, formants, harmonics, percentile, vowel, VOWELS};

use tangent_melody::analysis::{analyse, Analysis, Options};
use tangent_melody::clicks;
use tangent_melody::model::{ClipEdits, TrackMacros};
use tangent_melody::plan::{compose, LinearMap, Plan, TimeAnchor};
use tangent_melody::render::time::{render, Layout, Move, Path};
use tangent_melody::render::{self, Backend};
use tangent_melody::synth::{sing, to_interleaved_stereo, Event, Onset, SynthNote, Truth, Vibrato, VoiceSpec};

const RATES: [u32; 3] = [44_100, 48_000, 96_000];
/// Where the dial is stopped, and the grids, seconds: a semiquaver and a
/// quaver triplet, about.
const DIAL: [f32; 5] = [0.1, 0.25, 0.5, 0.75, 1.0];
const GRIDS: [f64; 2] = [0.125, 0.21];

// ── the material ───────────────────────────────────────────────────────────

/// A sung phrase, off every grid here: each kind of onset, rests, a breath,
/// a sibilant, vibrato, and three notes sung without a gap, where there is no
/// quiet place to put a remainder. `low` cents down makes it a chest voice.
fn phrase(rate: u32, low: f32) -> VoiceSpec {
    let vib = Vibrato { rate_hz: 5.5, extent_c: 40.0, delay_s: 0.15, ramp_s: 0.10, phase: 0.0 };
    VoiceSpec::new(rate)
        .note(SynthNote::new(5500.0 - low, 0.45))
        .rest(0.12)
        .note(SynthNote::new(5700.0 - low, 0.40).onset(Onset::Plosive))
        .rest(0.10)
        .note(SynthNote::new(6000.0 - low, 0.90).vibrato(vib))
        .rest(0.15)
        .note(SynthNote::new(6200.0 - low, 0.35).onset(Onset::Sibilant(0.09)).scoop(80.0))
        .rest(0.10)
        .event(Event::Breath { dur_s: 0.30, level_db: -24.0 })
        .rest(0.08)
        .note(SynthNote::new(6400.0 - low, 0.50).overshoot(30.0))
        .note(SynthNote::new(6700.0 - low, 0.60).onset(Onset::Legato(0.06)))
        .note(SynthNote::new(6500.0 - low, 0.33).onset(Onset::Legato(0.05)))
        .rest(0.14)
        .note(SynthNote::new(6900.0 - low, 0.80).vibrato(vib).drift(25.0))
        .rest(0.12)
        .note(SynthNote::new(7600.0 - low, 0.55))
}

/// The rhythm macro at `dial`, on a grid every `grid` seconds.
fn quantized(a: &Analysis, dial: f32, center: f32, grid: f64) -> Plan {
    let m = TrackMacros { quantize: dial, center, ..TrackMacros::default() };
    planned(a, None, Some(&m), grid)
}

fn planned(a: &Analysis, edits: Option<&ClipEdits>, m: Option<&TrackMacros>, grid: f64) -> Plan {
    let map = LinearMap { start_s: 0.0, offset_frames: 0.0, rate: a.rate, speed: 1.0 };
    compose(a, edits, m, &map, &|s| (s / grid).round() * grid)
}

/// Every vowel `f` times as long, its consonant and first 40 ms and the rests
/// as they were. The dial moves a note whole and so mostly leaves its vowel
/// alone; a hand on an edge does this, and the plan's limits are a half and
/// two.
fn stretched(a: &Analysis, f: f64) -> Plan {
    let (mut anchors, mut by) = (vec![TimeAnchor { src: 0, dst: 0 }], 0i64);
    for n in a.notes.iter() {
        let head = n.vowel + (u64::from(a.rate) / 25).min((n.end - n.vowel) / 2);
        let to = |at: u64, by: i64| TimeAnchor { src: at, dst: (at as i64 + by) as u64 };
        anchors.extend([to(n.start, by), to(head, by)]);
        by += ((f - 1.0) * (n.end - head) as f64).round() as i64;
        anchors.push(to(n.end, by));
    }
    anchors.dedup_by_key(|a| a.src);
    Plan { pitch: Vec::new(), anchors }
}

const LONGER: [f64; 5] = [0.52, 0.75, 1.2, 1.6, 1.95];

fn moved(x: &[f32], a: &Analysis, p: &Plan) -> Vec<f32> {
    render(x, 1, a, &p.pitch, &p.anchors).expect("a note moves")
}

/// The plan's map, both ways, straight between the anchors.
fn along(anchors: &[TimeAnchor], at: f64, back: bool) -> f64 {
    let pair = |a: &TimeAnchor| if back { (a.dst as f64, a.src as f64) } else { (a.src as f64, a.dst as f64) };
    let mut last = (0.0, 0.0);
    for a in anchors.iter().map(pair) {
        if at < a.0 {
            return last.1 + (at - last.0) * (a.1 - last.1) / (a.0 - last.0).max(1.0);
        }
        last = a;
    }
    last.1 + at - last.0
}

/// The answer key of the render: the notes where the plan puts them, and at
/// every hop the pitch that was sung at the place it plays.
fn landed(t: &Truth, anchors: &[TimeAnchor]) -> Truth {
    let mut out = t.clone();
    let to = |f: u64| along(anchors, f as f64, false).round() as u64;
    for n in &mut out.notes {
        (n.start, n.vowel, n.end) = (to(n.start), to(n.vowel), to(n.end));
    }
    let hop = t.hop_s * f64::from(t.rate);
    let hops = along(anchors, t.f0_cents.len() as f64 * hop, false) / hop;
    out.f0_cents = (0..hops.ceil() as usize)
        .map(|h| {
            let from = along(anchors, h as f64 * hop, true) / hop;
            let (i, u) = (from.floor().max(0.0) as usize, (from - from.floor()) as f32);
            match (t.f0_cents.get(i), t.f0_cents.get(i + 1)) {
                (Some(a), Some(b)) => a + (b - a) * u,
                _ => f32::NAN,
            }
        })
        .collect();
    out
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

// ── T1: no step ────────────────────────────────────────────────────────────

/// **T1, the law this stage was written for.** A head voice and a chest voice
/// (a phrase from G3 and one from G2), the dial at every stop, on two grids,
/// with and without the pitch macro on top, and every vowel at half to twice
/// its length: the detector finds no click in the render that is not in the
/// take. The warp that stood here gave 6 to 9 of them on such a phrase at any
/// stop of the dial, up to 91 times over their neighbourhood. Undone (each
/// crossing a cut), the first plan of all has one, 18 times over. Undone (no
/// slack between crossings that come thick), a vowel at half its length has
/// two.
#[test]
fn t1_no_step_at_any_setting_of_the_dial() {
    for rate in RATES {
        for low in [0.0f32, 1200.0] {
            let (x, t) = sing(&phrase(rate, low));
            let a = t.to_analysis(rate);
            let clean = |p: &Plan, what: &str| {
                let voice = render::render(&x, 1, rate, &a, p, Backend::default());
                let voice = voice.as_deref().unwrap_or(&x);
                let found = clicks::added(voice, &moved(voice, &a, p), rate, &|n| along(&p.anchors, n as f64, true));
                assert_eq!(found, [], "{rate} Hz, {low} down, {what}");
            };
            for grid in GRIDS {
                for (dial, center) in DIAL.map(|d| (d, 0.0)).into_iter().chain([(1.0, 1.0)]) {
                    clean(&quantized(&a, dial, center, grid), &format!("grid {grid}, dial {dial}, center {center}"));
                }
            }
            for f in LONGER {
                clean(&stretched(&a, f), &format!("vowels {f} times as long"));
            }
        }
    }
}

/// **T1, a sound inside a note is heard once.** A tick of a tongue, put into
/// the middle of a held vowel at forty places a third of a period apart, in a
/// note that becomes longer and in one that becomes shorter: it is in the
/// render once, however the crossings fall. Undone (no burst looked for), 14 of
/// the eighty are heard twice.
#[test]
fn t1_a_burst_is_played_once() {
    const RATE: u32 = 48_000;
    let (x, t) = sing(&VoiceSpec::new(RATE).rest(0.1).note(SynthNote::new(5700.0, 0.9)).rest(0.3));
    let a = t.to_analysis(RATE);
    let n = a.notes[0].clone();
    let period = f64::from(RATE) / tangent_melody::hz_of_cents(5700.0);
    let mut wrong = Vec::new();
    for to in [n.end + 9_000, n.end - 9_000] {
        let mut e = ClipEdits::snapshot_from(&a);
        assert!(e.set_end(0, to));
        let p = planned(&a, Some(&e), None, 1.0);
        for k in 0..40 {
            let at = n.vowel as usize + 12_000 + (f64::from(k) * period / 3.0) as usize;
            let mut with = x.clone();
            for (i, v) in with[at..at + 24].iter_mut().enumerate() {
                *v += 0.3 * if i % 2 == 0 { 1.0 } else { -1.0 } * (1.0 - i as f32 / 24.0);
            }
            assert_eq!(clicks::find(&with, RATE).len(), 1, "the fixture has no tick");
            let ticks = clicks::find(&moved(&with, &a, &p), RATE).len();
            if ticks != 1 {
                wrong.push((to > n.end, k, ticks));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of eighty ticks: {wrong:?}", wrong.len());
}

/// The plan's own road from the take to the render, laid over any sound at
/// all: the places are found by `x` and what is read there is `probe`'s.
fn through(x: &[f32], a: &Analysis, p: &Plan, probes: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let layout = Layout::new(&p.anchors, x.len(), a);
    let paths: Vec<_> = layout.moves.iter().map(|m| (m.dst(), m.path(x, 1, a, &p.pitch))).collect();
    let lay = |probe: &Vec<f32>| {
        let mut out = vec![0.0f32; layout.frames];
        for b in &layout.blocks {
            b.lay(probe, 1, &mut out[b.dst..b.dst + b.len]);
        }
        for (dst, path) in &paths {
            path.lay(probe, 1, &mut out[dst.clone()]);
        }
        out
    };
    probes.iter().map(lay).collect()
}

/// How many times each of `spans` of the take is heard in the render: 1 when
/// all of it is played once, more when a crossing goes back over any of it,
/// however softly it is faded. Told for the 8 ms of it that are furthest from
/// once, so that one millisecond of a long consonant is not lost in the rest.
/// `weight` says how much each frame of a span counts, from 0 to 1 along it.
fn times_heard(x: &[f32], a: &Analysis, p: &Plan, spans: &[std::ops::Range<usize>], weight: &dyn Fn(usize, f32) -> f32) -> Vec<f64> {
    let part = a.rate as usize / 125;
    let parts: Vec<(usize, std::ops::Range<usize>)> = spans
        .iter()
        .enumerate()
        .flat_map(|(i, s)| (0..s.len() / part).map(move |k| (i, s.start + k * part..if k + 1 == s.len() / part { s.end } else { s.start + (k + 1) * part })))
        .collect();
    let probes: Vec<Vec<f32>> = parts
        .iter()
        .map(|(i, s)| {
            let mut probe = vec![0.0f32; x.len()];
            for at in s.clone() {
                probe[at] = weight(*i, (at - spans[*i].start) as f32 / spans[*i].len() as f32);
            }
            probe
        })
        .collect();
    let mut times = vec![1.0f64; spans.len()];
    for (((i, _), out), probe) in parts.iter().zip(through(x, a, p, &probes)).zip(&probes) {
        let sum = |x: &[f32]| x.iter().map(|v| f64::from(*v)).sum::<f64>();
        let heard = sum(&out) / sum(probe);
        if (heard - 1.0).abs() > (times[*i] - 1.0).abs() {
            times[*i] = heard;
        }
    }
    times
}

/// **T1, a note begins once.** A plosive, a sibilant and a soft onset behind a
/// rest, at both ends of the dial's reach and with the rest made longer and
/// shorter by hand: from two milliseconds before the note to ten into its
/// vowel, the take is heard exactly once. So is the attack of anything in a rest
/// that no note was made of, a burst or a syllable too short to be a note,
/// wherever in the rest it stands. Undone (a path let past its move's end), 35 of 480
/// are not, a soft onset 1.31 times. Undone (no attack looked for), 6 are not,
/// the syllable's.
#[test]
fn t1_an_attack_is_heard_once() {
    let (mut all, mut wrong) = (0, Vec::new());
    for rate in RATES {
        let ms = rate as usize / 1000;
        for low in [0.0f32, 1200.0] {
            let spec = VoiceSpec::new(rate)
                .note(SynthNote::new(5500.0 - low, 0.45))
                .rest(0.16)
                .note(SynthNote::new(5700.0 - low, 0.40).onset(Onset::Plosive))
                .rest(0.13)
                .note(SynthNote::new(6200.0 - low, 0.35).onset(Onset::Sibilant(0.09)))
                .rest(0.21)
                .note(SynthNote::new(6000.0 - low, 0.50))
                .rest(0.15);
            let (clean, t) = sing(&spec);
            let a = t.to_analysis(rate);
            let hand = |i: usize, by: i64| {
                let mut e = ClipEdits::snapshot_from(&a);
                assert!(e.move_notes(&[i], by * ms as i64));
                planned(&a, Some(&e), None, 1.0)
            };
            let mut plans: Vec<(String, Plan)> = GRIDS.map(|g| (format!("grid {g}"), quantized(&a, 1.0, 0.0, g))).into();
            plans.extend([(1, -50), (1, -21), (1, 33), (2, -40), (2, 47), (3, -70), (3, 25), (3, 90)].map(|(i, by)| (format!("note {i} by {by} ms"), hand(i, by))));
            // Something no note was made of goes into the rest before the last
            // note, a little further on for each plan: a burst by itself, or
            // a short syllable, with a vowel as sharp as the burst behind it.
            let rest = a.notes[2].end as usize;
            let first = a.notes[1].start as usize;
            let syllable: Vec<f32> = clean[first..first + 70 * ms].iter().enumerate().map(|(i, v)| v * ((70 * ms - i) as f32 / (10 * ms) as f32).min(1.0)).collect();
            let burst: Vec<f32> = (0..8 * ms).map(|i| 0.15 * ((i as f32 * 12.9898).sin() * 43_758.547).fract() * (1.0 - i as f32 / (8 * ms) as f32)).collect();
            for (k, (what, p)) in plans.iter().enumerate() {
                for (extra, sound) in [("a burst in a rest", &burst), ("a syllable in a rest", &syllable)] {
                    let at = rest + (20 + 11 * k) * ms;
                    let mut x = clean.clone();
                    for (v, s) in x[at..].iter_mut().zip(sound) {
                        *v += s;
                    }
                    let mut spans: Vec<_> = a.notes[1..].iter().map(|n| n.start as usize - 2 * ms..n.vowel as usize + 10 * ms).collect();
                    spans.push(at..at + 8 * ms);
                    // Every frame of an onset counts the same. The other two die
                    // away over all of their eight milliseconds, and the last
                    // of that may be faded out: each frame counts by about the
                    // energy it has.
                    let weight = |i: usize, along: f32| if i == 3 { (-4.0 * along).exp() } else { 1.0 };
                    for (i, times) in times_heard(&x, &a, p, &spans, &weight).into_iter().enumerate() {
                        all += 1;
                        if (times - 1.0).abs() > 0.02 {
                            wrong.push(format!("{rate} Hz, {low} down, {what}: {} {times:.2} times", ["a plosive", "a sibilant", "a soft onset", extra][i]));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {all}: {wrong:#?}", wrong.len());
}

/// **T1, the closures keep their step.** Where a loud voice is crossed over,
/// the two sides are the same waveform: no crossing between places less than
/// 0.6 alike, a period either side, within 25 dB of the note's own level, at any
/// stop of the dial, with the vowels at half to twice their length, and with
/// notes that run into each other. What the periods leave over is read off the
/// take's speed instead, and by under a semitone wherever a note is held.
/// Undone (any likeness will do), 4 crossings of 13,799 are not alike; the
/// first build of this stage had 129. Undone (nothing taken of the rest behind
/// a note), 2 are not.
#[test]
fn t1_a_loud_voice_is_crossed_between_like_places() {
    let (mut all, mut broken, mut steep) = (0, Vec::new(), Vec::new());
    for rate in RATES {
        let ms = rate as usize / 1000;
        for low in [0.0f32, 1200.0] {
            let (x, t) = sing(&phrase(rate, low));
            let a = t.to_analysis(rate);
            let hop = t.hop_s * f64::from(rate);
            let period = |at: f64| t.f0_cents.get((at / hop).round() as usize).filter(|c| c.is_finite()).map(|c| f64::from(rate) / tangent_melody::hz_of_cents(f64::from(*c)));
            let level = |at: usize, half: usize| x[at.saturating_sub(half)..(at + half).min(x.len())].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (2 * half) as f64;
            let dials = GRIDS.iter().flat_map(|g| DIAL.map(|d| (format!("grid {g}, dial {d}"), quantized(&a, d, 0.0, *g))));
            for (what, p) in dials.chain(LONGER.map(|f| (format!("vowels {f} times as long"), stretched(&a, f)))) {
                for m in &Layout::new(&p.anchors, x.len(), &a).moves {
                    let path = m.path(&x, 1, &a, &[]);
                    let from: Vec<f64> = (0..m.dst().len()).map(|i| path.from(i)).collect();
                    let loud = a.notes.iter().filter(|n| (n.start as usize) < m.src().end + 20 * ms && n.end as usize + 20 * ms > m.src().start);
                    let loud = loud.map(|n| level((n.vowel + n.end) as usize / 2, 20 * ms)).fold(0.0f64, f64::max);
                    for (i, w) in from.windows(2).enumerate() {
                        let (Some(one), Some(_)) = (period(w[0]), period(w[1])) else { continue };
                        let half = one.round() as usize;
                        let (u, v) = (w[0] as usize, w[1] as usize);
                        if u.min(v) < half || u.max(v) + half > x.len() || level(u, half).max(level(v, half)) < 0.003 * loud {
                            continue;
                        }
                        let by = w[1] - w[0] - 1.0;
                        if by.abs() < 2.0 {
                            if by.abs() > 0.06 && level(u, half) > 0.5 * loud {
                                steep.push((what.clone(), rate, low, i / ms, 1731.0 * by));
                            }
                            continue;
                        }
                        all += 1;
                        let (mut uv, mut uu, mut vv) = (0.0f64, 1e-12f64, 1e-12f64);
                        for (r, s) in x[u - half..u + half].iter().zip(&x[v - half..v + half]) {
                            let (r, s) = (f64::from(*r), f64::from(*s));
                            (uv, uu, vv) = (uv + r * s, uu + r * r, vv + s * s);
                        }
                        // The waveforms alone: a note that dies away is no
                        // less itself for being softer a period on.
                        let alike = uv / (uu * vv).sqrt();
                        if alike < 0.6 {
                            broken.push(format!("{rate} Hz, {low} down, {what}: {alike:.2} alike, {:.2} periods, {} ms into {} becoming {}, {:.1} dB under", by / one, i / ms, m.src().len() / ms, from.len() / ms, 10.0 * (loud / level(u, half)).log10()));
                        }
                    }
                }
            }
        }
    }
    let (some, head) = (&broken[..broken.len().min(20)], &steep[..steep.len().min(3)]);
    assert!(broken.is_empty() && steep.is_empty(), "{} of {all} crossings: {some:#?}; {} ms read off speed: {head:?}", broken.len(), steep.len() / 48);
}

/// A held note cut off at both its ends, and every kind of short move beside
/// either cut: `each` hears the take, the path, its move and what it is.
fn beside_a_cut(each: &mut dyn FnMut(&[f32], &Path, &Move, String)) {
    for rate in RATES {
        let ms = |n: i64| n * i64::from(rate) / 1000;
        for cents in [4300.0, 5200.0, 6400.0] {
            let (x, a) = cut_off(rate, cents);
            let len = x.len() as i64;
            for long in [40, 70, 110, 180] {
                for by in [-60, -31, -17, -8, 5, 12, 26, 41, 90].iter().filter(|by| **by * 2 > -long) {
                    for tail in [0, 1, 3, 6] {
                        let at = |src: i64, dst: i64| TimeAnchor { src: src as u64, dst: dst as u64 };
                        let end = len - ms(tail) - 1;
                        let late = [at(0, 0), at(end - ms(long), end - ms(long)), at(end, end + ms(*by))];
                        let early = [at(ms(tail), ms(tail)), at(ms(tail + long), ms(tail + long + by))];
                        for (which, anchors) in [("last", &late[..]), ("first", &early[..])] {
                            for m in &Layout::new(anchors, x.len(), &a).moves {
                                let what = format!("{rate} Hz, {cents}, the {which} {long} ms by {by}, {tail} from the cut");
                                each(&x, &m.path(&x, 1, &a, &[]), m, what);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn cut_off(rate: u32, cents: f32) -> (Vec<f32>, Analysis) {
    let (x, t) = sing(&VoiceSpec::new(rate).note(SynthNote::new(cents, 1.2)));
    let (n, by) = (&t.notes[0], rate as usize / 5);
    let x = x[n.vowel as usize + by..n.end as usize - by].to_vec();
    let a = analyse(&x, 1, rate, &[], &Options::default());
    (x, a)
}

/// **T1, a take that was cut off in the middle of a note**, at both its ends:
/// the move that reaches the cut never reads past it, which would be a step
/// into silence and back. Asked of the paths themselves, laid over a take of
/// ones, where all there is outside is nought. Undone (a path let past the
/// ends), 31 of the 2,304 do.
#[test]
fn t1_a_take_cut_off_in_a_note_is_not_read_past() {
    let (mut past, mut all) = (Vec::new(), 0);
    beside_a_cut(&mut |x, path, m, what| {
        let mut out = vec![0.0f32; m.dst().len()];
        path.lay(&vec![1.0; x.len()], 1, &mut out);
        all += 1;
        if out.iter().any(|v| *v < 0.5) {
            past.push(what);
        }
    });
    assert!(past.is_empty(), "{} of {all} paths leave the take: {:?}", past.len(), &past[..past.len().min(8)]);
}

/// **T1, what is left over**: a held note cut off at both ends has no glide
/// and no rest to hide it in, and it is spread, not put in one place. No path
/// reads the take more than a fifth off its speed anywhere, and stretched over
/// all of it nothing clicks. Undone (no bound, and a short step's speed told as
/// a whole one's), two of the 45 renders click in their last two milliseconds,
/// and 21 paths read it up to 1,501 cents off.
#[test]
fn t1_what_is_left_over_is_spread() {
    let mut found = Vec::new();
    for rate in RATES {
        for cents in [4300.0, 5200.0, 6400.0] {
            let (x, a) = cut_off(rate, cents);
            let last = x.len() - rate as usize / 300;
            for f in LONGER {
                let anchors = [TimeAnchor { src: 0, dst: 0 }, TimeAnchor { src: last as u64, dst: (last as f64 * f) as u64 }];
                let y = moved(&x, &a, &Plan { pitch: Vec::new(), anchors: anchors.to_vec() });
                let here = clicks::added(&x, &y, rate, &|n| along(&anchors, n as f64, true));
                found.extend(here.iter().map(|c| (rate, cents, f, y.len() - c.at, c.by)));
            }
        }
    }
    let (mut steep, mut most) = (Vec::new(), 0.0f64);
    beside_a_cut(&mut |_, path, _, what| {
        let cents = path.cost().1;
        most = most.max(cents);
        if cents > 316.0 {
            steep.push(what);
        }
    });
    let head = &steep[..steep.len().min(4)];
    assert!(found.is_empty() && steep.is_empty(), "{} clicks: {found:?}; {} paths read too fast, {most:.0} cents: {head:?}", found.len(), steep.len());
}

/// **T1, the level.** No hole and no lump where the render leaves the take:
/// over any 20 ms inside a held vowel, at half to twice its length, it is
/// within 1.5 dB of the take there. Undone (a jump of 4 ms wherever it lands),
/// it falls by 1.9 dB.
#[test]
fn t1_the_level_holds_through_every_crossing() {
    for rate in RATES {
        for low in [0.0f32, 1200.0] {
            let (x, t) = sing(&phrase(rate, low));
            let a = t.to_analysis(rate);
            for f in LONGER {
                let p = stretched(&a, f);
                let y = moved(&x, &a, &p);
                let half = rate as usize / 100;
                let level = |x: &[f32], at: usize| {
                    let e: f64 = x[at - half..at + half].iter().map(|v| f64::from(*v).powi(2)).sum();
                    10.0 * (e / (2 * half) as f64).log10()
                };
                for n in &landed(&t, &p.anchors).notes {
                    let (lo, hi) = (n.vowel as usize + 6 * half, n.end as usize - 6 * half);
                    for at in (lo..hi.max(lo)).step_by(half) {
                        let was = along(&p.anchors, at as f64, true) as usize;
                        let off = level(&y, at) - level(&x, was);
                        assert!(off.abs() < 1.5, "{rate} Hz, {low} down, vowels {f} times as long: {off:+.2} dB at {at}");
                    }
                }
            }
        }
    }
}

// ── T2 and T3: what was sung ───────────────────────────────────────────────

/// How far the render's own analysis is from the pitch that was sung, in the
/// cores of its notes, cents, and how many hops of them lost their voice.
fn pitch_errors(y: &[f32], t: &Truth) -> (Vec<f64>, usize) {
    let heard = analyse(y, 1, t.rate, &[], &Options::default());
    let rate = f64::from(t.rate);
    let (mut errors, mut lost) = (Vec::new(), 0);
    for n in &t.notes {
        let (lo, hi) = (n.vowel as f64 / rate + 0.08, n.end as f64 / rate - 0.05);
        for h in (lo / t.hop_s).ceil() as usize..(hi / t.hop_s) as usize {
            let got = f64::from(heard.f0_cents[h]);
            if got.is_finite() {
                errors.push((got - f64::from(t.f0_cents[h])).abs());
            } else {
                lost += 1;
            }
        }
    }
    (errors, lost)
}

/// **T2. Time moves no pitch**: with every vowel at half to twice its length
/// the median error against what was sung is under 5 cents, and the 95th
/// percentile under 20. Undone (nothing taken of the rest behind a note), the
/// median of the low one is 6.3. Undone (all of it read faster or slower and nothing
/// crossed), the 95th is 370. Undone (the last whole periods given up on where
/// a move ends in a rest), a low note at half its length is 103 cents sharp from
/// end to end.
#[test]
fn t2_the_pitch_is_the_one_that_was_sung() {
    for rate in RATES {
        for low in [0.0f32, 1200.0] {
            let (x, t) = sing(&phrase(rate, low));
            let a = t.to_analysis(rate);
            for (what, p) in GRIDS.map(|g| (g, quantized(&a, 1.0, 0.0, g))).into_iter().chain(LONGER.map(|f| (f, stretched(&a, f)))) {
                let (e, lost) = pitch_errors(&moved(&x, &a, &p), &landed(&t, &p.anchors));
                let share = lost as f64 / (lost + e.len()) as f64;
                let (p50, p95) = (percentile(e.clone(), 0.5), percentile(e, 0.95));
                assert!(p50 < 5.0 && p95 < 20.0 && share < 0.01, "{rate} Hz, {low} down, {what}: {p50:.2} and {p95:.2} cents, {share:.3} lost");
            }
        }
    }
}

/// **T3. The vowels keep their formants**, as law R5 has it and measured as
/// R5 is: F1 and F2 of three vowels at half to twice their length move less
/// than 3 %, where that law allows a pitch render 6. Undone (all of it read
/// faster or slower), one moves by 39.
#[test]
fn t3_the_vowel_keeps_its_formants() {
    for rate in RATES {
        for v in VOWELS {
            let (x, t) = vowel(rate, v, 0.0);
            let own = formants(&harmonics(&x, &t, 0.0));
            let a = t.to_analysis(rate);
            for f in [0.75, 1.2, 1.95] {
                let p = stretched(&a, f);
                let y = moved(&x, &a, &p);
                let by = apart(formants(&harmonics(&y, &landed(&t, &p.anchors), 0.0)), own);
                assert!(by < 0.03, "{rate} Hz, {f} times as long: a formant of {:?} moves by {:.1} %", v.hz, 100.0 * by);
            }
        }
    }
}

// ── T4: where the plan says ────────────────────────────────────────────────

/// **T4. The onsets land where the plan says**, within 2 ms. Measured on the
/// sound: each note's own beginning (its consonant and the first 40 ms of its
/// vowel) is looked for in the render 15 ms either side of where the plan has
/// it, and the best match is there. It is also a good one: a beginning is
/// never stretched. Undone (the ends of what runs at its own speed left out of
/// the map), the first note begins 4.9 ms off.
#[test]
fn t4_every_onset_lands_where_the_plan_says() {
    for rate in RATES {
        let (x, t) = sing(&phrase(rate, 0.0));
        let a = t.to_analysis(rate);
        let ms = rate as usize / 1000;
        for grid in GRIDS {
            for dial in DIAL {
                let p = quantized(&a, dial, 0.0, grid);
                let y = moved(&x, &a, &p);
                for n in a.notes.iter() {
                    let head = n.start as usize..n.vowel as usize + 40 * ms;
                    let to = along(&p.anchors, n.start as f64, false).round() as i64;
                    let alike = |by: i64| {
                        let at = (to + by) as usize;
                        let (mut ab, mut aa, mut bb) = (0.0f64, 1e-12f64, 1e-12f64);
                        for (u, v) in x[head.clone()].iter().zip(&y[at..at + head.len()]) {
                            let (u, v) = (f64::from(*u), f64::from(*v));
                            (ab, aa, bb) = (ab + u * v, aa + u * u, bb + v * v);
                        }
                        ab / (aa * bb).sqrt()
                    };
                    let reach = 15 * ms as i64;
                    let best = (-reach.min(to)..=reach).max_by(|p, q| alike(*p).total_cmp(&alike(*q))).unwrap();
                    assert!(best.unsigned_abs() as usize <= 2 * ms && alike(best) > 0.99, "{rate} Hz, grid {grid}, dial {dial}: the note at {} begins {best} frames off, {:.3} alike", n.start, alike(best));
                }
            }
        }
    }
}

// ── T5: a note nobody moved ────────────────────────────────────────────────

/// **T5. One note moved by hand moves alone.** The notes around it keep their
/// samples to the bit where they were, and the note itself keeps its own to
/// the bit in its new place: all that is rendered is in the rests beside it.
/// Undone (no copies, all of it one move), the note itself is not.
#[test]
fn t5_a_note_nobody_moved_keeps_its_bits() {
    for rate in RATES {
        let (x, t) = sing(&phrase(rate, 0.0));
        let a = t.to_analysis(rate);
        for by_ms in [-30i64, 12, 35] {
            let mut e = ClipEdits::snapshot_from(&a);
            let by = by_ms * i64::from(rate) / 1000;
            assert!(e.move_notes(&[2], by));
            let p = planned(&a, Some(&e), None, 1.0);
            let y = moved(&x, &a, &p);
            assert_eq!(y.len(), x.len(), "the clip is as long as it was");
            for (i, n) in a.notes.iter().enumerate() {
                let (from, to) = (n.start as usize, n.end as usize);
                let shift = if i == 2 { by } else { 0 };
                let there = &y[(from as i64 + shift) as usize..(to as i64 + shift) as usize];
                assert!(bits(there) == bits(&x[from..to]), "{rate} Hz, {by_ms} ms: note {i} is not the take's own samples");
            }
            assert_eq!(clicks::added(&x, &y, rate, &|n| along(&p.anchors, n as f64, true)), [], "{rate} Hz, {by_ms} ms");
        }
    }
}

/// **T5, the dial back at 0**: no anchors, and so no render at all. The host
/// keeps the `Arc` it had.
#[test]
fn t5_the_dial_at_nothing_renders_nothing() {
    let (x, t) = sing(&phrase(48_000, 0.0));
    let a = t.to_analysis(48_000);
    let p = quantized(&a, 0.0, 0.0, 0.125);
    assert!(p.is_identity());
    assert_eq!(render(&x, 1, &a, &p.pitch, &p.anchors), None);
    let still = [TimeAnchor { src: 500, dst: 500 }, TimeAnchor { src: 9000, dst: 9000 }];
    assert_eq!(render(&x, 1, &a, &[], &still), None, "anchors on themselves move nothing");
}

// ── T6: the same bits ──────────────────────────────────────────────────────

/// **T6. The same bits**, twice over, and from the parts laid in the other
/// order by hands of their own, which is how the host lays them. A move's key
/// is the same wherever it lands and another for every other move. Undone (the
/// knots left out of the key), eight moves share one.
#[test]
fn t6_the_same_bits_from_any_order() {
    for rate in RATES {
        let (x, t) = sing(&phrase(rate, 0.0));
        let a = t.to_analysis(rate);
        let p = quantized(&a, 1.0, 0.0, 0.125);
        let y = moved(&x, &a, &p);
        assert!(bits(&y) == bits(&moved(&x, &a, &p)));
        let layout = Layout::new(&p.anchors, x.len(), &a);
        let mut z = vec![0.0f32; layout.frames];
        for b in layout.blocks.iter().rev() {
            b.lay(&x, 1, &mut z[b.dst..b.dst + b.len]);
        }
        let parts: Vec<(usize, Vec<f32>)> = std::thread::scope(|s| {
            let hands: Vec<_> = layout.moves.iter().rev().map(|m| {
                let (x, a, p) = (&x, &a, &p);
                s.spawn(move || {
                    let mut out = vec![0.0f32; m.dst().len()];
                    m.path(x, 1, a, &p.pitch).lay(x, 1, &mut out);
                    (m.dst().start, out)
                })
            }).collect();
            hands.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (at, part) in parts {
            z[at..at + part.len()].copy_from_slice(&part);
        }
        assert!(bits(&y) == bits(&z), "{rate} Hz: in parts it is another render");

        let mut keys: Vec<u64> = layout.moves.iter().map(|m| m.key(rate, &p.pitch, Backend::default())).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), layout.moves.len(), "two moves under one key");
        let m = &layout.moves[0];
        let mut later = m.clone();
        later.knots.iter_mut().for_each(|k| k.1 += 480);
        assert_eq!(m.key(rate, &[], Backend::default()), later.key(rate, &[], Backend::default()), "where it lands is not in the key");
    }
}

/// **T6, a note is its own**: under a quantize, which has an anchor on every
/// attack and leaves nothing at its own length, another landing for one note
/// changes the stretch before it and the one after it, and not a sample
/// behind the next attack that comes out of a rest. Nor does a take that
/// begins later. Undone (the moves of a quantize left in one chain),
/// the notes behind it are played another way.
#[test]
fn t6_a_note_does_not_hang_on_the_ones_before_it() {
    for rate in RATES {
        let (x, t) = sing(&phrase(rate, 0.0));
        let a = t.to_analysis(rate);
        let ms = i64::from(rate) / 1000;
        let quantize = |first: i64| -> Vec<TimeAnchor> {
            let on = |i: usize| if i == 1 { first } else if i % 2 == 0 { 22 } else { -17 };
            let attacks = a.notes.iter().enumerate().skip(1).map(|(i, n)| TimeAnchor { src: n.start, dst: (n.start as i64 + on(i) * ms) as u64 });
            std::iter::once(TimeAnchor { src: 0, dst: 0 }).chain(attacks).collect()
        };
        let (one, other) = (quantize(-17), quantize(9));
        let (y, z) = (render(&x, 1, &a, &[], &one).unwrap(), render(&x, 1, &a, &[], &other).unwrap());
        let (first, next) = (one[1].dst.min(other[1].dst) as usize, one[2].dst as usize);
        assert!(bits(&y[first..next]) != bits(&z[first..next]), "{rate} Hz: the note that lands elsewhere is as it was");
        assert!(bits(&y[next..]) == bits(&z[next..]), "{rate} Hz: the notes behind it are played another way");
        // Two of the attacks are sung into, and stay inside their move.
        let layout = Layout::new(&one, x.len(), &a);
        let ends: Vec<usize> = layout.moves.iter().map(|m| m.src().end).collect();
        assert_eq!(ends.len(), one.len() - 1 - 2, "{rate} Hz: {ends:?}");
        assert_eq!(clicks::added(&x, &y, rate, &|n| along(&one, n as f64, true)), [], "{rate} Hz");
    }
}

// ── T7: stereo ─────────────────────────────────────────────────────────────

/// **T7. The image stands still**: every channel is read at the same places. A
/// voice in the middle stays there to the bit, one to the side by exactly as
/// much, a hard-panned one leaks nothing, one that is upside down on the right
/// is moved like any other, and one that reaches the right ear 9 frames late
/// still does. Undone (the ear hears the plain sum), the upside down one is
/// silence to it, and is crossed anywhere, with a click each time.
#[test]
fn t7_stereo_keeps_its_image() {
    const LATE: usize = 9;
    let (x, t) = sing(&phrase(48_000, 0.0));
    let a = t.to_analysis(48_000);
    let p = quantized(&a, 1.0, 0.0, 0.125);
    let pan = |right: &dyn Fn(usize) -> f32| -> Vec<f32> { (0..x.len()).flat_map(|i| [x[i], right(i)]).collect() };
    let go = |x: &[f32]| render(x, 2, &a, &[], &p.anchors).unwrap();
    assert!(go(&to_interleaved_stereo(&x)).chunks_exact(2).all(|f| f[0].to_bits() == f[1].to_bits()));
    assert!(go(&pan(&|i| 0.5 * x[i])).chunks_exact(2).all(|f| f[1] == 0.5 * f[0]));
    assert!(go(&pan(&|_| 0.0)).chunks_exact(2).all(|f| f[1] == 0.0));
    let down = go(&pan(&|i| -x[i]));
    assert!(down.chunks_exact(2).all(|f| f[1] == -f[0]));
    let left: Vec<f32> = down.chunks_exact(2).map(|f| f[0]).collect();
    assert_eq!(clicks::added(&x, &left, 48_000, &|n| along(&p.anchors, n as f64, true)), []);

    let y = go(&pan(&|i| if i < LATE { 0.0 } else { x[i - LATE] }));
    for n in &landed(&t, &p.anchors).notes {
        let (lo, hi) = (n.vowel as usize + 2000, n.end as usize - 2000);
        let at = |lag: usize| (lo..hi).map(|i| f64::from(y[2 * i]) * f64::from(y[2 * (i + lag) + 1])).sum::<f64>();
        assert_eq!((0..3 * LATE).max_by(|p, q| at(*p).total_cmp(&at(*q))), Some(LATE), "the note at {}", n.start);
    }
}

// ── the corners ────────────────────────────────────────────────────────────

/// **Any list of anchors at all**: two on one frame, pieces of a few frames,
/// speeds far past the plan's own limits, a list that runs past the end, a
/// first frame that moves. The render is as long as the list asks, is finite,
/// and is never louder than the crossings can make it.
#[test]
fn any_list_of_anchors_renders() {
    let (x, t) = sing(&phrase(48_000, 0.0));
    let a = t.to_analysis(48_000);
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let mut seed = 1u64;
    let mut roll = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    for round in 0..200 {
        let (mut s, mut d) = (roll(300), roll(300));
        let mut anchors = Vec::new();
        while s < x.len() as u64 + 2000 && anchors.len() < 60 {
            anchors.push(TimeAnchor { src: s, dst: d });
            let long = if roll(3) == 0 { 12 } else { 40_000 };
            s += roll(long);
            d += if roll(4) == 0 { roll(long) } else { roll(long).min(20_000) };
        }
        let Some(y) = render(&x, 1, &a, &[], &anchors) else { continue };
        let layout = Layout::new(&anchors, x.len(), &a);
        assert_eq!(y.len(), layout.frames);
        let mut laid: Vec<_> = layout.blocks.iter().map(|b| b.dst..b.dst + b.len).chain(layout.moves.iter().map(|m| m.dst())).collect();
        laid.sort_by_key(|r| r.start);
        assert!(laid.windows(2).all(|w| w[0].end == w[1].start), "round {round}: the parts do not meet");
        assert_eq!(laid.last().map(|r| r.end), Some(layout.frames), "round {round}");
        let top = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(y.iter().all(|v| v.is_finite()) && top < 2.0 * peak, "round {round}: {top}");
    }
}

/// Nothing sung, nothing there, and a take shorter than any crossing.
#[test]
fn silence_and_scraps_of_a_take() {
    for frames in [0usize, 1, 7, 100, 3000] {
        let x = vec![0.0f32; frames];
        let a = analyse(&x, 1, 48_000, &[], &Options::default());
        let anchors = [TimeAnchor { src: 1, dst: 40 }, TimeAnchor { src: 60, dst: 80 }];
        if let Some(y) = render(&x, 1, &a, &[], &anchors) {
            assert!(y.iter().all(|v| *v == 0.0), "{frames} frames of silence make a sound");
        }
    }
    // A NaN in the take does not spread past the crossings that read it.
    let (mut x, t) = sing(&phrase(48_000, 0.0));
    let a = t.to_analysis(48_000);
    let p = quantized(&a, 1.0, 0.0, 0.125);
    let own = x.len() / 2;
    x[own] = f32::NAN;
    let y = moved(&x, &a, &p);
    assert!(y.iter().filter(|v| !v.is_finite()).count() <= 2);
}

// ── measurements ───────────────────────────────────────────────────────────

/// The figures behind the bars above.
#[test]
#[ignore = "a measurement"]
fn the_scorecard() {
    for rate in RATES {
        for low in [0.0f32, 1200.0] {
            let (x, t) = sing(&phrase(rate, low));
            let a = t.to_analysis(rate);
            let plans = GRIDS.iter().flat_map(|g| DIAL.map(|d| (format!("grid {g:.3} dial {d:.2}"), quantized(&a, d, 0.0, *g))));
            for (what, p) in plans.chain(LONGER.map(|f| (format!("{f} times as long"), stretched(&a, f)))) {
                {
                    let y = moved(&x, &a, &p);
                    let found = clicks::added(&x, &y, rate, &|n| along(&p.anchors, n as f64, true));
                    let stands = clicks::profile(&y, rate).iter().fold(0.0f64, |m, c| m.max(c.by));
                    let (e, lost) = pitch_errors(&y, &landed(&t, &p.anchors));
                    let layout = Layout::new(&p.anchors, x.len(), &a);
                    let costs: Vec<(usize, f64)> = layout.moves.iter().map(|m| m.path(&x, 1, &a, &[]).cost()).collect();
                    println!(
                        "{rate:>6} low {low:>4} {what}: {} clicks (the most anything stands out {stands:.1}), pitch {:.2} and {:.2} cents, {lost} hops lost, {} moves, {} crossings, most lean {:.0} cents",
                        found.len(),
                        percentile(e.clone(), 0.5),
                        percentile(e, 0.95),
                        layout.moves.len(),
                        costs.iter().map(|c| c.0).sum::<usize>(),
                        costs.iter().fold(0.0f64, |m, c| m.max(c.1)),
                    );
                }
            }
        }
        for v in VOWELS {
            let (x, t) = vowel(rate, v, 0.0);
            let own = formants(&harmonics(&x, &t, 0.0));
            let a = t.to_analysis(rate);
            for f in LONGER {
                let p = stretched(&a, f);
                let got = formants(&harmonics(&moved(&x, &a, &p), &landed(&t, &p.anchors), 0.0));
                println!("{rate:>6} {f} times as long, vowel {:?}: {own:.0?} -> {got:.0?}, {:.2} %", v.hz, 100.0 * apart(got, own));
            }
        }
    }
}
