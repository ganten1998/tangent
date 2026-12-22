//! **A take through Melody's render**, for listening pairs: a flat shift, or
//! every note moved to its nearest semitone, on either backend.
//!
//! ```text
//! cargo run --release -p tangent-melody --example bend -- <in.f32> <rate> <out.f32> \
//!     [--cents <n> | --snap] [--backend vocoder|psola]
//! ```
//!
//! Both files are raw 32-bit float mono, little endian, at `<rate>` hertz.
//! Make one with ffmpeg, and hear one the same way:
//!
//! ```text
//! ffmpeg -ss 30 -t 15 -i take.wav -f f32le -ac 1 in.f32
//! ffmpeg -f f32le -ar 48000 -ac 1 -i out.f32 out.wav
//! ```
//!
//! `--cents` shifts everything that is sung by that much (100 is a
//! semitone). `--snap` (the default) takes each detected note's centre to
//! the nearest semitone and leaves its scoops, drift and vibrato alone; two
//! notes sung without a gap blend over 60 ms. The backend is the vocoder
//! unless said otherwise.
//!
//! It then listens to its own output and says what it measured: how far the
//! pitch is from what was asked, how the level changed, whether anything
//! jumps that did not jump in the source, and whether what is not sung kept
//! its bits.

use std::sync::Arc;
use std::time::Instant;

use tangent_melody::analysis::{analyse, Analysis, Options};
use tangent_melody::plan::{PitchRegion, Plan};
use tangent_melody::render::{render, Backend};

const USAGE: &str = "usage: bend <in.f32> <rate> <out.f32> [--cents <n> | --snap] [--backend vocoder|psola]";

struct Ask {
    from: String,
    to: String,
    rate: u32,
    /// A flat shift, or `None` to snap.
    cents: Option<f32>,
    backend: Backend,
}

fn ask(args: &[String]) -> Result<Ask, String> {
    let mut plain = Vec::new();
    let (mut cents, mut backend) = (None, Backend::default());
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--cents" => {
                let n = args.next().ok_or("--cents wants a number")?;
                cents = Some(n.parse::<f32>().ok().filter(|c| c.is_finite()).ok_or(format!("{n} is not a number of cents"))?);
            }
            "--snap" => cents = None,
            "--backend" => {
                backend = match args.next().map(String::as_str) {
                    Some("vocoder") => Backend::Vocoder,
                    Some("psola") => Backend::Psola,
                    _ => return Err("--backend wants vocoder or psola".into()),
                }
            }
            flag if flag.starts_with("--") => return Err(format!("{flag} is not a flag\n{USAGE}")),
            _ => plain.push(a.clone()),
        }
    }
    let [from, rate, to] = plain.try_into().map_err(|_| USAGE.to_string())?;
    let rate = rate.parse().ok().filter(|r| (8_000..=384_000).contains(r)).ok_or(format!("{rate} is not a sample rate"))?;
    Ok(Ask { from, to, rate, cents, backend })
}

/// The change at every hop: what each note is owed, two notes sung without
/// a gap blended over 30 ms to each side of the step.
fn deltas(a: &Analysis, cents: Option<f32>) -> Vec<f32> {
    let owed: Vec<f32> = a.notes.iter().map(|n| cents.unwrap_or((n.centre_c / 100.0).round() * 100.0 - n.centre_c)).collect();
    let half = 0.030 * f64::from(a.rate);
    let at = |t: f64| -> f32 {
        let k = a.notes.partition_point(|n| (n.end as f64) <= t).min(owed.len().saturating_sub(1));
        owed.get(k).copied().or(cents).unwrap_or(0.0)
    };
    (0..a.hops())
        .map(|h| {
            if !a.f0_cents[h].is_finite() {
                return 0.0;
            }
            if let Some(c) = cents {
                return c;
            }
            // A mean over the 60 ms around the hop, weighed by a raised
            // cosine, is the blend.
            let t = h as f64 * a.hop_frames();
            let (mut sum, mut weight) = (0.0, 0.0);
            for i in -12i32..=12 {
                let x = f64::from(i) / 12.0;
                let w = 0.5 + 0.5 * (std::f64::consts::PI * x).cos();
                sum += w * f64::from(at(t + x * half));
                weight += w;
            }
            (sum / weight) as f32
        })
        .collect()
}

/// A region over each stretch of voicing, a zero hop at either end.
fn plan(a: &Analysis, delta: &[f32]) -> Plan {
    let mut pitch = Vec::new();
    let mut h = 0;
    while h < delta.len() {
        if delta[h] == 0.0 {
            h += 1;
            continue;
        }
        let lo = h.saturating_sub(1);
        while h < delta.len() && delta[h] != 0.0 {
            h += 1;
        }
        let hi = h.min(delta.len() - 1);
        let end = if hi + 1 == delta.len() { a.frames } else { a.frame_of(hi) };
        pitch.push(PitchRegion { start: a.frame_of(lo), end, hop0: lo as u64, delta_c: Arc::from(&delta[lo..=hi]) });
    }
    Plan { pitch, anchors: Vec::new() }
}

fn db(x: &[f32]) -> f64 {
    let e = x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * e.max(1e-20).log10()
}

fn at(sorted: &[f64], share: f64) -> f64 {
    sorted.get(((sorted.len().max(1) - 1) as f64 * share).round() as usize).copied().unwrap_or(f64::NAN)
}

/// Listen to the render with numbers.
fn report(x: &[f32], y: &[f32], a: &Analysis, delta: &[f32], plan: &Plan) {
    let heard = analyse(y, 1, a.rate, &[], &Options::default());
    let (mut errors, mut lost, mut sung) = (Vec::new(), 0usize, 0usize);
    // A hop counts when it and the four to each side are sung: at the very
    // edge of a voicing two analyses may disagree about where it is.
    for h in 4..a.hops().saturating_sub(4) {
        if !(h - 4..=h + 4).all(|h| a.f0_cents[h].is_finite()) {
            continue;
        }
        sung += 1;
        if heard.f0_cents[h].is_finite() {
            errors.push(f64::from((heard.f0_cents[h] - a.f0_cents[h] - delta[h]).abs()));
        } else {
            lost += 1;
        }
    }
    errors.sort_by(f64::total_cmp);
    println!(
        "pitch: {:.2} cents off at the median, {:.1} at 95 %, {:.1} at 99 %; {:.1} % of {:.1} s of voice lost its pitch",
        at(&errors, 0.5),
        at(&errors, 0.95),
        at(&errors, 0.99),
        100.0 * lost as f64 / sung.max(1) as f64,
        sung as f64 * a.hop_s
    );

    // Level: 50 ms at a time, where there is something to hear.
    let step = a.rate as usize / 20;
    let loud = db(x);
    let mut by: Vec<f64> = x
        .chunks_exact(step)
        .zip(y.chunks_exact(step))
        .filter(|(x, y)| db(x) > loud - 25.0 && x != y)
        .map(|(x, y)| db(y) - db(x))
        .collect();
    by.sort_by(f64::total_cmp);
    println!("level: {:+.2} dB over all; 50 ms at a time {:+.1} to {:+.1} dB (5 to 95 %), {:+.1} at the median", db(y) - loud, at(&by, 0.05), at(&by, 0.95), at(&by, 0.5));

    // Steps: the largest second difference around each region's edge
    // against the largest the source has within 10 ms of it.
    let bend = |v: &[f32], n: usize| f64::from((v[n + 1] - 2.0 * v[n] + v[n - 1]).abs());
    let near = a.rate as usize / 100;
    let (mut worst, mut edges, mut over) = (0.0f64, 0, 0);
    for edge in plan.pitch.iter().flat_map(|r| [r.start as usize, r.end as usize]) {
        if edge < near + 1 || edge + near + 1 >= x.len() {
            continue;
        }
        let own = (edge - near..=edge + near).map(|n| bend(x, n)).fold(1e-6, f64::max);
        let made = (edge - near / 2..=edge + near / 2).map(|n| bend(y, n)).fold(0.0, f64::max);
        edges += 1;
        over += usize::from(made > 1.5 * own);
        worst = worst.max(made / own);
    }
    println!("edges: {edges}, the sharpest corner within 5 ms of one is {worst:.2} of the source's own within 10; {over} are over 1.5");
    let kept = x.iter().zip(y).filter(|(x, y)| x.to_bits() == y.to_bits()).count();
    println!("{:.1} % of the samples are the source's own bits", 100.0 * kept as f64 / x.len().max(1) as f64);
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ask = ask(&args)?;
    let bytes = std::fs::read(&ask.from).map_err(|e| format!("cannot read {}: {e}", ask.from))?;
    let x: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if bytes.starts_with(b"RIFF") {
        return Err(format!("{} is a WAVE file: this reads raw samples (see the top of the example)", ask.from));
    }
    let a = analyse(&x, 1, ask.rate, &[], &Options::default());
    let delta = deltas(&a, ask.cents);
    let plan = plan(&a, &delta);
    let t0 = Instant::now();
    let y = render(&x, 1, ask.rate, &a, &plan, ask.backend);
    let took = t0.elapsed().as_secs_f64();
    let changed = y.is_some();
    let y = y.unwrap_or_else(|| x.clone());
    println!(
        "{:.1} s at {} Hz, {} notes, {} regions, {:?}: rendered in {:.0} ms{}",
        a.duration_s(),
        ask.rate,
        a.notes.len(),
        plan.pitch.len(),
        ask.backend,
        1000.0 * took,
        if changed { "" } else { " (nothing to change: the output is the input)" }
    );
    report(&x, &y, &a, &delta, &plan);
    let out: Vec<u8> = y.iter().flat_map(|s| s.to_le_bytes()).collect();
    std::fs::write(&ask.to, out).map_err(|e| format!("cannot write {}: {e}", ask.to))
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(2);
    }
}
