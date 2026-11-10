//! **What Melody hears in a vocal**: the note list and a picture of the
//! pitch curve and the notes on a semitone grid.
//!
//! ```text
//! cargo run --release -p tangent-melody --example hear -- <take.f32> <rate> [out.svg]
//! ```
//!
//! The input is raw 32-bit float mono, little endian, at `<rate>` hertz.
//! Make one with ffmpeg (an excerpt: `-ss START -t LENGTH` before `-i`):
//!
//! ```text
//! ffmpeg -i take.wav -f f32le -ac 1 take.f32
//! ```
//!
//! or with afconvert, whose float WAVE file this example also reads (it
//! skips the header and takes the rate from it):
//!
//! ```text
//! afconvert -f WAVE -d LEF32 -c 1 take.wav take-mono.wav
//! ```
//!
//! It prints one line a note (where its vowel starts, how long it lasts,
//! the note's name, its centre in cents of MIDI, how far that is from the
//! nearest semitone, and its vibrato if it has one) and the time the
//! analysis took, and writes the picture to `out.svg` (default: the input's
//! name with `.svg`). Time runs across, a line a semitone up the side with
//! its name at the left; the pitch curve is drawn where the voice is
//! voiced (faint where the voicing is less than even odds), and each note
//! is a rounded bar at its centre, a thin lead-in marking its consonant.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use tangent_melody::analysis::{analyse, Analysis, Options};
use tangent_melody::shape;

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

fn note_name(midi: i32) -> String {
    format!("{}{}", NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1)
}

/// The samples of a raw f32le file, or of a float32 mono WAVE file (with
/// its rate).
fn read_take(path: &Path) -> Result<(Vec<f32>, Option<u32>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let floats = |b: &[u8]| b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect::<Vec<f32>>();
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let mut at = 12;
        let mut rate = None;
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let len = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
            let body = at + 8;
            if id == b"fmt " && len >= 16 && body + 16 <= bytes.len() {
                let format = u16::from_le_bytes([bytes[body], bytes[body + 1]]);
                let channels = u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]);
                let bits = u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]);
                // 3 is IEEE float; 0xFFFE is the extensible header.
                if !(format == 3 || format == 0xFFFE) || channels != 1 || bits != 32 {
                    return Err(format!("{}: a WAVE file must be 32-bit float mono (format {format}, {channels} channels, {bits} bits)", path.display()));
                }
                rate = Some(u32::from_le_bytes([bytes[body + 4], bytes[body + 5], bytes[body + 6], bytes[body + 7]]));
            }
            if id == b"data" {
                let end = (body + len).min(bytes.len());
                return Ok((floats(&bytes[body..end]), rate));
            }
            at = body + len + (len & 1);
        }
        return Err(format!("{}: a WAVE file with no data chunk", path.display()));
    }
    Ok((floats(&bytes), None))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: hear <take.f32> <rate> [out.svg]  (raw 32-bit float mono, little endian)");
        std::process::exit(2);
    }
    let input = PathBuf::from(&args[0]);
    let Ok(mut rate) = args[1].parse::<u32>() else {
        eprintln!("the rate must be a whole number of hertz, not {:?}", args[1]);
        std::process::exit(2);
    };
    let out = args.get(2).map_or_else(|| input.with_extension("svg"), PathBuf::from);
    let (mono, header_rate) = match read_take(&input) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if let Some(r) = header_rate {
        if r != rate {
            eprintln!("note: the WAVE header says {r} Hz, which is used instead of {rate}");
            rate = r;
        }
    }
    let t0 = std::time::Instant::now();
    let a = analyse(&mono, 1, rate, &[], &Options::default());
    let took = t0.elapsed().as_secs_f64();
    let secs = |f: u64| f as f64 / f64::from(rate);

    println!("{}: {:.2} s at {rate} Hz", input.display(), a.duration_s());
    println!("{:>8}  {:>7}  {:<4}  {:>8}  {:>7}  {:>9}  vibrato", "start s", "length", "note", "centre c", "offset", "consonant");
    for d in a.notes.iter() {
        let s = shape::decompose(&a, d.vowel, d.end);
        let midi = (d.centre_c / 100.0).round() as i32;
        let offset = d.centre_c - midi as f32 * 100.0;
        let consonant = if d.start < d.vowel { format!("{:.0} ms", 1000.0 * secs(d.vowel - d.start)) } else { String::new() };
        let vib = if s.vib.valid { format!("{:.1} Hz +-{:.0} c", s.vib.rate_hz, s.vib.extent_c) } else { String::new() };
        println!(
            "{:>8.3}  {:>7.3}  {:<4}  {:>8.1}  {:>+7.1}  {:>9}  {vib}",
            secs(d.vowel),
            secs(d.end - d.vowel),
            note_name(midi),
            d.centre_c,
            offset,
            consonant
        );
    }
    let voiced = a.f0_cents.iter().filter(|c| c.is_finite()).count();
    println!(
        "{} notes; {voiced} of {} hops voiced; analysed in {took:.3} s ({:.0}x real time)",
        a.notes.len(),
        a.hops(),
        a.duration_s() / took.max(1e-9)
    );
    let svg = draw(&a, &input, took);
    if let Err(e) = std::fs::write(&out, svg) {
        eprintln!("cannot write {}: {e}", out.display());
        std::process::exit(1);
    }
    println!("wrote {}", out.display());
}

/// **The picture**, as plain SVG text.
fn draw(a: &Analysis, input: &Path, took: f64) -> String {
    let dur = a.duration_s().max(0.01);
    let px_s = (12_000.0 / dur).clamp(30.0, 120.0);
    let row = 14.0f64;
    let (left, top, bottom) = (56.0f64, 34.0f64, 24.0f64);
    let cents: Vec<f32> = a.f0_cents.iter().copied().filter(|c| c.is_finite()).chain(a.notes.iter().map(|d| d.centre_c)).collect();
    let (lo, hi) = cents.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), &c| (l.min(c), h.max(c)));
    let (lo_st, hi_st) = if lo.is_finite() {
        let lo_st = (lo / 100.0).floor() as i32 - 2;
        let hi_st = ((hi / 100.0).ceil() as i32 + 2).min(lo_st + 72);
        (lo_st, hi_st)
    } else {
        (57, 69)
    };
    let width = left + dur * px_s + 16.0;
    let height = top + f64::from(hi_st - lo_st) * row + bottom;
    let x = |s: f64| left + s * px_s;
    let y = |c: f64| top + (f64::from(hi_st) - c / 100.0) * row;
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.0}" height="{height:.0}" viewBox="0 0 {width:.0} {height:.0}" font-family="Helvetica, Arial, sans-serif">"#
    );
    let _ = writeln!(s, r##"<rect width="100%" height="100%" fill="#fbfaf7"/>"##);
    let name = input.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let _ = writeln!(
        s,
        r##"<text x="{left}" y="20" font-size="13" fill="#333">{} : {:.2} s at {} Hz, {} notes, analysed in {:.3} s</text>"##,
        xml(&name),
        dur,
        a.rate,
        a.notes.len(),
        took
    );
    // The semitone grid, its names at the left.
    for st in lo_st..=hi_st {
        let yy = y(f64::from(st) * 100.0);
        let c_line = st.rem_euclid(12) == 0;
        let stroke = if c_line { "#b9b4aa" } else { "#e6e2da" };
        let _ = writeln!(s, r#"<line x1="{left}" y1="{yy:.1}" x2="{:.1}" y2="{yy:.1}" stroke="{stroke}" stroke-width="1"/>"#, width - 16.0);
        let weight = if c_line { "bold" } else { "normal" };
        let _ = writeln!(
            s,
            r##"<text x="{:.1}" y="{:.1}" font-size="9" text-anchor="end" font-weight="{weight}" fill="#666">{}</text>"##,
            left - 6.0,
            yy + 3.0,
            note_name(st)
        );
    }
    // Seconds.
    let step = if dur > 120.0 { 10.0 } else if dur > 30.0 { 5.0 } else { 1.0 };
    let mut t = 0.0;
    while t <= dur {
        let xx = x(t);
        let _ = writeln!(s, r##"<line x1="{xx:.1}" y1="{top}" x2="{xx:.1}" y2="{:.1}" stroke="#ece8e0" stroke-width="1"/>"##, height - bottom);
        let _ = writeln!(s, r##"<text x="{xx:.1}" y="{:.1}" font-size="9" text-anchor="middle" fill="#888">{t:.0} s</text>"##, height - 8.0);
        t += step;
    }
    // The notes: a thin lead-in for the consonant, a bar from the vowel.
    for d in a.notes.iter() {
        let (s0, v0, e0) = (d.start as f64 / f64::from(a.rate), d.vowel as f64 / f64::from(a.rate), d.end as f64 / f64::from(a.rate));
        let yy = y(f64::from(d.centre_c));
        if d.start < d.vowel {
            let _ = writeln!(s, r##"<line x1="{:.1}" y1="{yy:.1}" x2="{:.1}" y2="{yy:.1}" stroke="#d08c3c" stroke-width="2" opacity="0.6"/>"##, x(s0), x(v0));
        }
        let _ = writeln!(
            s,
            r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="#e8a24f" fill-opacity="0.45" stroke="#c07a2a" stroke-width="1"/>"##,
            x(v0),
            yy - 0.4 * row,
            ((e0 - v0) * px_s).max(1.0),
            0.8 * row
        );
    }
    // The pitch curve, one polyline per voiced run, faint where the hop is
    // voiced with less than even odds (the HMM carries the voicing through
    // short weak stretches, and a pitch there is a guess).
    let mut run: Vec<(f64, f64)> = Vec::new();
    let flush = |run: &mut Vec<(f64, f64)>, weak: bool, s: &mut String| {
        let opacity = if weak { 0.3 } else { 1.0 };
        if run.len() >= 2 {
            let pts: Vec<String> = run.iter().map(|(px, py)| format!("{px:.1},{py:.1}")).collect();
            let _ = writeln!(s, r##"<polyline points="{}" fill="none" stroke="#2c5aa0" stroke-width="1.3" stroke-opacity="{opacity}"/>"##, pts.join(" "));
        } else if let Some((px, py)) = run.first() {
            let _ = writeln!(s, r##"<circle cx="{px:.1}" cy="{py:.1}" r="1" fill="#2c5aa0" fill-opacity="{opacity}"/>"##);
        }
        run.clear();
    };
    let mut weak_run = false;
    for (h, &c) in a.f0_cents.iter().enumerate() {
        if !c.is_finite() {
            flush(&mut run, weak_run, &mut s);
            continue;
        }
        let weak = a.voiced.get(h).is_some_and(|&v| v < 128);
        let p = (x(h as f64 * a.hop_s), y(f64::from(c)));
        if weak != weak_run && !run.is_empty() {
            // Change of class: the joining segment belongs to both.
            let last = run[run.len() - 1];
            flush(&mut run, weak_run, &mut s);
            run.push(last);
        }
        weak_run = weak;
        run.push(p);
    }
    flush(&mut run, weak_run, &mut s);
    s.push_str("</svg>\n");
    s
}

fn xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
