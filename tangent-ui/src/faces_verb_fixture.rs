//! What the host pushes for Tangent Verb, worked out again for tests.
//!
//! The panel draws a picture it is handed (`units::verb::picture`), and this
//! crate cannot see the kernel that makes it. A test that made up a tail of
//! its own would be looking at a panel nobody has, so the picture's
//! arithmetic is written out a second time here, for tests alone. It is held
//! to the kernel's by `units/verb_face.rs` in the engine's crate, which reads
//! this very file: a kernel that draws its tail another way turns that test
//! red, and these pictures with it.
//!
//! Nothing in here may name either crate, because both compile it.

/// Symbol, name and rest of every dial, in the order of the ids.
pub const TABLE: [(&str, &str, f32); 16] = [
    ("kind", "Category", 0.0),
    ("time", "Time", 0.5),
    ("size", "Size", 0.5),
    ("predelay", "Pre-Delay", 0.2),
    ("tone", "Tone", 0.5),
    ("bass", "Bass", 0.5),
    ("low_cut", "Low Cut", 0.4),
    ("distance", "Distance", 0.4),
    ("echo", "Echo", 0.5),
    ("chirp", "Chirp", 0.5),
    ("shape", "Shape", 0.5),
    ("edge", "Edge", 0.4),
    ("drive", "Drive", 0.0),
    ("motion", "Motion", 0.0),
    ("width", "Width", 0.8),
    ("mix", "Mix", 0.25),
];

const TIME_NOON: [f64; 7] = [0.7, 2.0, 5.0, 2.0, 2.0, 0.25, 0.5];
const SIZE_NOON: [f64; 7] = [7.0, 40.0, 25.0, 2.0, 35.0, 10.0, 15.0];
const TONE_NOON: [f64; 7] = [7_000.0, 6_000.0, 3_500.0, 8_000.0, 2_600.0, 6_500.0, 5_000.0];
const BOTTOM: [f64; 7] = [1.0, 1.12, 0.92, 1.25, 1.0, 1.0, 1.0];
const SPAN: [f64; 7] = [3.0, 8.5, 21.0, 8.5, 8.5, 1.7, 2.7];

/// The first bounces of the left of a room, a hall and a dome at SIZE's noon:
/// milliseconds and gain, as `docs/design/verb.md` lists them.
const WALLS: [&[(f64, f64)]; 3] = [
    &[
        (3.05, 0.587),
        (4.53, 0.520),
        (7.46, 0.421),
        (11.15, 0.334),
        (8.89, 0.309),
        (12.92, 0.302),
        (10.19, 0.293),
        (14.41, 0.285),
        (12.38, 0.254),
        (15.21, 0.226),
        (16.70, 0.215),
        (17.77, 0.202),
    ],
    &[
        (15.43, 0.617),
        (17.13, 0.492),
        (33.93, 0.478),
        (46.33, 0.416),
        (36.91, 0.381),
        (48.31, 0.337),
        (54.29, 0.312),
        (57.97, 0.302),
        (65.46, 0.287),
        (67.75, 0.278),
        (92.46, 0.278),
        (69.46, 0.277),
    ],
    &[
        (33.76, 0.375),
        (41.92, 0.334),
        (47.65, 0.315),
        (63.89, 0.259),
        (82.56, 0.173),
        (87.84, 0.169),
        (107.10, 0.142),
        (140.31, 0.139),
    ],
];

/// SIZE as it reads: metres, and in the Spring milliseconds.
pub fn size(kind: usize, v: f32) -> f64 {
    SIZE_NOON[kind] * 8f64.powf(f64::from(v) - 0.5)
}

/// TONE, Hz.
pub fn tone(kind: usize, v: f32) -> f64 {
    let (noon, v) = (TONE_NOON[kind], 2.0 * f64::from(v) - 1.0);
    noon * if v < 0.0 { 4.0 } else { (20_000.0 / noon).min(4.0) }.powf(v)
}

/// SHAPE, dB.
pub fn shape(kind: usize, v: f32) -> f64 {
    if kind == 5 { 48.0 * (f64::from(v) - 0.5) } else { 6.0 + 48.0 * f64::from(v) }
}

/// What MIX leaves of the dry sound and gives of the wet.
pub fn mix(v: f32) -> (f64, f64) {
    let g = |x: f64| (2.0 * x).min(1.0).powi(2);
    (g(1.0 - f64::from(v)), g(f64::from(v)))
}

/// The shortest and the longest line of a tank at SIZE's noon, seconds.
const LINES: [(f64, f64); 4] = [(0.0464, 0.1168), (0.0840, 0.2040), (0.0880, 0.2390), (0.0700, 0.1900)];

/// How many samples at 9.6 kHz a pitch waits in the allpasses of one trip down
/// a spring.
fn wire(chirp: f64, hz: f64) -> f64 {
    let past = (2.0 * chirp - 1.0).max(0.0);
    let far = 0.92 * chirp.min(0.5) + 0.12 * past;
    // The poles of one of the second order, one after the other.
    let w = std::f64::consts::TAU * hz / 9_600.0;
    let turn = std::f64::consts::PI * (1.0 - 0.215 * past.sqrt());
    let one = |r: f64, at: f64| (1.0 - r * r) / (1.0 - 2.0 * r * (w - at).cos() + r * r);
    let first = far * (0.215 * std::f64::consts::PI * past.sqrt()).cos();
    8.0 * (8.0 * (one(far, turn) + one(far, -turn)) + one(-first, 0.0) + 1.0)
}

/// How long 4 kHz last where the middle lasts `time`.
fn top_lasts(kind: usize, v: &[f32; 16], time: f64) -> f64 {
    let (rate, half, mid, at_half, top);
    if kind == 4 {
        (rate, half) = (9_600.0, tone(4, v[4]).min(0.44 * 9_600.0));
        let chirp = f64::from(v[9]);
        let plain = (0.001 * size(4, v[2]) * rate - wire(chirp, 0.0)).max(1.0);
        let pass = |hz: f64| 2.0 * (plain + wire(chirp, hz)) / rate;
        (mid, at_half, top) = (pass(700.0), pass(half), pass(4_000.0));
    } else {
        (rate, half) = (48_000.0, tone(kind, v[4]));
        mid = (LINES[kind].0 * LINES[kind].1).sqrt() * 8f64.powf(0.45 * (f64::from(v[2]) - 0.5));
        (at_half, top) = (mid, mid);
    }
    let cos = |hz: f64| (std::f64::consts::TAU * hz / rate).cos();
    // The pole that takes twice the middle's loss at the pitch TONE names.
    let g2 = 10f64.powf(-6.0 * (2.0 * at_half - mid) / time);
    let b = 1.0 - g2 * cos(half);
    let q = ((b - (b * b - (1.0 - g2).powi(2)).max(0.0).sqrt()) / (1.0 - g2)).clamp(0.0, 0.9995);
    let leaves = |hz: f64| 1.0 - 2.0 * q * cos(hz) + q * q;
    60.0 * top / (60.0 * mid / time + 10.0 * (leaves(4_000.0) / leaves(700.0)).log10())
}

/// The picture for these sixteen positions: the span, the two levels, how long
/// after PRE-DELAY the first of it is heard, three lines of 96 columns and the
/// strokes. See the kernel's own.
pub fn picture(v: &[f32; 16]) -> Vec<f32> {
    let d = |i: usize| f64::from(v[i]);
    let kind = (d(0) * 6.0).round() as usize;
    let db = |g: f64| 20.0 * g.max(1.0e-6).log10();
    let (dry, wet) = mix(v[15]);
    let (dry, wet) = (db(dry).max(-60.0), db(wet).max(-60.0));
    let time = TIME_NOON[kind] * 16f64.powf(d(1) - 0.5);
    let pre = 0.2 * d(3) * d(3);
    let edge = 0.002 * 250f64.powf(d(11));
    let near = d(7);
    let top = wet - 4.0;
    let dull = (4_000.0 / tone(kind, v[4])).powi(2);
    let cut = if d(6) > 0.0 { 10.0 * (1.0 + (20.0 * 40f64.powf(d(6)) / 125.0).powi(4)).log10() } else { 0.0 };
    let lines = if kind >= 5 {
        [(time, 0.0), (time, 10.0 * (1.0 + dull).log10()), (time, cut - 12.0 * (d(5) - 0.5))]
    } else {
        let bottom = BOTTOM[kind] * 4f64.powf(d(5) - 0.5);
        [(time, 0.0), (top_lasts(kind, v, time), 0.0), (time * (0.35 + 0.65 * bottom), cut)]
    };
    let far = 8f64.powf(d(2) - 0.5);
    let first = match kind {
        0..=2 => 0.001 * far * WALLS[kind].iter().fold(f64::MAX, |m, w| m.min(w.0)),
        4 => 0.001 * size(4, v[2]),
        _ => 0.0,
    };
    let level = |t: f64, lower: f64, s: f64| -> f64 {
        let line = match kind {
            2 => {
                let power = |db: f64| 10f64.powf(db / 10.0);
                let both = |a: f64, b: f64| 10.0 * (power(a) + power(b)).max(1.0e-30).log10();
                let behind = -10.0 * (1.0 - near);
                let falls = 60.0 + behind - both(0.0, behind);
                both(-100.0 * s / t, behind - falls * s / t)
            }
            5 | 6 => {
                let shut = (s - t) / edge;
                if shut >= 1.0 {
                    return -120.0;
                }
                let shape = shape(kind, v[10]);
                let far = if shape > 0.0 { s.min(t) } else { s } / t;
                let lean = shape * (far - if kind == 5 { 0.5 } else { 1.0 });
                lean + 2.0 * db((std::f64::consts::FRAC_PI_2 * shut.max(0.0)).cos())
            }
            _ => -60.0 * s / t,
        };
        (top + line - lower).max(-120.0)
    };
    let mut out = vec![SPAN[kind] as f32, wet as f32, dry as f32, first as f32];
    for (t, lower) in lines {
        for i in 0..96 {
            let s = SPAN[kind] * ((f64::from(i) + 0.5) / 96.0).powi(2) - pre;
            out.push(if s < first { -60.0 } else { level(t, lower, s) as f32 });
        }
    }
    let mut stroke = |foot: f64, level: f64, head: f64| {
        out.extend([(pre + foot) as f32, level.max(-120.0) as f32, (pre + head) as f32]);
    };
    match kind {
        0..=2 => {
            let loudest = WALLS[kind].iter().fold(0.0, |m: f64, w| m.max(w.1));
            let near = 10.0 * ((1.0 - near).powf(1.3) + 0.03).log10();
            for &(ms, gain) in WALLS[kind] {
                stroke(ms * 0.001 * far, top + db(gain / loudest) + near, ms * 0.001 * far);
            }
            if kind == 2 {
                let round = std::f64::consts::PI * 25.0 * far / 343.0;
                for (n, fall) in [(1.0, 1.0), (2.0, 0.5), (3.0, 0.22)] {
                    let level = top + 2.0 * db(d(8)) + db(fall * 10f64.powf(-3.0 * round * n / time + 0.14));
                    stroke(round * n, level, round * n);
                }
            }
        }
        3 => stroke(0.040 * d(9), top, 0.0),
        4 => {
            let trip = 0.001 * size(4, v[2]);
            let late = (wire(d(9), 3_000.0) - wire(d(9), 0.0)).max(0.0) / 9_600.0;
            for n in 0..6 {
                let n = f64::from(2 * n + 1);
                stroke(trip * n, top - 60.0 * trip * n / time + 3.0, (trip + late) * n);
            }
        }
        _ => {}
    }
    out
}
