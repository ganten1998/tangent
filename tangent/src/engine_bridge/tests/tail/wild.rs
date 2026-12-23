//! **Desks out of a seed**: tracks, racks, clips, notes, curves, sends, routes,
//! keys, a folder and a bus, whatever the dice say. What a person thinks of
//! trying is tried by name elsewhere; this is for what nobody thought of.

use super::*;
use crate::builtin_fx::{
    AMP_PATH, ANALOG_PATH, BITCRUSH_PATH, CHORUS_PATH, DENOISE_PATH, DRIVE_PATH, ECHO_PATH, IMAGER_PATH, IR_PATH,
    PHASER_PATH, TAPE_PATH, TREM_PATH, WAH_PATH,
};
use tangent_ui::desk_id::Rack;
use tangent_ui::dialogs::{BUILTIN_PATH, DRUMPAD_PATH, KEYS_PATH};

/// Numbers out of a seed.
pub(super) struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
    pub fn to(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn yes(&mut self, p: f64) -> bool {
        self.to(0.0, 1.0) < p
    }
    pub fn of<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// What the dice may use.
#[derive(Clone, Copy)]
pub(super) struct Ask {
    /// Units that turn by themselves, whatever plays: a wet plate, a chorus.
    pub turning: bool,
    /// Units that hiss for ever.
    pub hiss: bool,
    /// Only instruments that play a note the same way twice.
    pub steady: bool,
}

/// A desk, its song and its files.
pub(super) struct Wild {
    pub settings: Settings,
    pub doc: Arrangement,
    pub live: Vec<(usize, usize, &'static str, Vec<u8>)>,
    pub kits: Vec<(usize, Vec<(usize, &'static str)>)>,
    pub more: Vec<(SeatBay, &'static str, Vec<u8>)>,
    pub media: Vec<(String, Vec<f32>)>,
    /// The rows that may be frozen, and have something in a rack.
    pub racked: Vec<usize>,
    /// A part of the song, with music after it.
    pub span: (f64, f64),
}

/// A unit and its state, some of its dials turned.
fn unit(d: &mut Dice, ask: Ask, dir: &Path, tag: &str) -> (&'static str, Vec<u8>) {
    let still = [TRIM_PATH, EQ_PATH, IMAGER_PATH, COMP_PATH, DRIVE_PATH, EQ_PATH, IR_PATH, IR_PATH, IR_PATH, IMAGER_PATH];
    let turning = [PLATE_PATH, CHORUS_PATH, TREM_PATH, PHASER_PATH, WAH_PATH, DENOISE_PATH, BITCRUSH_PATH];
    let hiss = [TAPE_PATH, ECHO_PATH];
    let path = if ask.hiss && d.yes(0.1) {
        d.of(&hiss)
    } else if ask.turning && d.yes(0.4) {
        d.of(&turning)
    } else {
        d.of(&still)
    };
    let spec = crate::builtin_fx::spec_for(path).expect("a unit");
    let mut dials = spec.defaults();
    for v in &mut dials {
        if d.yes(0.3) {
            *v = d.to(0.0, 1.0) as f32;
        }
    }
    let mut extra = Vec::new();
    if path == IR_PATH {
        dials = spec.defaults();
        let file = dir.join(format!("ir-{tag}.wav"));
        let s = d.to(0.3, 1.6);
        wav(&file, &hall(s, s * d.to(0.5, 1.5)));
        extra.push(("ir_path".to_owned(), file.to_string_lossy().into_owned()));
    }
    (path, crate::builtin_fx::state_text(spec, &dials, &extra).into_bytes())
}

/// A desk out of `seed`, its impulses written into `dir`.
pub(super) fn wild(seed: u64, ask: Ask, dir: &Path) -> Wild {
    std::fs::create_dir_all(dir).expect("a folder");
    let mut d = Dice(seed);
    let d = &mut d;
    let n = 4 + d.below(4);
    let mut s = blank();
    let mut doc = Arrangement::default();
    let folder = d.yes(0.4).then(|| d.below(n - 3));
    let bus = d.yes(0.4).then_some(n - 1);
    let bpm = d.to(70.0, 180.0);
    let bar_s = 240.0 / bpm;
    doc.tempo = tangent_ui::tempo::TempoMap::constant(bpm);
    let speed = if d.yes(0.3) { d.of(&[0.8, 1.15, 0.5, 1.03]) } else { 1.0 };
    if speed != 1.0 {
        let mut v = tangent_ui::varispeed::Varispeed::with_range(50, 200);
        v.set_percent((speed * 100.0) as f32);
        s.varispeed = v;
    }
    if d.yes(0.3) {
        let point = |at_beat, bpm, ramp| tangent_ui::tempo::TempoPoint { at_beat, bpm, ramp };
        let (a, b) = (d.to(70.0, 180.0), d.to(70.0, 180.0));
        doc.tempo = tangent_ui::tempo::TempoMap::sanitised(vec![point(0.0, bpm, false), point(d.to(1.0, 4.0), a, true), point(d.to(5.0, 9.0), b, false)]);
    }
    let mut w = Wild {
        settings: s,
        doc,
        live: vec![],
        kits: vec![],
        more: vec![],
        media: vec![],
        racked: vec![],
        span: (0.0, 0.0),
    };
    let mut played = Vec::new();
    for r in 0..n {
        let midi_row = Some(r) != folder && Some(r) != bus && d.yes(0.5);
        let k = if Some(r) == bus {
            ChannelKind::Bus
        } else if midi_row {
            ChannelKind::Midi
        } else {
            ChannelKind::Audio
        };
        kind(&mut w.settings, &[r], k);
        w.settings.rows[r].name = format!("T{r}");
        w.settings.rows[r].gain = d.to(0.3, 1.0);
        w.settings.rows[r].pan = d.to(-1.0, 1.0);
        w.settings.rows[r].phase = d.yes(0.15);
        w.settings.rows[r].mute = d.yes(0.1);
        w.settings.rows[r].solo = d.yes(0.08);
        if Some(r) == folder {
            w.settings.rows[r].folder = true;
        }
        if folder.is_some_and(|f| r == f + 1 || r == f + 2) && Some(r) != bus {
            w.settings.rows[r].in_folder = true;
        }
        let mut first = 0;
        let mut voices = Vec::new();
        if midi_row {
            let count = if d.yes(0.15) { 2 } else { 1 };
            for _ in 0..count {
                let voice = if ask.steady {
                    d.of(&[DRUMPAD_PATH, SAMPLER_PATH])
                } else {
                    d.of(&[KEYS_PATH, BUILTIN_PATH, DRUMPAD_PATH, SAMPLER_PATH, if ask.turning { ANALOG_PATH } else { KEYS_PATH }])
                };
                if voices.contains(&voice) {
                    continue;
                }
                bay(&mut w.settings, r, first, voice);
                if voice == SAMPLER_PATH || voice == ANALOG_PATH {
                    let spec = crate::builtin_fx::spec_for(voice).expect("a voice");
                    let mut dials = spec.defaults();
                    if voice == ANALOG_PATH && d.yes(0.5) {
                        for symbol in ["a_release", "f_release"] {
                            dials[spec.params.iter().position(|p| p.symbol == symbol).expect("a dial")] = d.to(0.2, 0.7) as f32;
                        }
                    }
                    let extra = if voice == SAMPLER_PATH {
                        vec![("sample_path".to_owned(), "media/tone.wav".to_owned())]
                    } else {
                        vec![]
                    };
                    w.live.push((r, first, voice, crate::builtin_fx::state_text(spec, &dials, &extra).into_bytes()));
                }
                voices.push(voice);
                first += 1;
            }
            w.settings.rows[r].dx7.patch = d.below(30);
            w.settings.rows[r].keys.patch = d.below(10);
            if voices.contains(&DRUMPAD_PATH) {
                w.kits.push((r, vec![(36, "kick.wav"), (38, "snare.wav"), (42, "n3.wav")]));
                if d.yes(0.5) {
                    let (path, state) = unit(d, ask, dir, &format!("{r}-pad"));
                    let sb = SeatBay::new(row(&w.settings, r), Rack::Pad(d.of(&[36, 38, 42])), 0);
                    w.settings.plugins.insert(sb, path.to_owned());
                    w.more.push((sb, path, state));
                }
            }
        }
        for slot in first..INSERTS {
            if d.yes(0.35) {
                let (path, state) = unit(d, ask, dir, &format!("{r}-{slot}"));
                bay(&mut w.settings, r, slot, path);
                w.live.push((r, slot, path, state));
                if d.yes(0.1) {
                    let sb = legacy_sb(&w.settings, r, slot);
                    w.settings.bypass.insert(sb);
                }
            }
        }
        if d.yes(0.25) {
            let slot = d.below(INSERTS) as u8;
            let (path, state) = unit(d, ask, dir, &format!("{r}-x"));
            let sb = SeatBay::new(row(&w.settings, r), Rack::Chain(1), slot);
            w.settings.plugins.insert(sb, path.to_owned());
            w.more.push((sb, path, state));
        }
        if !midi_row && Some(r) != bus && Some(r) != folder && d.yes(0.2) {
            let sb = SeatBay::new(row(&w.settings, r), Rack::Chain(1), 1);
            if let std::collections::btree_map::Entry::Vacant(e) = w.settings.plugins.entry(sb) {
                e.insert(AMP_PATH.to_owned());
                w.more.push((sb, AMP_PATH, dialled(AMP_PATH, &[])));
                for pedal in 0..3u8 {
                    if d.yes(0.5) {
                        let (path, state) = unit(d, ask, dir, &format!("{r}-p{pedal}"));
                        let sb = SeatBay::new(row(&w.settings, r), Rack::Pedal(pedal), 0);
                        w.settings.plugins.insert(sb, path.to_owned());
                        w.more.push((sb, path, state));
                    }
                }
            }
        }
        if Some(r) == bus {
            continue;
        }
        if midi_row {
            for _ in 0..1 + d.below(3) {
                let keys = if voices.contains(&DRUMPAD_PATH) { vec![36u8, 38, 42] } else { vec![40, 47, 52, 55, 60, 64, 71] };
                let len_s = d.to(0.4, 3.0);
                let notes: Vec<ArrNote> = (0..1 + d.below(7))
                    .map(|_| ArrNote { at_s: d.to(0.0, len_s), dur_s: d.to(0.03, 2.0), key: d.of(&keys), vel: 40 + d.below(80) as u8, muted: d.yes(0.05) })
                    .collect();
                let mut notes = notes;
                notes.sort_by(|a, b| a.at_s.total_cmp(&b.at_s));
                let mut pedal = Vec::new();
                if d.yes(0.3) {
                    pedal.push(tangent_ui::arrangement::ArrPedal { at_s: d.to(0.0, 0.5 * len_s), cc: 64, value: 127 });
                    if d.yes(0.6) {
                        pedal.push(tangent_ui::arrangement::ArrPedal { at_s: d.to(0.5 * len_s, len_s), cc: 64, value: 0 });
                    }
                }
                let mut bend = Vec::new();
                if d.yes(0.3) {
                    bend.push(tangent_ui::arrangement::ArrBend { at_s: d.to(0.0, 0.5 * len_s), value: d.to(-8000.0, 8000.0) as i16 });
                }
                let loop_s = if d.yes(0.3) { len_s * d.to(0.3, 0.9) } else { 0.0 };
                w.doc.add_clip(ArrClip { start_s: d.to(0.0, 3.0), len_s, loop_s, notes, pedal, bend, ..midi(r, &[]) });
            }
            played.push(r);
        } else if Some(r) != folder || d.yes(0.3) {
            for _ in 0..1 + d.below(4) {
                let file = d.of(&["n0.wav", "n1.wav", "n2.wav", "n3.wav", "n4.wav", "tone.wav"]);
                let offset_s = if d.yes(0.3) { d.to(0.0, 0.4) } else { 0.0 };
                let stretch = if d.yes(0.25) { d.to(0.7, 1.4) } else { 1.0 };
                let warp = if d.yes(0.15) { vec![(0, 0), (12_000, 13_000), (30_000, 29_000), (48_000, 48_000)] } else { vec![] };
                let len_s = d.to(0.1, 1.0 - offset_s);
                let loop_s = if d.yes(0.2) { len_s * d.to(0.2, 0.9) } else { 0.0 };
                let clip = ArrClip {
                    len_s,
                    loop_s,
                    stretch,
                    stretch_mode: d.of(&["", "tape", "rhythmic", "tonal"]).to_owned(),
                    warp_rate: if warp.is_empty() { 0 } else { RATE },
                    warp,
                    offset_s,
                    gain: d.to(0.3, 1.0),
                    fade_in_s: if d.yes(0.2) { d.to(0.0, 0.05) } else { 0.0 },
                    fade_out_s: if d.yes(0.2) { d.to(0.0, 0.05) } else { 0.0 },
                    ..audio(r, file, d.to(0.0, 4.0))
                };
                w.doc.add_clip(clip);
            }
        }
        if Some(r) == folder {
            continue;
        }
        let node = row(&w.settings, r);
        if w.settings.plugins.keys().any(|sb| sb.seat.node == node) {
            w.racked.push(r);
        }
    }
    // The return and the master.
    if d.yes(0.4) {
        w.settings.reverb_mix = d.to(0.2, 0.8);
    }
    if d.yes(0.3) {
        let (path, state) = unit(d, ask, dir, "fx");
        bay(&mut w.settings, 34, 0, path);
        w.live.push((34, 0, path, state));
    }
    if d.yes(0.3) {
        let (path, state) = unit(d, ask, dir, "master");
        bay(&mut w.settings, 35, 0, path);
        w.live.push((35, 0, path, state));
    }
    // Sends, routes and keys.
    let rows: Vec<usize> = (0..n).filter(|r| Some(*r) != folder && Some(*r) != bus).collect();
    for &r in &rows {
        if d.yes(0.35) {
            let pre = d.yes(0.4);
            let level = d.to(0.2, 1.0);
            w.settings.rows[r].sends.push(tangent_ui::desk_model::Send { to: Node::Fx, level, pre });
        }
        if let Some(b) = bus.filter(|_| d.yes(0.5)) {
            let to = row(&w.settings, b);
            let (pre, level) = (d.yes(0.4), d.to(0.2, 1.0));
            w.settings.rows[r].sends.push(tangent_ui::desk_model::Send { to, level, pre });
        }
    }
    if d.yes(0.3) {
        let from = d.of(&rows);
        let to = rows.iter().copied().filter(|r| *r > from).max();
        if let Some(to) = to {
            w.settings.routes.add(Route::new(row(&w.settings, from), Target::Node(row(&w.settings, to))));
        }
    }
    let comps: Vec<(usize, usize)> = w.live.iter().filter(|(seat, _, p, _)| *p == COMP_PATH && *seat < n).map(|(r, b, ..)| (*r, *b)).collect();
    for (r, b) in comps {
        if d.yes(0.7) {
            let from = d.of(&rows);
            if from != r {
                let seat = legacy_sb(&w.settings, r, b);
                w.settings.insert_keys.set(seat, Some(row(&w.settings, from)));
            }
        }
    }
    // Curves.
    let mut curves = Vec::new();
    for _ in 0..d.below(5) {
        let r = d.below(n);
        let mut at = 0.0;
        let units: Vec<(usize, &'static str)> =
            w.live.iter().filter(|(s, _, p, _)| *s == r && *p != SAMPLER_PATH && *p != ANALOG_PATH).map(|(_, b, p, _)| (*b, *p)).collect();
        let which = d.below(6);
        let param = match which {
            0 => AutoParam::Gain,
            1 => AutoParam::Pan,
            2 => AutoParam::Send,
            3 => AutoParam::Mute,
            _ if !units.is_empty() => {
                let (b, p) = d.of(&units);
                let spec = crate::builtin_fx::spec_for(p).expect("a unit");
                if spec.params.is_empty() {
                    AutoParam::Gain
                } else {
                    AutoParam::Plugin { bay: b as u8, id: spec.params[d.below(spec.params.len())].id }
                }
            }
            _ => AutoParam::Gain,
        };
        let hold = param == AutoParam::Mute;
        let points: Vec<(f64, f64, Shape)> = (0..2 + d.below(5))
            .map(|_| {
                at += d.to(0.05, 1.2);
                let v = if hold { f64::from(u8::from(d.yes(0.4))) } else { d.to(0.0, 1.0) };
                (at, v, if hold || d.yes(0.2) { Shape::Hold } else { Shape::Linear })
            })
            .collect();
        if curves.iter().all(|c: &Curve| c.lane != r.into() || c.param != param) {
            curves.push(curve(r, param, &points));
        }
    }
    w.doc.automation = Automation::from_curves(curves);
    // The span: bars of the tempo, or anything.
    w.span = if d.yes(0.4) {
        let k = d.below((3.0 / bar_s) as usize + 1) as f64;
        (k * bar_s, (k + 1.0) * bar_s)
    } else {
        let from = if d.yes(0.2) { 0.0 } else { d.to(0.0, 2.8) };
        (from, from + d.to(0.1, 2.5))
    };
    // Something after it, on a row that is there.
    let far = w.span.1.max(4.0) + 0.5;
    let on = d.of(&rows);
    if played.contains(&on) {
        w.doc.add_clip(ArrClip { start_s: far, ..midi(on, &[(0.1, 38)]) });
    } else {
        w.doc.add_clip(audio(on, "n4.wav", far));
    }
    w
}

/// What an export of `span` of it is asked for.
pub(super) fn asked(d: &mut Dice, span: (f64, f64), app: &TangentApp) -> ProjectExportSpec {
    let stems = d.yes(0.7);
    let some = d.yes(0.3);
    let only: Option<Vec<_>> = some.then(|| (0..8).filter(|_| d.yes(0.5)).filter_map(|r| app.track_at(r)).collect());
    ProjectExportSpec {
        span: Some(span),
        stems,
        master: !stems || d.yes(0.85),
        stems_dry: d.yes(0.4),
        mono: d.yes(0.2),
        tracks: only.filter(|o| !o.is_empty()),
        depth: if d.yes(0.2) { ExportDepth::Pcm24 } else { ExportDepth::Float32 },
        ..float(d.of(&[48_000, 48_000, 44_100, 96_000]))
    }
}
