//! **What a pass has to know about the desk to find its end** ([`crate::tail`]
//! is the rule): the longest gap anything on it can leave, and where the song
//! itself comes to rest.
//!
//! Read once, at the press, on the main thread: a hosted plugin is asked for
//! its tail there and nowhere else.

use crate::builtin_fx as fx;
use crate::engine_bridge::Bridge;
use crate::instrument::{Engine, RackOwner};
use crate::tail::{hold_s, Hop, TailWatch};
use tangent_ui::app::TangentApp;
use tangent_ui::desk_id::Node;
use tangent_ui::routing::Target;

/// How much a unit's own modulation can stretch the time on its dial: the
/// echo's wow and flutter are under half a percent, and this is twice that.
const WANDER: f64 = 1.01;

/// What a box on a hardware loop is given: Tangent cannot see its dials.
const OUTBOARD_GAP_S: f64 = 3.0;

/// **The longest silence one of Tangent's own units can hold back**, in
/// seconds: the longest its dial goes, not where it stands, because the dial
/// may be automated. 0 for a unit that delays nothing past its own latency,
/// which the desk's compensation counts. `desk` is the rate the desk is heard
/// at ([`Engine::desk_rate`]), which an impulse's samples go by at.
pub fn unit_gap_s(unit: &fx::BuiltinBay, desk: u32) -> f64 {
    match unit.spec.path {
        fx::ECHO_PATH => f64::from(crate::units::echo::ECHO_TIME_S.1) * WANDER,
        // The pre-delay, and the first pass through the tank.
        fx::PLATE_PATH => plate_gap_s(),
        // The longest reverse, which begins under anything a file can hold.
        fx::VERB_PATH => crate::units::verb::SEND_MAX_S,
        // An impulse can hold any silence it was recorded with, so its whole
        // length is what it is given.
        fx::IR_PATH => unit
            .extra
            .iter()
            .find(|(symbol, _)| symbol == "ir_path")
            .and_then(|(_, path)| crate::wavread::read(std::path::Path::new(path)).ok())
            .map_or(0.0, |wav| {
                wav.channels.iter().map(Vec::len).max().unwrap_or(0) as f64 / f64::from(desk.max(1))
            }),
        fx::HWINSERT_PATH => OUTBOARD_GAP_S,
        _ => 0.0,
    }
}

fn plate_gap_s() -> f64 {
    f64::from(crate::effects::PLATE_PREDELAY_MS.1) / 1_000.0 + 0.25
}

/// **The longest silence the desk can leave before it sounds again**, in
/// seconds of the song: the longest road through it, a track's rack, the
/// folders, buses and routes it goes through, the effects bus and the master's
/// two racks, with the delay compensation on top.
///
/// `engine` is the one that will render the pass and `bridge` the one that
/// built it.
pub fn desk_gap_s(app: &TangentApp, engine: &Engine, bridge: &Bridge) -> f64 {
    let ids = app.track_ids();
    let mut own = vec![0.0f64; ids.len()];
    // The drums' bare bus, the click, the effects return and the master are
    // one road out, last for everything.
    let mut out = 0.0f64;
    for (owner, gap) in engine.rack_gaps(&|unit| unit_gap_s(unit, engine.desk_rate())) {
        match owner {
            RackOwner::Lane(slot) => {
                if let Some(at) = (0..ids.len()).find(|&row| bridge.lane(row).is_some_and(|l| l.slot == slot)) {
                    own[at] += gap;
                }
            }
            _ => out += gap,
        }
    }
    let [reverb, delay, ..] = app.effect_sends();
    if delay > 0.0 {
        // The tape loop is this long, and no head reads further back.
        out += f64::from(crate::effects::MAX_TAPE_SECS);
    }
    if reverb > 0.0 {
        out += plate_gap_s();
    }
    let row_of = |node: Node| node.track().and_then(|id| app.row_of(id));
    let mut lanes: Vec<Hop> = (0..ids.len())
        .map(|row| {
            let mut into = vec![ids.len()];
            into.extend(app.folder_of(row));
            into.extend(app.strip_sends(tangent_ui::recorder::StripRef::Row(row)).iter().filter_map(|s| row_of(s.to)));
            into.extend(app.routes().0.iter().filter(|r| row_of(r.from) == Some(row)).filter_map(|r| match r.target {
                Target::Node(to) => row_of(to),
                Target::Hardware { .. } => None,
            }));
            // **A sidechain is a road too**: what it keys is let through, or
            // held back, by a sound that may come that much later.
            into.extend(app.insert_keys().0.iter().filter(|k| row_of(k.from) == Some(row)).filter_map(|k| row_of(k.seat.seat.node)));
            Hop { gap_s: own[row], into }
        })
        .collect();
    lanes.push(Hop { gap_s: out, into: Vec::new() });
    let latency = f64::from(engine.latency_frames().1) / f64::from(engine.output().sample_rate.max(1));
    crate::tail::longest_gap_s(&lanes) + latency
}

/// How near the song's last sound a span may end and still end with the song:
/// the two are worked out apart, and a thousandth of a second between them is
/// arithmetic or a typed number and not a place to cut.
const WITH_THE_SONG_S: f64 = 1.0e-3;

/// Whether a span to `to_s` has any of the song after it.
fn cuts_the_song(app: &TangentApp, to_s: f64) -> bool {
    to_s < app.arr_span_s() - WITH_THE_SONG_S
}

/// **The frame the song stops playing on by itself**, for a pass whose END is
/// `to_s`, and the one its last recording ends on: the END, for a span with
/// music after it.
///
/// A span that ends with the song or later goes on through what was drawn past
/// the last clip: a frozen track's file, which is as long as its tail, and an
/// automation curve that still moves, which may be what takes a tail down. The
/// files listen at least that far (`PassPlan::watch`).
fn song_rests(app: &TangentApp, to_s: f64, rate: f64) -> (u64, u64) {
    if cuts_the_song(app, to_s) {
        let end = crate::desktop::whole_frames(to_s * rate);
        return (end, end);
    }
    let frozen = app.frozen_lanes().iter().map(|z| z.len_s).fold(0.0, f64::max);
    let automation = app.engine_automation();
    let moves = |c: &tangent_ui::automation::Curve| {
        let p = c.points();
        (1..p.len()).rev().find(|&i| p[i].value != p[i - 1].value).map(|i| p[i].at_s)
    };
    let drawn = automation.curves().iter().filter_map(moves).fold(0.0, f64::max);
    // A curve rests on the last frame before this one, so what it comes to has
    // to be played: a mute that lifts there lifted nothing.
    let drawn = crate::desktop::whole_frames(drawn * rate) + 1;
    let plays = crate::desktop::whole_frames(to_s.max(app.arr_span_s()).max(frozen) * rate);
    (plays.max(drawn), plays)
}

/// **What a pass of `span` has to say about the frozen tracks in it**, or
/// `None`. A frozen track plays its file, with the ring of its own rack already
/// in it: past the END of a span with music after it nothing can tell that ring
/// from the next bar, so both stop there. Nothing is cut without a word.
pub fn frozen_word(app: &TangentApp, span: Option<(f64, f64)>) -> Option<String> {
    let (_, to_s) = crate::desktop::export_bounds(span, app.arr_span_s());
    if !cuts_the_song(app, to_s) {
        return None;
    }
    let cut: Vec<String> = app
        .frozen_lanes()
        .iter()
        .filter(|z| z.len_s > to_s && (0..tangent_ui::recorder::INSERTS).any(|b| app.row_plugin(z.lane, b).is_some()))
        .map(|z| app.channel_display_name(z.lane).to_owned())
        .collect();
    let (name, more) = (cut.first()?, cut.len() - 1);
    let (who, is, its) = match more {
        0 => (name.clone(), "is", "its own reverb and echo stop"),
        1 => (format!("{name} and one other track"), "are", "their own reverb and echo stop"),
        n => (format!("{name} and {n} other tracks"), "are", "their own reverb and echo stop"),
    };
    Some(format!("{who} {is} frozen, so {its} at the end of the span. Unfreeze to have them ring out."))
}

/// **Where one pass begins, where it ends, and how long it listens after
/// that**, for an engine about to render it. Every road reads it here and hands
/// it to the engine ([`arm`](Self::arm)) and to the files' watch
/// ([`watch`](Self::watch)).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PassPlan {
    /// The song's frame the pass begins on.
    pub first: u64,
    /// The song's frame it comes to rest on, and the one its last recording
    /// ends on ([`song_rests`]).
    rests: u64,
    plays: u64,
    /// The file's frames up to the END, at the varispeed's rate.
    end: u64,
    /// The longest gap the desk can leave, in seconds of the song.
    gap_s: f64,
    ratio: f64,
    rate: f64,
}

impl PassPlan {
    /// `span` as the TIME row has it, `ratio` the varispeed the pass is
    /// rendered at (a freeze's is 1: its clip is varied with the song it plays
    /// in, and not twice).
    pub fn read(app: &TangentApp, engine: &Engine, bridge: &Bridge, span: Option<(f64, f64)>, ratio: f64) -> Self {
        let song = app.arr_span_s();
        let rate = engine.output().sample_rate;
        let (_, to_s) = crate::desktop::export_bounds(span, song);
        let (first, end) = crate::desktop::export_frames(span, song, rate, ratio);
        let (rests, plays) = song_rests(app, to_s, f64::from(rate));
        Self {
            first,
            rests,
            plays,
            end,
            gap_s: desk_gap_s(app, engine, bridge),
            ratio,
            rate: f64::from(rate),
        }
    }

    /// The same plan begun on another frame: the transport's locate cuts a
    /// second into frames where this rounds. It rests where it did, which is
    /// where the next bar begins.
    pub fn starting_on(self, first: u64) -> Self {
        Self { first, ..self }
    }

    /// The silence the files are heard for, in seconds of the file.
    fn heard_s(&self) -> f64 {
        hold_s(self.gap_s / self.ratio)
    }

    /// Said to the engine before the pass's first locate: where the song stops
    /// by itself, and that no lane stands down before the files have been heard
    /// out.
    pub fn arm(&self, engine: &Engine) {
        engine.set_song_end(Some(self.rests));
        engine.set_whole_tail(Some(self.heard_s() * self.ratio));
    }

    /// The song goes on until it rests, silent or not: a frozen file with a
    /// hole in it, or a fader that comes back up on what still rings. A curve
    /// left standing far past the last clip makes a hiss no longer.
    pub fn watch(&self, files: usize) -> TailWatch {
        let mut watch = TailWatch::new(files, self.end, self.rate, self.gap_s / self.ratio);
        let of_the_file = |at: u64| (at.saturating_sub(self.first) as f64 / self.ratio).ceil() as u64;
        watch.busy_to(of_the_file(self.rests));
        watch.plays_to(of_the_file(self.plays));
        watch
    }
}
