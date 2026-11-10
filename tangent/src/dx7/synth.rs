//! Six-operator FM: the part that makes the sound.
//!
//! # How faithful is this
//!
//! **Structurally exact, musically calibrated, not a hardware emulation.**
//!
//! Exact: the thirty-two algorithms, the operator ratios including fixed mode
//! and detune, feedback, four-stage envelopes per operator and one for pitch,
//! keyboard level scaling with all four curves, rate scaling, velocity
//! sensitivity, and an LFO with six waveforms feeding pitch and amplitude.
//! Those are the things that decide what a patch IS, and a patch loaded here is
//! the same instrument as on the hardware.
//!
//! Calibrated rather than copied: the envelope rate and level curves. The DX7's
//! are lookup tables baked into a 1983 chip; these are continuous functions
//! fitted to the published times and levels. A patch will sit a shade brighter
//! or decay a shade differently than the original. It will not be a different
//! sound.
//!
//! The pitch wheel is here (`Dx7::set_bend`): two semitones either way, the
//! range the Analog and the sampler ship with, every operator moved by the
//! same ratio so a bent note is the patch at another pitch and not another
//! patch, and glided rather than stepped (`BEND_GLIDE_SECS`). The range is
//! the house's and not a per-patch setting, because on the hardware it is a
//! function setting of the instrument and not part of a voice.
//!
//! Not implemented: portamento and the mono modes, which are performance
//! controls rather than part of a patch. Nor the LFO's delay and key sync,
//! which are part of one: the cartridge keeps both and the editor shows
//! both, and here the LFO comes in at once and a phrase after a silence
//! finds it where the last run left it (see `RUN_GRID`).
//!
//! # The rules this file lives by
//!
//! **It runs on the audio thread.** No allocation, no locks, no panics. Voices
//! are a fixed array and are stolen, never grown.
//!
//! **Everything expensive happens at note-on.** Ratios, envelope increments,
//! keyboard scaling and velocity are resolved once per note and cached per
//! operator; the per-sample loop is six sines, six multiplies and six adds.

use super::algorithms::{DEST, FEEDBACK_OP, OUT};
use super::voice::Voice;

/// How many notes can sound at once.
///
/// The DX7 itself managed sixteen and it defined the sound of a decade, so
/// sixteen is not a compromise. It is also six operators each, which is
/// ninety-six oscillators, and that is the real reason not to go higher.
pub const VOICES: usize = 16;

/// The dynamic range an envelope travels, in decibels. Below this a note is
/// past the least significant bit of anything it will be played through.
const RANGE_DB: f32 = 96.0;

/// Seconds for a full-range sweep at rate 99, the fastest the DX7 has.
///
/// **Fitted to the hardware, and the fit is audible.** These two constants are
/// the whole rate curve, and getting them wrong does not sound like a bug: it
/// sounds like every patch in every cartridge has the wrong decay. An earlier
/// pair here put rate 99 at 1.5ms and rate 0 at twenty seconds, which made a
/// held electric piano note die in a third of a second.
///
/// The DX7 sweeps its full range in about 5.5ms at rate 99 and about 38
/// seconds at rate 0, with roughly 8 rate steps per halving between them.
const FASTEST_SWEEP: f32 = 0.0055;

/// How many rate steps halve the time. See [`FASTEST_SWEEP`]: together they put
/// rate 0 near 38 seconds and rate 50 near a third of one.
const RATE_HALVING: f32 = 7.76;

/// Headroom before the limiter. Six carriers at full level is the loudest a
/// DX7 patch can be, and that has to leave room rather than clip.
const GAIN: f32 = 0.11;

/// **The grid a run's LFO stops on: every 512 of the instrument's own
/// frames, counted from the note that woke it.**
///
/// The LFO runs while the instrument sounds and stands still through a
/// silence, one LFO for every note. It stopped at the end of whichever
/// render call retired the last voice, so where a phrase after a silence
/// found it was the host's choice: an export's 512-frame chunks left it in
/// one place, a device buffer or the look-ahead's grain in another, calls
/// cut at every event in a third. Exact under any cut while it sounded,
/// the instrument was not after a silence: on the factory voices whose LFO
/// is heard, the same three phrases called whole and cut differed from the
/// second on by -32.9 to -6.0 dB re peak.
///
/// A run now ends at the first of its own lines with every voice through
/// (`Note::through`), wherever the calls fall: a call that crosses the line
/// stops its LFO there, and a call that retires the last voice short of it
/// carries the LFO on to it at once (`Dx7::render`). The retiring itself is
/// untouched, so `active` answers what it always did, call by call.
///
/// **512, counted from the wake, because that is an export's chunk.** An
/// export calls the instrument 512 frames at a time from its start, so a
/// run woken on a chunk's head, as every run is when every note is told at
/// the head of its chunk, has the chunks' ends for its lines: the only
/// places its last voice was ever retired, so its LFO stops where it always
/// stopped and such an export is the file it was. Any other length would
/// move those files.
const RUN_GRID: usize = 512;

/// **How far the wheel bends at full travel, in semitones either way.**
///
/// Two, because two is what the Analog's Bend Range dial and the sampler's
/// Bend dial both ship at (`analog::P_BEND_RANGE`, `sampler::P_BEND`), so a
/// wheel moved over a layered track bends every built-in voice on it by the
/// same interval. The DX7 keeps its own range as a function setting of the
/// instrument rather than in a voice, so no cartridge carries one to honour.
const BEND_SEMIS: f32 = 2.0;

/// **The wheel's glide: the one-pole time constant, in seconds.**
///
/// A wheel arrives as a stream of messages, a millisecond or more apart and
/// each a small step, and a keyboard that sends seven bits steps by a
/// hundred and twenty-eighth of the travel. Taken as they come, a sweep is a
/// staircase of pitches. Five milliseconds is long against the gap between
/// messages, so the steps fuse into one glide, and short against anything a
/// hand does with a wheel: a six hertz vibrato on it keeps 98 percent of its
/// depth.
const BEND_GLIDE_SECS: f32 = 0.005;

/// **Where the glide lands**: within this many semitones of the wheel (a
/// hundredth of a cent) it is the wheel, exactly. A one-pole only ever
/// approaches, and a wheel back at centre has to be centre to the bit, so
/// the note is the patch at rest again rather than a hair off it forever.
const BEND_LANDS: f32 = 1.0e-4;

// ── the parts of a voice ────────────────────────────────────────────────────

/// One operator's four-stage envelope, in the attenuation domain.
///
/// Attenuation rather than amplitude: an FM envelope is heard logarithmically,
/// and a linear one has an audible knee at the bottom of every decay. Zero is
/// full level and [`RANGE_DB`] is silence.
#[derive(Clone, Copy)]
struct Eg {
    /// Where each stage is heading, in dB of attenuation.
    target: [f32; 4],
    /// dB per sample for each stage.
    speed: [f32; 4],
    stage: usize,
    level: f32,
    /// Held at stage 3 until the key is released, which is what a sustain is.
    holding: bool,
    done: bool,
    /// An amplitude envelope is finished when it reaches silence. A PITCH
    /// envelope has no silence to reach: its rest position is the middle, and
    /// treating it like an attenuation is what made every note 1.4 semitones
    /// sharp — level 50 is neutral, and neutral is not quiet.
    bipolar: bool,
}

impl Eg {
    const SILENT: Self = Self {
        target: [RANGE_DB; 4],
        speed: [1.0; 4],
        stage: 3,
        level: RANGE_DB,
        holding: false,
        done: true,
        bipolar: false,
    };

    /// Build from a patch's four rates and levels, with `rate_scale` in
    /// 0.0..=1.0 added by the note's pitch.
    fn new(rates: [u8; 4], levels: [u8; 4], sample_rate: f32, rate_scale: f32) -> Self {
        let mut target = [0.0_f32; 4];
        let mut speed = [0.0_f32; 4];
        for i in 0..4 {
            target[i] = level_to_db(levels[i]);
            let r = f32::from(rates[i]).clamp(0.0, 99.0) + rate_scale * 24.0;
            speed[i] = rate_to_db_per_sample(r.min(99.0), sample_rate);
        }
        Self {
            target,
            speed,
            stage: 0,
            // A note starts silent and the first stage brings it up, which is
            // what makes a slow attack a slow attack rather than a click.
            level: RANGE_DB,
            holding: false,
            done: false,
            bipolar: false,
        }
    }

    /// The pitch envelope: four levels in SEMITONES, not in attenuation.
    ///
    /// Level 50 is the note as written. It starts at its own fourth level,
    /// which is where the DX7 rests, so a patch with a flat pitch envelope
    /// displaces nothing at all.
    fn pitch(rates: [u8; 4], levels: [u8; 4], sample_rate: f32) -> Self {
        let mut target = [0.0_f32; 4];
        let mut speed = [0.0_f32; 4];
        for i in 0..4 {
            target[i] = pitch_level_to_semitones(levels[i]);
            // The same rate scale as an amplitude envelope, expressed over the
            // pitch envelope's own span rather than over ninety-six decibels.
            let dbps = rate_to_db_per_sample(f32::from(rates[i]).clamp(0.0, 99.0), sample_rate);
            speed[i] = dbps / RANGE_DB * PITCH_SPAN;
        }
        Self {
            target,
            speed,
            stage: 0,
            level: target[3],
            holding: false,
            done: false,
            bipolar: true,
        }
    }

    /// Advance one sample and return the current attenuation.
    #[inline]
    fn tick(&mut self) -> f32 {
        if self.done {
            return RANGE_DB;
        }
        let t = self.target[self.stage];
        let s = self.speed[self.stage];
        if self.level < t {
            self.level = (self.level + s).min(t);
        } else if self.level > t {
            self.level = (self.level - s).max(t);
        }
        if (self.level - t).abs() < 1.0e-3 {
            // Stage 3 is the sustain: it is where a held note waits.
            if self.stage < 2 {
                self.stage += 1;
            } else if self.stage == 2 {
                self.holding = true;
            } else if !self.bipolar && self.level >= RANGE_DB - 0.01 {
                self.done = true;
            }
        }
        self.level
    }

    /// Where the envelope is right now, in the same units as its targets.
    fn level(&self) -> f32 {
        self.level
    }

    /// This envelope, starting its first stage from `level` instead of from
    /// silence. **What the hardware does when a voice is re-keyed**: the
    /// DX7's envelope generator is given a new target and a new rate, and
    /// it goes there from wherever it is — it has no way to jump. An attack
    /// that started from silence on a voice that was still sounding is a
    /// hole cut in the note, and the edges of the hole are the click.
    fn from_level(mut self, level: f32) -> Self {
        self.level = level.clamp(0.0, RANGE_DB);
        self
    }

    /// The key came up: run the fourth stage.
    fn release(&mut self) {
        self.stage = 3;
        self.holding = false;
    }

    /// Whether this envelope is down past `floor` dB of attenuation AND is
    /// not going to come back up on its own.
    ///
    /// **The level alone is half the question.** An envelope that has not
    /// started its attack is sitting at silence too, and it is about to be
    /// the note; reading the level alone would call every note dead on the
    /// sample it was struck. And a patch is free to write a level of zero
    /// into a MIDDLE stage — a gated sound, silent for a moment and then
    /// back — so "quiet now" is not "quiet from now on". Every stage it has
    /// left to visit has to be down there too.
    fn decayed_past(&self, floor: f32) -> bool {
        self.done
            || (self.level >= floor && self.target[self.stage..].iter().all(|t| *t >= floor))
    }

    /// Nothing left: this envelope has reached silence and will not come
    /// back up.
    ///
    /// **Not "the release ran".** This asked for stage 3, and a key
    /// released under the pedal never reaches it: `note_off` leaves the
    /// envelope in its SUSTAIN stage, so a patch whose sustain level is zero
    /// — every percussive patch ever written — decays to nothing and sits
    /// there, silent, with the flag false. Its slot was then never reclaimed
    /// and `sounding` never decremented, so a re-struck key kept finding the
    /// husk and re-keying it: for a sync patch that meant the repeat kept
    /// the dead note's oscillator phase and lost the aligned attack the
    /// patch exists for, measured on the bench at ten decibels of second
    /// difference over what a fresh strike is allowed.
    fn finished(&self) -> bool {
        !self.bipolar && self.decayed_past(RANGE_DB - 0.01)
    }

    /// Past hearing, if not yet past arithmetic: down [`SPENT_DB`] on its own
    /// strike. See `Dx7::note_on` for what a repeat does about it.
    fn spent(&self) -> bool {
        self.decayed_past(SPENT_DB)
    }
}

/// How far an operator has to have decayed before a repeat of its key counts
/// as a NEW note rather than another hammer on the same one: 40 dB, a
/// hundredth of the amplitude the strike put there.
///
/// **This threshold cannot cut anything**, which is why it can be this
/// generous. A spent voice is not silenced, re-seeded or faded — it is left
/// exactly as it is, ringing itself out, while the repeat goes to a slot of
/// its own. The only thing a too-eager reading costs is a voice out of
/// sixteen for as long as the husk takes to reach the floor.
const SPENT_DB: f32 = 40.0;

/// One sounding note.
#[derive(Clone, Copy)]
struct Note {
    on: bool,
    pitch: u8,
    age: u64,
    /// Per operator, in OP1..OP6 order.
    phase: [f32; 6],
    step: [f32; 6],
    eg: [Eg; 6],
    /// Peak amplitude for each operator, after output level, keyboard scaling
    /// and velocity. Resolved once, at note-on.
    peak: [f32; 6],
    /// How much the LFO's amplitude modulation reaches each operator.
    am_depth: [f32; 6],
    /// The two samples of feedback history the loop reads.
    fb: [f32; 2],
    pitch_eg: Eg,
    /// Semitones the pitch envelope is currently displacing the note by.
    pitch_bias: f32,
}

impl Note {
    const SILENT: Self = Self {
        on: false,
        pitch: 0,
        age: 0,
        phase: [0.0; 6],
        step: [0.0; 6],
        eg: [Eg::SILENT; 6],
        peak: [0.0; 6],
        am_depth: [0.0; 6],
        fb: [0.0; 2],
        pitch_eg: Eg::SILENT,
        pitch_bias: 0.0,
    };

    /// **Nothing left to say**: let go, and every envelope at silence for
    /// good (`Eg::finished`). What `Dx7::render` retires a note for, and
    /// what ends a run at one of its lines (`RUN_GRID`). An empty slot is
    /// through.
    fn through(&self) -> bool {
        !self.on && self.eg.iter().all(Eg::finished)
    }
}

// ── the instrument ──────────────────────────────────────────────────────────

pub struct Dx7 {
    voice: Voice,
    notes: [Note; VOICES],
    sample_rate: f32,
    clock: u64,
    pedal: bool,
    sounding: usize,
    /// LFO phase in 0.0..1.0, shared by every note, which is what the hardware
    /// does and why a patch with a fast LFO sounds coherent across a chord.
    lfo_phase: f32,
    lfo_step: f32,
    lfo_value: f32,
    /// Sample-and-hold's current value, and the phase it last changed at.
    lfo_sh: f32,
    lfo_rng: u32,
    /// **Where the run is on its grid** (`RUN_GRID`): frames since the
    /// note that woke the instrument, modulo the grid's 512.
    run_at: usize,
    /// **No run, so the LFO stands still**: from the line, the retiring
    /// call or the all-notes-off that ended the last run, to the note that
    /// wakes the next.
    still: bool,
    /// **Where the wheel is, in semitones** (`set_bend`), and where the
    /// glide toward it has reached: the pitch every operator of every note
    /// is moved by. Both zero until a wheel moves, and back at zero to the
    /// bit once it is home (`BEND_LANDS`).
    bend_to: f32,
    bend_at: f32,
    /// The glide's one-pole step per frame (`BEND_GLIDE_SECS`).
    bend_coef: f32,
    feedback_gain: f32,
    feedback_op: usize,
}

impl Dx7 {
    pub fn new(sample_rate: f32) -> Self {
        let mut d = Self {
            voice: Voice::default(),
            notes: [Note::SILENT; VOICES],
            sample_rate: sample_rate.max(8_000.0),
            clock: 0,
            pedal: false,
            sounding: 0,
            lfo_phase: 0.0,
            lfo_step: 0.0,
            lfo_value: 0.0,
            lfo_sh: 0.0,
            lfo_rng: 0x1234_5678,
            run_at: 0,
            still: true,
            bend_to: 0.0,
            bend_at: 0.0,
            bend_coef: 0.0,
            feedback_gain: 0.0,
            feedback_op: 5,
        };
        d.bend_coef = 1.0 - (-1.0 / (BEND_GLIDE_SECS * d.sample_rate)).exp();
        d.set_voice(Voice::default());
        d
    }

    /// Load a patch. Sounding notes keep the patch they started with for their
    /// envelopes, which is what stops a bank change from clicking.
    pub fn set_voice(&mut self, v: Voice) {
        let a = usize::from(v.algorithm.min(31));
        self.feedback_op = usize::from(FEEDBACK_OP[a]).clamp(1, 6) - 1;
        // Feedback 0..=7 is a doubling scale; 7 is where an operator goes to
        // noise, which is what it is for.
        self.feedback_gain = if v.feedback == 0 {
            0.0
        } else {
            (1u32 << (v.feedback - 1)) as f32 / 128.0 * 6.0
        };
        self.lfo_step = lfo_hz(v.lfo_speed) / self.sample_rate;
        self.voice = v;
    }

    pub fn active(&self) -> bool {
        self.sounding > 0
    }

    pub fn note_on(&mut self, pitch: u8, velocity: f32) {
        if pitch > 127 {
            return;
        }
        // **A repeat of a pitch reuses that pitch's voice — sounding OR held
        // by the damper.** With the pedal down, `note_off` leaves the voice
        // ringing with `on = false` and the damper bit set. Matching only
        // `on` here meant a re-struck key under the pedal allocated a FRESH
        // voice every time, so rapid repeats stacked a dozen identical notes
        // until the pool ran out and stealing chopped ringing voices — the
        // owner's "many note glitches". Retriggering the held voice keeps one
        // voice per pitch, which is what a real damper does.
        // **A slot is free when EVERY operator is silent, not when OP1 is.**
        // This used to ask `eg[0].finished()` alone, and a patch with a fast
        // OP1 release beside a slower-ringing carrier — an ordinary electric
        // piano — had eg[0] done milliseconds after the key came up while OP3
        // still rang. Slot 0 then looked free, the very next note-on
        // hard-overwrote the audible tail with fifteen genuinely silent slots
        // sitting right there, and the `sounding` ledger below counted the
        // stolen slot as newly occupied: one phantom voice per steal, and
        // `active()` never false again until a flush.
        // **And a repeat of a pitch whose voice has already died away takes a
        // NEW voice, which is what the hardware does with all sixteen of
        // them.** Re-keying is for a string still under the damper; a note
        // that has decayed past hearing is finished, and starting the repeat
        // on top of its husk is what made a rapid pedalled repeat sound
        // unlike the patch — the envelope generator picks up from wherever
        // the husk left it, so the attack is as much shorter as the husk is
        // loud, and a percussive patch's attack is the patch. Nothing is cut
        // to do this: the husk is left alone to ring itself out, and the
        // repeat is a first strike, to the bit.
        //
        // Only ever into a slot that is genuinely free — never a steal — so
        // that a full pool degrades to re-keying rather than to chopping
        // somebody's held chord.
        let damper_held = |n: &Note| !n.on && n.age & (1 << 63) != 0;
        let dest = DEST[usize::from(self.voice.algorithm.min(31))];
        // A voice speaks through its CARRIERS. A modulator at silence still
        // shapes; a carrier at silence is the note being over.
        let spent = |n: &Note| {
            n.age == 0 || (0..6).all(|i| dest[i] != OUT || n.eg[i].spent())
        };
        let mine = |n: &Note| n.pitch == pitch && (n.on || damper_held(n));
        let slot = self
            .notes
            .iter()
            .position(|n| mine(n) && !spent(n))
            .or_else(|| {
                self.notes
                    .iter()
                    .position(|n| !n.on && n.eg.iter().all(Eg::finished))
            })
            .or_else(|| self.notes.iter().position(mine))
            .unwrap_or_else(|| {
                let mut best = 0;
                for (i, n) in self.notes.iter().enumerate() {
                    if n.age < self.notes[best].age {
                        best = i;
                    }
                }
                best
            });

        let v = self.voice;
        let sr = self.sample_rate;
        // Transpose is stored 0..=48 with 24 meaning none.
        let sounding_pitch = f32::from(pitch) + f32::from(v.transpose) - 24.0;
        let hz = 440.0 * 2.0_f32.powf((sounding_pitch - 69.0) / 12.0);
        let vel = velocity.clamp(0.0, 1.0);

        // **The slot is re-keyed, not replaced.** Whatever is in it — a
        // repeat of this pitch under the pedal, a release tail, a stolen
        // voice at another pitch — is still sounding, and this used to
        // overwrite it wholesale: every envelope back to silence, every
        // phase re-seeded, the feedback history zeroed. A ringing voice cut
        // mid-waveform, audible as a pop on every consecutive strike and
        // worst under the pedal, where the old note is always still loud.
        // The rules below are the hardware's, which re-keys a voice by
        // giving its generators new targets and letting them run on.
        let old = self.notes[slot];
        let silent = old.age == 0 || old.eg.iter().all(Eg::finished);

        let mut n = Note {
            on: true,
            pitch,
            age: self.clock.wrapping_add(1),
            // The two samples of feedback history stay: the self-modulating
            // operator keeps its own recent past, and zeroing it is a kink
            // in whatever it was making. From silence there is nothing to
            // keep, and starting at exactly zero is what makes a repeat on
            // a dead slot the same sound as a first strike, to the bit.
            fb: if silent { [0.0; 2] } else { old.fb },
            ..Note::SILENT
        };
        self.clock = n.age;

        for i in 0..6 {
            let op = v.ops[i];
            // How fast this operator's envelope runs at this pitch.
            let rs =
                f32::from(op.rate_scaling) / 7.0 * ((sounding_pitch - 21.0) / 87.0).clamp(0.0, 1.0);
            // Each envelope starts its attack from where the OLD one is —
            // from silence exactly when the slot was silent, which is the
            // first strike as it always was.
            let from = if silent { RANGE_DB } else { old.eg[i].level() };
            n.eg[i] = Eg::new(op.rate, op.level, sr, rs).from_level(from);
            n.step[i] = std::f32::consts::TAU * op_hz(&op, hz) / sr;
            // A patch with oscillator sync starts every operator at zero, which
            // is what makes a percussive attack repeatable. Without it they run
            // free and each note is slightly different, which is what makes a
            // pad breathe.
            //
            // Both rules are for a voice starting from SILENCE, where the
            // phase is inaudible until the envelope brings it up. A voice
            // that is still sounding keeps its phase whatever the patch
            // says: the sine runs on at the new step — continuous through a
            // pitch change, which is a frequency step and not a click —
            // where a reset to zero is a step of up to the whole waveform.
            // The hardware never resets an audible oscillator on a repeat
            // of the same key, because it gives the repeat a fresh silent
            // voice; with one voice per pitch here, running on is the same
            // sound. (It does reset one when it steals, and that is a
            // known click of the instrument, not one to keep.)
            n.phase[i] = if !silent {
                old.phase[i]
            } else if v.osc_sync {
                0.0
            } else {
                self.next_random() * std::f32::consts::TAU
            };

            let db = f32::from(op.output_level).min(99.0);
            let scaled = db + keyboard_scaling(&op, sounding_pitch) + velocity_offset(&op, vel);
            n.peak[i] = level_to_amp(scaled);
            n.am_depth[i] = f32::from(op.amp_mod_sens) / 3.0;
        }
        // The pitch envelope restarts: its rest is the note as written, and
        // a step in frequency is not a step in the waveform.
        n.pitch_eg = Eg::pitch(v.pitch_rate, v.pitch_level, sr);

        // The ledger counts occupied SLOTS. A retired slot is `Note::SILENT`,
        // whose age is 0 — the retire loop in `render` is the only decrement,
        // and it only fires on slots it resets to exactly that. Taking one of
        // those is a new voice; overwriting anything else destroys a note that
        // is still counted, so its count transfers to the note replacing it.
        if self.notes[slot].age == 0 {
            self.sounding += 1;
        }
        // **A note wakes a still LFO**: a new run, its grid counted from
        // this frame (`RUN_GRID`).
        if self.still {
            self.still = false;
            self.run_at = 0;
        }
        self.notes[slot] = n;
    }

    pub fn note_off(&mut self, pitch: u8) {
        for n in &mut self.notes {
            if n.on && n.pitch == pitch {
                if self.pedal {
                    // Held by the damper: no longer keyed down, but still
                    // ringing. The damper bit (1<<63) marks it so the pedal
                    // lift releases it AND a repeat of this pitch reuses this
                    // very voice rather than stacking a new one — see the
                    // slot search in `note_on`.
                    n.on = false;
                    n.age |= 1 << 63;
                } else {
                    n.on = false;
                    for e in &mut n.eg {
                        e.release();
                    }
                    n.pitch_eg.release();
                }
            }
        }
    }

    pub fn set_pedal(&mut self, down: bool) {
        let lifting = self.pedal && !down;
        self.pedal = down;
        if lifting {
            for n in &mut self.notes {
                if !n.on && n.age & (1 << 63) != 0 {
                    n.age &= !(1 << 63);
                    for e in &mut n.eg {
                        e.release();
                    }
                    n.pitch_eg.release();
                }
            }
        }
    }

    /// **The pitch wheel**: `amount` is its travel either side of centre,
    /// -1.0 at the bottom, 0.0 at rest and 1.0 at the top, as the Analog and
    /// the sampler are handed it, and [`BEND_SEMIS`] is what full travel
    /// bends.
    ///
    /// **Glided, not stepped, while the instrument sounds**: the pitch
    /// follows the wheel through a one-pole (`BEND_GLIDE_SECS`), advanced
    /// frame by frame in `render` as the LFO is, so a stream of small
    /// messages is one glide and the same frames render the same however
    /// the calls fall. **Taken at once while it is still** (no run, see
    /// `RUN_GRID`): nothing is sounding to hear a step, and a key struck
    /// with the wheel already up has to start at the bent pitch rather than
    /// scoop up to it.
    pub fn set_bend(&mut self, amount: f32) {
        // A wheel that is not a number is a wheel at rest, as the sampler
        // reads one: a NaN here would be a NaN in every phase.
        let amount = if amount.is_finite() { amount.clamp(-1.0, 1.0) } else { 0.0 };
        self.bend_to = amount * BEND_SEMIS;
        if self.still {
            self.bend_at = self.bend_to;
        }
    }

    pub fn all_notes_off(&mut self) {
        self.notes = [Note::SILENT; VOICES];
        self.sounding = 0;
        self.pedal = false;
        // The wheel goes home with the pedal. The engine calls this where a
        // lane stops listening (a disarm while it sounds) and on a flush, and
        // a lane that has stopped listening cannot hear the wheel come back
        // to centre: kept, the next note on it would sound bent for good.
        self.bend_to = 0.0;
        self.bend_at = 0.0;
        // The run ends where it stands, as the LFO always stopped here.
        self.still = true;
    }

    fn next_random(&mut self) -> f32 {
        // xorshift, so an unsynced patch is different per note without a
        // dependency and without touching the OS.
        self.lfo_rng ^= self.lfo_rng << 13;
        self.lfo_rng ^= self.lfo_rng >> 17;
        self.lfo_rng ^= self.lfo_rng << 5;
        (self.lfo_rng >> 8) as f32 / 16_777_216.0
    }

    /// Add `frames` of interleaved audio into `out`.
    ///
    /// **Called whole or cut anywhere, the same frames render the same**,
    /// LFO and all: a run of the LFO ends on a grid of the instrument's own
    /// frames, not at the end of a call (`RUN_GRID`).
    pub fn render(&mut self, out: &mut [f32], frames: usize, channels: usize) {
        if self.sounding == 0 || channels == 0 {
            return;
        }
        let n = frames.min(out.len() / channels);
        // A call of no frames renders nothing and retires nothing: retiring
        // a note that died between two events on one frame would end the
        // LFO's run there, where the same frames called whole carry it on.
        if n == 0 {
            return;
        }
        let algo = usize::from(self.voice.algorithm.min(31));
        let dest = DEST[algo];
        let pms = f32::from(self.voice.pitch_mod_sens) / 7.0;
        let pmd = f32::from(self.voice.lfo_pitch_depth) / 99.0;
        let amd = f32::from(self.voice.lfo_amp_depth) / 99.0;

        for f in 0..n {
            // **The run ended at one of its lines**: the LFO stopped there,
            // and the rest of the call is the silence an idle instrument
            // leaves, the buffer as it was handed in.
            if self.still {
                break;
            }
            self.advance_lfo();
            self.advance_bend();
            // Pitch modulation is in semitones, and seven is the most a DX7
            // will bend with the wheel wide open.
            let pitch_lfo = self.lfo_value * pmd * pms * 7.0;
            let amp_lfo = (1.0 - amd * (0.5 - 0.5 * self.lfo_value)).clamp(0.0, 1.0);
            // **The wheel rides the LFO's multiplier**, so it reaches every
            // operator of every note by one ratio, carriers and modulators
            // alike, and the bent note is the same patch at another pitch.
            // At rest it is exactly the instrument it was: `bend_at` is
            // zero, adding zero gives back the same float (or turns a
            // negative zero positive, and two to either zero is one), and
            // it costs no second `powf`.
            let pitch_mul = 2.0_f32.powf((pitch_lfo + self.bend_at) / 12.0);

            let mut sum = 0.0_f32;
            for note in &mut self.notes {
                if note.eg[0].finished() && note.eg.iter().all(Eg::finished) {
                    continue;
                }
                // Each operator's output this sample, indexed by operator
                // number so a destination can read it directly.
                let mut outs = [0.0_f32; 7];
                let mut heard = 0.0_f32;
                note.pitch_bias = note.pitch_eg.tick();
                let bias = 2.0_f32.powf(note.pitch_bias / 12.0) * pitch_mul;

                // From 6 down to 1: a modulator is always a higher number than
                // what it modulates, so this order has every input ready.
                for i in (0..6).rev() {
                    let atten = note.eg[i].tick();
                    let env = db_to_amp(atten);
                    let modulation = if i == self.feedback_op {
                        // Feedback reads the mean of the last two samples,
                        // which is the standard way to keep a self-modulating
                        // operator from oscillating at Nyquist.
                        (note.fb[0] + note.fb[1]) * 0.5 * self.feedback_gain
                    } else {
                        outs[i + 1]
                    };
                    let s = fast_sin(note.phase[i] + modulation);
                    note.phase[i] += note.step[i] * bias;
                    if note.phase[i] >= std::f32::consts::TAU {
                        note.phase[i] -= std::f32::consts::TAU;
                    }
                    let am = 1.0 - note.am_depth[i] * (1.0 - amp_lfo);
                    let value = s * env * note.peak[i] * am;
                    if i == self.feedback_op {
                        note.fb[1] = note.fb[0];
                        note.fb[0] = value;
                    }
                    let d = dest[i];
                    if d == OUT {
                        heard += value;
                    } else {
                        // A destination collects every modulator aimed at it.
                        // The index is the destination's operator NUMBER, which
                        // is why `outs` has seven slots and slot 0 is unused.
                        outs[usize::from(d)] += value * std::f32::consts::TAU;
                    }
                }
                sum += heard;
            }

            let s = soft_clip(sum * GAIN);
            let base = f * channels;
            for c in 0..channels {
                out[base + c] += s;
            }
            // One of the run's lines: with every voice through, it ends here.
            self.run_at += 1;
            if self.run_at == RUN_GRID {
                self.run_at = 0;
                self.still = self.notes.iter().all(Note::through);
            }
        }

        // Retire finished notes once per block.
        for note in &mut self.notes {
            if note.age != 0 && note.through() {
                *note = Note::SILENT;
                self.sounding = self.sounding.saturating_sub(1);
            }
        }
        // **The last voice retired short of the run's next line**: the LFO
        // runs on to the line, where the same frames called whole stop it,
        // and the run is over. At most a line's 512 frames of LFO, once a
        // silence.
        if self.sounding == 0 && !self.still {
            for _ in self.run_at..RUN_GRID {
                self.advance_lfo();
                // The glide runs on with the LFO: called whole, these frames
                // went by inside the loop above and moved it.
                self.advance_bend();
            }
            self.run_at = 0;
            self.still = true;
        }
    }

    /// One frame of the wheel's glide toward where the wheel is
    /// (`set_bend`), landing on it exactly once within `BEND_LANDS` or once
    /// a step no longer moves the float.
    #[inline]
    fn advance_bend(&mut self) {
        if self.bend_at == self.bend_to {
            return;
        }
        let next = self.bend_at + self.bend_coef * (self.bend_to - self.bend_at);
        self.bend_at = if next == self.bend_at || (self.bend_to - next).abs() <= BEND_LANDS {
            self.bend_to
        } else {
            next
        };
    }

    fn advance_lfo(&mut self) {
        let prev = self.lfo_phase;
        self.lfo_phase += self.lfo_step;
        if self.lfo_phase >= 1.0 {
            self.lfo_phase -= 1.0;
        }
        let p = self.lfo_phase;
        self.lfo_value = match self.voice.lfo_wave {
            0 => 1.0 - 4.0 * (p - 0.5).abs(), // triangle
            1 => 1.0 - 2.0 * p,               // saw down
            2 => 2.0 * p - 1.0,               // saw up
            3 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            } // square
            4 => fast_sin(p * std::f32::consts::TAU), // sine
            _ => {
                if p < prev {
                    self.lfo_sh = self.next_random() * 2.0 - 1.0;
                }
                self.lfo_sh
            } // sample and hold
        };
    }
}

// ── the arithmetic ──────────────────────────────────────────────────────────

/// An operator's frequency, from its ratio or its fixed setting.
fn op_hz(op: &super::voice::Op, note_hz: f32) -> f32 {
    // Detune is 0..=14 with 7 meaning none, and spans about a seventh of a
    // semitone either way: enough to thicken, never enough to sound out of tune.
    let detune = (f32::from(op.detune) - 7.0) * 0.015;
    if op.fixed {
        // Coarse picks the decade, fine walks through it: 1 Hz to 9772 Hz.
        let decade = f32::from(op.coarse & 0x03);
        10.0_f32.powf(decade + f32::from(op.fine) / 99.0 * 0.9) * (1.0 + detune * 0.1)
    } else {
        // Coarse 0 means a half, not a zero; the rest are whole multiples,
        // with fine interpolating to the next.
        let coarse = if op.coarse == 0 {
            0.5
        } else {
            f32::from(op.coarse)
        };
        note_hz * (coarse * (1.0 + f32::from(op.fine) / 100.0)) * 2.0_f32.powf(detune / 12.0)
    }
}

/// Keyboard level scaling, in dB to add to an operator's level.
fn keyboard_scaling(op: &super::voice::Op, pitch: f32) -> f32 {
    // Break point 0 is A-1; the scale runs up from there in semitones.
    let bp = f32::from(op.break_point) + 21.0;
    let (depth, curve, dist) = if pitch < bp {
        (op.left_depth, op.left_curve, bp - pitch)
    } else {
        (op.right_depth, op.right_curve, pitch - bp)
    };
    if depth == 0 {
        return 0.0;
    }
    let d = f32::from(depth);
    // Curves 0 and 1 take level away going out from the break point; 2 and 3
    // add it. Within each pair, one is linear in semitones and the other bends.
    let t = (dist / 48.0).clamp(0.0, 1.0);
    let shape = match curve {
        0 | 3 => t,
        _ => t * t,
    };
    let magnitude = shape * d * 0.75;
    if curve < 2 {
        -magnitude
    } else {
        magnitude
    }
}

/// How much velocity moves an operator's level, in the same dB units.
fn velocity_offset(op: &super::voice::Op, velocity: f32) -> f32 {
    if op.vel_sens == 0 {
        return 0.0;
    }
    // Sensitivity 7 takes a whisper down by about the full range of the
    // parameter; 1 barely touches it.
    let sens = f32::from(op.vel_sens) / 7.0;
    (velocity - 1.0) * sens * 60.0
}

/// An envelope level, 0..=99, as attenuation in dB.
fn level_to_db(level: u8) -> f32 {
    let l = f32::from(level.min(99));
    if l <= 0.0 {
        return RANGE_DB;
    }
    // Roughly three quarters of a dB per step at the top, steepening below,
    // which is where the DX7's own table bends.
    let db = (99.0 - l) * 0.75;
    if l >= 20.0 { db } else { db + (20.0 - l) * 1.6 }.min(RANGE_DB)
}

/// An operator level in the 0..=99 domain, as a linear amplitude.
fn level_to_amp(level: f32) -> f32 {
    if level <= 0.0 {
        return 0.0;
    }
    db_to_amp(level_to_db(level.min(99.0) as u8))
}

fn db_to_amp(atten_db: f32) -> f32 {
    if atten_db >= RANGE_DB {
        0.0
    } else {
        10.0_f32.powf(-atten_db / 20.0)
    }
}

/// An envelope rate, 0..=99, as dB per sample.
fn rate_to_db_per_sample(rate: f32, sample_rate: f32) -> f32 {
    let seconds = FASTEST_SWEEP * 2.0_f32.powf((99.0 - rate) / RATE_HALVING);
    RANGE_DB / (seconds * sample_rate).max(1.0)
}

/// How far the pitch envelope reaches, in semitones either side of neutral.
///
/// An octave up and an octave down. The hardware goes further at the extremes
/// of the parameter, and nothing musical lives out there.
const PITCH_SPAN: f32 = 24.0;

/// A pitch envelope level as semitones from the written note. **50 is zero**,
/// which is the whole point.
fn pitch_level_to_semitones(level: u8) -> f32 {
    (f32::from(level.min(99)) - 50.0) / 50.0 * (PITCH_SPAN / 2.0)
}

/// LFO speed 0..=99 as Hz. Slow enough to be a swell, fast enough to be a
/// buzz, which is the range the hardware covers.
fn lfo_hz(speed: u8) -> f32 {
    let s = f32::from(speed.min(99)) / 99.0;
    0.06 + s * s * 46.0
}

/// A sine, cheaply. See `builtin.rs`: peak error around a thousandth, and this
/// runs six times per voice per sample.
fn fast_sin(x: f32) -> f32 {
    const TAU: f32 = std::f32::consts::TAU;
    const PI: f32 = std::f32::consts::PI;
    // **Range reduction without `fmod`.** `x % TAU` is a libm call, and
    // this function runs six times per voice per sample: at sixteen voices
    // that is 4.6 million of them a second, measured at 17.6 us of a 112 us
    // render. Rounding to the nearest multiple of TAU does the same job in
    // three instructions and lands in [-PI, PI] directly, so the two
    // branches below it go with it.
    //
    // `round` and not `trunc`: `%` keeps the sign of the dividend and needs
    // the fix-ups, where round-to-nearest is already centred on zero.
    let mut x = x - TAU * (x * (1.0 / TAU)).round();
    // The reduction is exact to within one ulp of TAU, so a value can still
    // sit a hair outside on the extremes. Cheap to keep honest.
    if x > PI {
        x -= TAU;
    } else if x < -PI {
        x += TAU;
    }
    let ax = x.abs();
    (16.0 * x * (PI - ax)) / (5.0 * PI * PI - 4.0 * ax * (PI - ax))
}

/// The ceiling, as in `builtin.rs`. Six carriers at full level is loud.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.6;
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    let over = a - KNEE;
    let shaped = KNEE + (1.0 - KNEE) * (over / (over + (1.0 - KNEE)));
    if x < 0.0 {
        -shaped
    } else {
        shaped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(b: &[f32]) -> f32 {
        if b.is_empty() {
            return 0.0;
        }
        (b.iter().map(|s| s * s).sum::<f32>() / b.len() as f32).sqrt()
    }

    fn organ() -> Voice {
        // Algorithm 32: six carriers, no modulation. The one patch whose sound
        // can be predicted without a DX7 in the room. Built on the tine piano
        // rather than on `Voice::default()`, as every fixture here is: the
        // default became INIT VOICE, and these were written against the
        // piano's detunes, scalings and velocities. Their pins must not move.
        let mut v = Voice::electric_piano();
        v.algorithm = 31;
        v.feedback = 0;
        for op in &mut v.ops {
            op.output_level = 99;
            op.coarse = 1;
            op.fine = 0;
            op.rate = [99, 99, 99, 99];
            op.level = [99, 99, 99, 0];
        }
        v
    }

    #[test]
    fn an_idle_instrument_does_not_touch_the_buffer() {
        let mut d = Dx7::new(48_000.0);
        let mut out = vec![3.0_f32; 256];
        d.render(&mut out, 128, 2);
        assert!(out.iter().all(|s| *s == 3.0));
        assert!(!d.active());
    }

    #[test]
    fn a_note_sounds_and_a_release_ends_it() {
        let mut d = Dx7::new(48_000.0);
        d.set_voice(organ());
        d.note_on(60, 1.0);
        assert!(d.active());
        let mut out = vec![0.0_f32; 2 * 2048];
        d.render(&mut out, 2048, 2);
        assert!(
            rms(&out) > 0.01,
            "an organ patch was inaudible: {}",
            rms(&out)
        );

        d.note_off(60);
        for _ in 0..400 {
            let mut b = vec![0.0_f32; 2 * 2048];
            d.render(&mut b, 2048, 2);
        }
        assert!(!d.active(), "the note never released");
    }

    /// **Six carriers at full level must not clip the bus.** This is the
    /// loudest a DX7 patch can be, and sixteen of them at once is a pedalled
    /// cluster rather than a pathological case.
    #[test]
    fn the_loudest_possible_patch_stays_inside_the_rails() {
        let mut d = Dx7::new(48_000.0);
        d.set_voice(organ());
        for i in 0..VOICES {
            d.note_on(36 + i as u8 * 3, 1.0);
        }
        let mut peak = 0.0_f32;
        for _ in 0..8 {
            let mut out = vec![0.0_f32; 2 * 1024];
            d.render(&mut out, 1024, 2);
            for s in out {
                peak = peak.max(s.abs());
            }
        }
        assert!(peak <= 1.0, "clipped at {peak}");
        assert!(peak > 0.05, "sixteen voices came out at {peak}");
    }

    /// A carrier at ratio 1 has to come out at the note's own frequency, or
    /// every patch is in the wrong key.
    #[test]
    fn a_ratio_of_one_sounds_the_note_it_was_given() {
        let sr = 48_000.0;
        let mut d = Dx7::new(sr);
        d.set_voice(organ());
        d.note_on(69, 1.0); // A440
        let mut out = vec![0.0_f32; 2 * 24_000];
        d.render(&mut out, 24_000, 2);
        let mono: Vec<f32> = out.chunks_exact(2).map(|f| f[0]).collect();
        // Count rising zero crossings over the second half, past the attack.
        let tail = &mono[8_000..];
        let crossings = tail
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        let hz = crossings as f32 / (tail.len() as f32 / sr);
        assert!((hz - 440.0).abs() < 12.0, "A440 came out at {hz} Hz");
    }

    /// Every algorithm has to render without panicking and without silence,
    /// which is the cheap way to catch an index that walks off the table.
    #[test]
    fn all_thirty_two_algorithms_render() {
        for a in 0..32u8 {
            let mut v = organ();
            v.algorithm = a;
            v.feedback = 4;
            let mut d = Dx7::new(48_000.0);
            d.set_voice(v);
            d.note_on(60, 1.0);
            let mut out = vec![0.0_f32; 2 * 4096];
            d.render(&mut out, 4096, 2);
            let r = rms(&out);
            assert!(r.is_finite(), "algorithm {} produced NaN", a + 1);
            assert!(r > 0.0, "algorithm {} was silent", a + 1);
            assert!(
                out.iter().all(|s| s.abs() <= 1.0),
                "algorithm {} left the rails",
                a + 1
            );
        }
    }

    /// Render the default patch, and a cartridge patch if one is offered, to a
    /// `.wav` so a human can hear it.
    ///
    ///   TANGENT_SYX_DEMO=/path/to/bank.syx cargo test -p tangent --bins dx7_demo \
    ///     -- --ignored --nocapture
    #[test]
    #[ignore = "writes a file for a person to listen to"]
    fn dx7_demo_wav() {
        const SR: u32 = 48_000;
        let mut d = Dx7::new(SR as f32);
        let mut left = Vec::<f32>::new();

        let mut banks: Vec<(String, Voice)> = vec![("default".into(), Voice::default())];
        if let Ok(path) = std::env::var("TANGENT_SYX_DEMO") {
            match super::super::Cartridge::load(std::path::Path::new(&path)) {
                Ok(c) => {
                    println!(
                        "bank {} ({} checksum)",
                        c.name,
                        if c.checksum_ok { "good" } else { "bad" }
                    );
                    for (i, v) in c.voices.iter().enumerate().take(4) {
                        banks.push((format!("{i}: {}", v.display_name()), *v));
                    }
                }
                Err(e) => println!("could not load {path}: {e}"),
            }
        }

        for (label, v) in &banks {
            println!("  playing {label}");
            d.all_notes_off();
            d.set_voice(*v);
            // A ii-V-I, then a low note alone, per patch.
            let phrase: [(&[u8], f32); 4] = [
                (&[50, 57, 60, 65, 69], 1.2),
                (&[43, 53, 57, 62, 64], 1.2),
                (&[48, 55, 59, 64, 67], 1.8),
                (&[36], 2.0),
            ];
            for (notes, secs) in phrase {
                for n in notes {
                    d.note_on(*n, 0.85);
                }
                let frames = (secs * SR as f32) as usize;
                let mut block = vec![0.0_f32; frames * 2];
                d.render(&mut block, frames, 2);
                left.extend(block.chunks_exact(2).map(|f| f[0]));
                for n in notes {
                    d.note_off(*n);
                }
            }
        }

        let path = std::env::temp_dir().join(format!("tangent-dx7-{}.wav", std::process::id()));
        let mut wav = Vec::<u8>::new();
        let data_len = (left.len() * 2) as u32;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&SR.to_le_bytes());
        wav.extend_from_slice(&(SR * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for s in &left {
            wav.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(&path, wav).expect("write the demo");
        println!(
            "wrote {} ({:.1}s)",
            path.display(),
            left.len() as f32 / SR as f32
        );
    }

    /// **The rate curve, against the hardware.** Three points off a real DX7,
    /// which is the only thing that says whether a decay is right. Wide
    /// tolerances: the exact figures vary by unit and by who measured them, and
    /// what this catches is a curve off by a factor, not by a few percent.
    #[test]
    fn the_envelope_rate_curve_matches_a_real_dx7() {
        let secs = |rate: f32| RANGE_DB / (rate_to_db_per_sample(rate, 48_000.0) * 48_000.0);
        for (rate, want) in [(99.0, 0.0055_f32), (50.0, 0.33), (0.0, 38.0)] {
            let got = secs(rate);
            assert!(
                got > want * 0.6 && got < want * 1.7,
                "rate {rate} sweeps in {got:.4}s; the hardware is near {want}s"
            );
        }
        // Monotonic, or a higher rate number would somewhere be slower.
        for r in 0..99 {
            let (a, b) = (r as f32, (r + 1) as f32);
            assert!(secs(a) > secs(b), "rate {a} is not slower than {b}");
        }
    }

    /// **The pedal does not stack a repeated pitch into new voices.** With
    /// the damper down, releasing and re-striking the same key many times
    /// used to allocate a fresh voice each time, exhaust the sixteen-voice
    /// pool, and then steal ringing voices — the owner's rapid-note glitches.
    /// One pitch must occupy at most one voice, and distinct pitches struck
    /// afterward must still find room.
    #[test]
    fn the_pedal_does_not_stack_repeated_pitches() {
        const SR: f32 = 48_000.0;
        let mut d = Dx7::new(SR);
        d.set_pedal(true);
        // Re-strike middle C forty times under the pedal, releasing between.
        for _ in 0..40 {
            d.note_on(60, 0.8);
            d.note_off(60);
        }
        let c_voices = d
            .notes
            .iter()
            .filter(|n| n.pitch == 60 && !n.eg[0].finished())
            .count();
        assert!(
            c_voices <= 1,
            "one pitch took {c_voices} voices under the pedal — it should reuse one"
        );
        // Room remains for a chord: eight distinct pitches all get a voice.
        for p in 61u8..69 {
            d.note_on(p, 0.8);
        }
        for p in 61u8..69 {
            let live = d.notes.iter().any(|n| n.pitch == p && n.on);
            assert!(
                live,
                "pitch {p} found no voice — the pool was clogged by repeats"
            );
        }
    }

    /// **A ringing release tail is not stolen while silent voices sit free,
    /// and the `sounding` ledger comes back to zero.** OP1's envelope alone
    /// used to decide whether a slot was free: with a fast OP1 release beside
    /// a slow-ringing OP3, eg[0] was done milliseconds after the key came up,
    /// the next note-on hard-overwrote the still-audible tail in slot 0 with
    /// an otherwise empty pool — and counted the stolen slot as new, so
    /// `sounding` crept up by one and `active()` stayed true for the rest of
    /// the session.
    #[test]
    fn a_release_tail_is_not_stolen_while_silent_voices_sit_free() {
        const SR: f32 = 48_000.0;
        let mut v = organ();
        v.ops[0].rate[3] = 99; // OP1 dies within milliseconds of release…
        v.ops[2].rate[3] = 40; // …while OP3 rings on for about a second.
        let mut d = Dx7::new(SR);
        d.set_voice(v);

        d.note_on(60, 0.9);
        // Let the attack arrive before the key comes up: a release that
        // starts from silence is over before it begins, and proves nothing.
        let mut b = vec![0.0_f32; 2 * 2048];
        d.render(&mut b, 2048, 2);
        d.note_off(60);
        // Long enough for OP1's release to finish; OP3 is still ringing.
        let mut b = vec![0.0_f32; 2 * 2048];
        d.render(&mut b, 2048, 2);
        let ringing = |d: &Dx7| {
            d.notes
                .iter()
                .any(|n| n.pitch == 60 && !n.eg.iter().all(Eg::finished))
        };
        assert!(
            ringing(&d),
            "the tail died before the test could threaten it"
        );

        // A new note must take one of the fifteen silent slots, not the tail.
        d.note_on(62, 0.9);
        assert!(
            ringing(&d),
            "the new note stole the ringing tail with an empty pool"
        );

        // And once everything ends, the ledger has to say so.
        d.note_off(62);
        for _ in 0..400 {
            let mut b = vec![0.0_f32; 2 * 2048];
            d.render(&mut b, 2048, 2);
        }
        assert!(
            !d.active(),
            "`sounding` leaked: active() with nothing ringing"
        );
    }

    /// **The tine piano has to still be sounding when the note is.** A patch
    /// whose decay outruns the key is the bug this whole rate fit came from, and
    /// it is invisible in every test that only asks whether a sample is nonzero.
    ///
    /// It was "the default patch" when this was written. The default is INIT
    /// VOICE now — a sine that holds for exactly as long as the key does, which
    /// the last assertion here would rightly call a drone — so this strikes the
    /// piano it was written against, and the test below it holds INIT VOICE to
    /// its own contract.
    #[test]
    fn the_tine_piano_sustains_a_held_note_and_still_dies() {
        const SR: f32 = 48_000.0;
        let mut d = Dx7::new(SR);
        d.set_voice(Voice::electric_piano());
        d.note_on(60, 0.85);
        let peak_over = |d: &mut Dx7, secs: f32| {
            let frames = (secs * SR) as usize;
            let mut b = vec![0.0_f32; frames * 2];
            d.render(&mut b, frames, 2);
            b.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
        };
        let attack = peak_over(&mut d, 0.05);
        assert!(attack > 0.05, "the attack is {attack}, which is inaudible");
        let after_1s = peak_over(&mut d, 1.0);
        let after_2s = peak_over(&mut d, 1.0);
        // A struck note decays, so this is a floor and not an equality.
        assert!(
            after_1s > attack * 0.1,
            "a second in, the note is at {:.0}% of its attack",
            after_1s / attack * 100.0
        );
        assert!(
            after_2s > attack * 0.02,
            "two seconds in, the note is at {:.1}% of its attack",
            after_2s / attack * 100.0
        );
        // And it does eventually stop, or it is a drone.
        let _ = peak_over(&mut d, 8.0);
        let late = peak_over(&mut d, 1.0);
        assert!(late < attack * 0.01, "still at {late} after eleven seconds");
    }

    /// **INIT VOICE holds while the key is down and stops when it is up.**
    /// Envelope levels 99/99/99/0 at rate 99 everywhere: the sine is at full
    /// level two seconds in, and gone within a twentieth of a second of the
    /// release. This is the contract the "(built in)" row now makes, and the
    /// opposite of the piano's — which is why the two have a test each.
    ///
    /// Revert-check performed: OP1's fourth level at 99 (`level: [99; 4]`)
    /// makes the release never come and the last assertion reddens.
    #[test]
    fn the_init_voice_holds_while_the_key_is_down_and_stops_when_it_is_up() {
        const SR: f32 = 48_000.0;
        let mut d = Dx7::new(SR);
        assert_eq!(d.voice, Voice::init(), "the engine does not start on INIT VOICE");
        d.note_on(60, 0.85);
        let peak_over = |d: &mut Dx7, secs: f32| {
            let frames = (secs * SR) as usize;
            let mut b = vec![0.0_f32; frames * 2];
            d.render(&mut b, frames, 2);
            b.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
        };
        let attack = peak_over(&mut d, 0.05);
        assert!(attack > 0.05, "the attack is {attack}, which is inaudible");
        let _ = peak_over(&mut d, 1.0);
        let held = peak_over(&mut d, 1.0);
        assert!(
            held > attack * 0.9,
            "two seconds in, a held INIT VOICE is at {:.0}% of its attack",
            held / attack * 100.0
        );
        d.note_off(60);
        let _ = peak_over(&mut d, 0.05);
        let released = peak_over(&mut d, 0.05);
        assert!(
            released < attack * 0.01,
            "a tenth of a second after the release, INIT VOICE is still at {released}"
        );
    }

    /// Velocity has to matter, or every patch plays like a machine.
    #[test]
    fn velocity_changes_the_level_when_the_patch_asks_for_it() {
        let mut v = organ();
        for op in &mut v.ops {
            op.vel_sens = 7;
        }
        let loud = {
            let mut d = Dx7::new(48_000.0);
            d.set_voice(v);
            d.note_on(60, 1.0);
            let mut o = vec![0.0_f32; 2 * 2048];
            d.render(&mut o, 2048, 2);
            rms(&o)
        };
        let soft = {
            let mut d = Dx7::new(48_000.0);
            d.set_voice(v);
            d.note_on(60, 0.2);
            let mut o = vec![0.0_f32; 2 * 2048];
            d.render(&mut o, 2048, 2);
            rms(&o)
        };
        assert!(
            soft < loud * 0.6,
            "soft {soft} was not quieter than loud {loud}"
        );
    }

    // ── consecutive strikes ─────────────────────────────────────────────

    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;

    #[derive(Clone, Copy)]
    enum Ev {
        On(u8),
        Off(u8),
        Pedal(bool),
        /// The pitch wheel, as `set_bend` takes it.
        Bend(f32),
    }

    fn at(secs: f32) -> usize {
        (secs * SR) as usize / BLOCK * BLOCK
    }

    fn ms(m: f32) -> usize {
        (m * 0.001 * SR) as usize
    }

    /// Mono render of a scripted performance in the callback's own block
    /// size.
    fn script(v: Voice, events: &[(usize, Ev)], frames: usize) -> Vec<f32> {
        let mut d = Dx7::new(SR);
        d.set_voice(v);
        let mut events = events.to_vec();
        events.sort_by_key(|e| e.0);
        let mut out = Vec::with_capacity(frames);
        let mut scratch = [0.0_f32; BLOCK * 2];
        let mut next = 0;
        let mut frame = 0;
        while frame < frames {
            while next < events.len() && events[next].0 < frame + BLOCK {
                match events[next].1 {
                    Ev::On(p) => d.note_on(p, 0.8),
                    Ev::Off(p) => d.note_off(p),
                    Ev::Pedal(x) => d.set_pedal(x),
                    Ev::Bend(x) => d.set_bend(x),
                }
                next += 1;
            }
            scratch.fill(0.0);
            d.render(&mut scratch, BLOCK, 2);
            out.extend(scratch.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
            frame += BLOCK;
        }
        out
    }

    fn d1(x: &[f32], a: usize, b: usize) -> f32 {
        let b = b.min(x.len());
        (a.max(1)..b).fold(0.0_f32, |m, n| m.max((x[n] - x[n - 1]).abs()))
    }

    fn d2(x: &[f32], a: usize, b: usize) -> f32 {
        let b = b.min(x.len());
        (a.max(2)..b).fold(0.0_f32, |m, n| {
            m.max((x[n] - 2.0 * x[n - 1] + x[n - 2]).abs())
        })
    }

    /// A percussive patch with oscillator sync and feedback: the shape whose
    /// whole character is six operators starting together, and therefore the
    /// one a re-key can most obviously get wrong.
    fn sync_bell() -> Voice {
        let mut v = Voice::electric_piano();
        v.osc_sync = true;
        v.feedback = 6;
        for op in &mut v.ops {
            op.rate = [99, 72, 50, 80];
            op.level = [99, 60, 0, 0];
        }
        v.ops[1].coarse = 3;
        v.ops[1].output_level = 86;
        v.ops[3].coarse = 7;
        v.ops[3].output_level = 70;
        v.ops[5].coarse = 11;
        v.ops[5].output_level = 75;
        v
    }

    /// A free-running patch that sustains: no sync, slow envelopes, so a
    /// repeat lands on a voice that has NOT yet come up. It must keep
    /// climbing, not start over.
    fn free_pad() -> Voice {
        let mut v = Voice::electric_piano();
        v.osc_sync = false;
        v.feedback = 0;
        for op in &mut v.ops {
            op.rate = [48, 60, 40, 55];
            op.level = [99, 95, 90, 0];
        }
        v
    }

    /// **A repeat of a key whose note has already died is a FIRST STRIKE, to
    /// the bit.** The hardware gives a repeat one of its sixteen voices and
    /// never re-zeroes a sounding one; here a spent voice is left to ring
    /// itself out and the repeat gets a slot of its own, so a sync patch's
    /// repeat is the sound the patch is for and not a re-key of a husk.
    ///
    /// This is where the ten-decibel second difference lived: the envelopes
    /// of a key released under the pedal never reach the RELEASE stage, so
    /// the slot looked occupied forever and the repeat inherited a dead
    /// note's oscillator phase.
    #[test]
    fn a_repeat_of_a_dead_note_is_a_first_strike() {
        let v = sync_bell();
        let frames = at(0.2);
        let fresh = script(v, &[(0, Ev::Pedal(true)), (0, Ev::On(60))], frames);
        // Struck, key up under the pedal, and struck again a second later —
        // by which time the bell has long since decayed to nothing.
        let onset = at(1.0);
        let again = script(
            v,
            &[
                (0, Ev::Pedal(true)),
                (0, Ev::On(60)),
                (at(0.25), Ev::Off(60)),
                (onset, Ev::On(60)),
            ],
            onset + frames,
        );
        let tail = &again[onset..];
        assert_eq!(tail.len(), fresh.len());
        let worst = fresh
            .iter()
            .zip(tail)
            .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(
            worst < 1.0e-6,
            "the repeat differs from a first strike by {worst}"
        );
    }

    /// A voice that decayed to silence under the pedal gives its slot back.
    /// It never did: `finished` asked whether the release stage had run, and
    /// under the pedal it does not — sixteen percussive notes and the pool
    /// was gone.
    #[test]
    fn a_percussive_note_held_by_the_pedal_frees_its_slot() {
        let mut d = Dx7::new(SR);
        d.set_voice(sync_bell());
        d.set_pedal(true);
        d.note_on(60, 0.8);
        d.note_off(60);
        let mut out = vec![0.0_f32; BLOCK * 2];
        for _ in 0..(at(1.0) / BLOCK) {
            out.fill(0.0);
            d.render(&mut out, BLOCK, 2);
        }
        assert!(
            !d.active(),
            "a bell that decayed to silence under the pedal still holds its voice"
        );
    }

    /// **A hammer is not a step, and the difference is the SHAPE.** What a
    /// landing strike adds may be louder or quieter than a fresh one — an
    /// envelope re-keyed from part way up is a shorter attack, and that is
    /// the generator doing what the hardware's does — but a gain moves the
    /// first and second differences together. A state cut and re-seeded does
    /// not: a step is broadband, so it lands in the second difference many
    /// times harder than in the first.
    fn assert_same_shape(what: &str, v: Voice, base: &[(usize, Ev)], onset: usize, frames: usize) {
        let fresh = script(v, &[(0, Ev::Pedal(true)), (at(0.01), Ev::On(100))], at(0.06));
        let (ff1, ff2) = (d1(&fresh, 0, fresh.len()), d2(&fresh, 0, fresh.len()));
        let bed = script(v, base, frames);
        let mut with = base.to_vec();
        with.push((onset, Ev::On(100)));
        let got = script(v, &with, frames);
        let diff: Vec<f32> = got.iter().zip(&bed).map(|(a, b)| a - b).collect();
        let (a, b) = (onset.saturating_sub(ms(2.0)), onset + ms(20.0));
        let r1 = d1(&diff, a, b) / ff1.max(1e-12);
        let r2 = d2(&diff, a, b) / ff2.max(1e-12);
        assert!(
            r2 <= r1 * 1.413,
            "{what}: what the strike added is {r1:.2}x a fresh strike's first difference \
             but {r2:.2}x its second — that ratio is a step, not a key going down"
        );
    }

    /// A voice taken out from under a full pool, and the newcomer that took
    /// it: what the newcomer adds is what a fresh strike adds.
    #[test]
    fn a_steal_adds_what_a_fresh_strike_adds() {
        for (name, v) in [("bell", sync_bell()), ("pad", free_pad())] {
            let mut base = vec![(0usize, Ev::Pedal(true))];
            for i in 0..VOICES {
                base.push((0, Ev::On(24 + i as u8)));
            }
            base.push((at(0.02), Ev::Off(30)));
            assert_same_shape(name, v, &base, at(0.1), at(0.14));
        }
    }

    /// A key struck again while its own note is still ringing under the
    /// pedal: same rule.
    #[test]
    fn a_restrike_under_the_pedal_adds_what_a_fresh_strike_adds() {
        for (name, v) in [("bell", sync_bell()), ("pad", free_pad())] {
            let base = [
                (0usize, Ev::Pedal(true)),
                (0, Ev::On(100)),
                (at(0.05), Ev::Off(100)),
            ];
            assert_same_shape(name, v, &base, at(0.1), at(0.14));
        }
    }

    /// **Eight strikes at sixty milliseconds, pedal down.** A repeat that
    /// allocates rather than re-keys must not stack the pool's output either.
    #[test]
    fn eight_pedalled_repeats_do_not_stack() {
        for (name, v) in [("bell", sync_bell()), ("pad", free_pad())] {
            let fresh = script(v, &[(0, Ev::Pedal(true)), (0, Ev::On(60))], at(0.5));
            let fresh_peak = fresh.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            let mut ev = vec![(0usize, Ev::Pedal(true))];
            for k in 0..8 {
                ev.push((at(k as f32 * 0.060), Ev::On(60)));
                ev.push((at(k as f32 * 0.060 + 0.030), Ev::Off(60)));
            }
            let x = script(v, &ev, at(0.52));
            let peak = x.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!(
                peak <= fresh_peak * 1.585,
                "{name} stacked to {peak} against a fresh strike's {fresh_peak}"
            );
        }
    }

    /// FNV-1a over the samples' bits, so one ulp anywhere is another hash.
    fn fnv(x: &[f32]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for s in x {
            for b in s.to_bits().to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// **The first-strike pin.** One hash per shape of a strike from
    /// silence — the INIT VOICE that is the default, the tine piano that
    /// used to be, a percussive sync patch with feedback, a free-running pad
    /// — so a change meant for CONSECUTIVE strikes cannot quietly retune the
    /// engine on its way past. The piano's hash is the one it has always
    /// had: it lost its name, not its sound.
    #[test]
    #[cfg_attr(
        not(all(target_arch = "aarch64", target_os = "macos")),
        ignore = "the hashes are aarch64 macOS floats"
    )]
    fn a_first_strike_from_silence_is_unchanged() {
        for (name, v, want) in [
            ("INIT VOICE", Voice::default(), 16_651_629_613_891_984_392),
            ("TANGENT EP", Voice::electric_piano(), 15_203_663_575_639_289_799),
            ("SYNC BELL", sync_bell(), 5_675_424_527_636_297_463),
            ("FREE PAD", free_pad(), 4_397_977_957_930_456_023),
        ] {
            let x = script(
                v,
                &[(0, Ev::Pedal(true)), (0, Ev::On(60)), (at(0.15), Ev::Off(60))],
                at(0.25),
            );
            assert_eq!(fnv(&x), want, "{name} first strike moved");
        }
    }

    // ── the LFO across a silence ────────────────────────────────────────

    /// **The factory bank's thirty-two voices**, unpacked from the bytes the
    /// app ships, as the cartridge reader unpacks them. Not through the
    /// reader itself: the keys bench compiles this file by `#[path]` with
    /// only the algorithms and the voice beside it (`tools/keysrig`).
    fn factory_voices() -> Vec<Voice> {
        const BANK: &[u8] = include_bytes!("../../assets/Tangent-01-Tines-and-Boxes.syx");
        BANK[6..6 + 32 * 128]
            .chunks_exact(128)
            .map(|p| Voice::unpack(p.try_into().expect("a packed voice is 128 bytes")))
            .collect()
    }

    /// **The factory voices whose LFO is heard**: a pitch depth the voice's
    /// own sensitivity lets through, or an amplitude depth one of its
    /// operators listens to. Sixteen of the thirty-two, both tremolo pianos
    /// and fourteen of the guitars, every one a sine at a few hertz.
    fn heard_lfo() -> Vec<(String, Voice)> {
        factory_voices()
            .into_iter()
            .filter(|v| {
                (v.lfo_pitch_depth > 0 && v.pitch_mod_sens > 0)
                    || (v.lfo_amp_depth > 0 && v.ops.iter().any(|o| o.amp_mod_sens > 0))
            })
            .map(|v| (v.display_name(), v))
            .collect()
    }

    /// **Every wave the LFO has, each with its key sync on and off**: the
    /// factory's vibraphone piano, its tremolo given a vibrato beside it and
    /// the LFO sped up to 38 Hz, so a sample and hold draws about every
    /// 1,260 frames and a silence's last stretch of a run can hold one. One
    /// of each pair runs its oscillators free, so a strike draws its phases
    /// from the generator the sample and hold draws from.
    fn every_lfo_wave() -> Vec<(String, Voice)> {
        const WAVES: [&str; 6] =
            ["triangle", "saw down", "saw up", "square", "sine", "sample and hold"];
        let base = factory_voices()
            .into_iter()
            .find(|v| v.display_name() == "VIBE KEYS")
            .expect("the factory bank has its vibraphone piano");
        let mut out = Vec::new();
        for (w, wave) in WAVES.into_iter().enumerate() {
            for free in [false, true] {
                let mut v = base;
                v.lfo_wave = w as u8;
                v.lfo_speed = 90;
                v.lfo_pitch_depth = 40;
                v.pitch_mod_sens = 4;
                v.lfo_sync = (w % 2 == 0) != free;
                v.osc_sync = !free;
                let sync = if v.lfo_sync { "on" } else { "off" };
                let osc = if free { ", oscillators free" } else { "" };
                out.push((format!("VIBE KEYS, {wave}, key sync {sync}{osc}"), v));
            }
        }
        out
    }

    /// **Three phrases, each after a silence that retires every voice**: a
    /// chord with a note held by the pedal, a two-note figure, a single
    /// note, on frames no export or device grid would put them on. The
    /// script, the frames the second and third phrases wake the instrument
    /// at, and the length.
    fn three_phrases() -> (Vec<(usize, Ev)>, [usize; 2], usize) {
        let events = vec![
            (101, Ev::On(60)),
            (307, Ev::Pedal(true)),
            (1_733, Ev::On(67)),
            (2_903, Ev::On(72)),
            (9_001, Ev::Off(60)),
            (14_011, Ev::Pedal(false)),
            (15_503, Ev::Off(67)),
            (16_127, Ev::Off(72)),
            (61_007, Ev::On(64)),
            (61_559, Ev::On(71)),
            (69_443, Ev::Off(64)),
            (71_001, Ev::Off(71)),
            (117_013, Ev::On(76)),
            (124_999, Ev::Off(76)),
        ];
        (events, [61_007, 117_013], 160_000)
    }

    /// One event of a script, told.
    fn tell(d: &mut Dx7, e: Ev) {
        match e {
            Ev::On(p) => d.note_on(p, 0.8),
            Ev::Off(p) => d.note_off(p),
            Ev::Pedal(x) => d.set_pedal(x),
            Ev::Bend(x) => d.set_bend(x),
        }
    }

    /// **Mono render of a script, each event told on its own frame**, the
    /// calls cut at every event and at every frame of `cuts` besides; no
    /// cuts is the performance called whole, one call from each event to
    /// the next. With `empty`, a call of no frames goes either side of every
    /// event as well. Answers too whether the instrument had gone quiet at
    /// every frame of `asleep`, so a script whose silences retire nothing
    /// cannot pass for one that tries a silence.
    fn cut_render(
        v: Voice,
        events: &[(usize, Ev)],
        frames: usize,
        cuts: &[usize],
        empty: bool,
        asleep: &[usize],
    ) -> (Vec<f32>, bool) {
        let mut d = Dx7::new(SR);
        d.set_voice(v);
        let mut events = events.to_vec();
        events.sort_by_key(|e| e.0);
        let mut edges: Vec<usize> = events
            .iter()
            .map(|e| e.0)
            .chain(cuts.iter().copied())
            .filter(|&f| f < frames)
            .collect();
        edges.push(frames);
        edges.sort_unstable();
        edges.dedup();
        let mut out = vec![0.0_f32; frames * 2];
        let (mut from, mut next, mut slept) = (0, 0, true);
        for to in edges {
            if asleep.contains(&from) {
                slept &= !d.active();
            }
            while next < events.len() && events[next].0 <= from {
                if empty {
                    d.render(&mut out[from * 2..from * 2], 0, 2);
                }
                tell(&mut d, events[next].1);
                next += 1;
                if empty {
                    d.render(&mut out[from * 2..from * 2], 0, 2);
                }
            }
            if to > from {
                d.render(&mut out[from * 2..to * 2], to - from, 2);
                from = to;
            }
        }
        (out.chunks_exact(2).map(|f| f[0]).collect(), slept)
    }

    /// **The calls a host might make**: a fixed length from frame 0, as a
    /// device buffer, the look-ahead's grain or an export's chunk falls, and
    /// two runs of random lengths from 1 to 700 frames, the second with a
    /// call of no frames either side of every event.
    fn host_cuts(frames: usize, seed: u32) -> Vec<(String, Vec<usize>, bool)> {
        let mut out: Vec<(String, Vec<usize>, bool)> = [1usize, 7, 64, 333, 512]
            .into_iter()
            .map(|k| (format!("{k}-frame calls"), (k..frames).step_by(k).collect(), false))
            .collect();
        let mut x = seed | 1;
        for empty in [false, true] {
            let (mut at, mut cuts) = (0, Vec::new());
            loop {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                at += 1 + (x % 700) as usize;
                if at >= frames {
                    break;
                }
                cuts.push(at);
            }
            let how = if empty { "random cuts and empty calls" } else { "random cuts" };
            out.push((how.to_owned(), cuts, empty));
        }
        out
    }

    /// **A phrase after a silence renders the same called whole or cut
    /// anywhere, its LFO and all.** The instrument was exact under any cut
    /// while it sounded, but its LFO stopped at the end of whichever call
    /// retired its last voice, so the phase the next phrase began at was
    /// the host's choice: an export's 512-frame chunks put it in one place,
    /// a device buffer or the look-ahead's grain in another, calls cut at
    /// every event in a third. A run now ends on a grid of the instrument's
    /// own frames from the note that woke it (`RUN_GRID`), and a call that
    /// retires the last voice between two lines carries the LFO on to the
    /// next, so where the calls fall cannot reach the sound.
    ///
    /// Every factory voice the LFO is heard on and every wave with its key
    /// sync on and off, through three phrases and two silences that retire
    /// every voice, rendered whole and at 1, 7, 64, 333 and 512-frame calls
    /// and two runs of random cuts, one with empty calls: the same to the
    /// bit. Bits, not a floor: an LFO a frame out is a pitch a frame out,
    /// and nothing about a cut should be audible at any level.
    #[test]
    fn a_phrase_after_a_silence_renders_the_same_called_whole_or_cut_anywhere() {
        let (events, wakes, frames) = three_phrases();
        let heard = heard_lfo();
        assert!(heard.len() >= 8, "the factory bank's LFO voices went missing: {}", heard.len());
        let mut moved = Vec::new();
        for (i, (name, v)) in heard.into_iter().chain(every_lfo_wave()).enumerate() {
            let (whole, slept) = cut_render(v, &events, frames, &[], false, &wakes);
            assert!(slept, "{name} still sounded when a phrase began, so no silence was tried");
            let peak = whole.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.01, "{name} is silent: {peak}");
            for (how, cuts, empty) in host_cuts(frames, 0x2545_f491 ^ i as u32) {
                let (got, _) = cut_render(v, &events, frames, &cuts, empty, &[]);
                let first = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits());
                if let Some(first) = first {
                    let worst =
                        whole.iter().zip(&got).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                    let db = 20.0 * (worst / peak).log10();
                    moved.push(format!("{name}, {how}: from frame {first}, {db:.1} dB re peak"));
                }
            }
        }
        let moved = moved.join("\n");
        assert!(moved.is_empty(), "the render depends on where its calls fall:\n{moved}");
    }

    /// **In an export's chunks the instrument renders what it did, its LFO
    /// and all.** An export calls it 512 frames at a time from its start;
    /// with every event told on the head of its chunk, every run starts on
    /// a chunk's head, its lines are chunk ends, and a chunk end is where
    /// the last voice was always retired and the LFO always stopped. The
    /// three phrases with each event moved to the head of its chunk, every
    /// voice of both sets, hashed: the values the instrument rendered before
    /// its run had a grid. None of the release goldens strikes a voice whose
    /// LFO is heard, so this is the pin that says such an export of one is
    /// the file it was.
    #[test]
    #[cfg_attr(
        not(all(target_arch = "aarch64", target_os = "macos")),
        ignore = "the hashes are aarch64 macOS floats"
    )]
    fn a_render_in_an_exports_chunks_is_the_one_it_was() {
        const CHUNK: usize = 512;
        let (events, _, frames) = three_phrases();
        let headed: Vec<(usize, Ev)> =
            events.iter().map(|&(f, e)| (f / CHUNK * CHUNK, e)).collect();
        let frames = frames / CHUNK * CHUNK;
        let chunks: Vec<usize> = (CHUNK..frames).step_by(CHUNK).collect();
        let moved: Vec<String> = [
            ("the factory voices whose LFO is heard", heard_lfo(), 2_993_835_644_951_626_885),
            ("every wave, key sync on and off", every_lfo_wave(), 2_536_928_010_614_568_686),
        ]
        .into_iter()
        .filter_map(|(set, voices, want)| {
            let all: Vec<f32> = voices
                .iter()
                .flat_map(|(_, v)| cut_render(*v, &headed, frames, &chunks, false, &[]).0)
                .collect();
            let got = fnv(&all);
            (got != want).then(|| format!("{set}: {got}, where it was {want}"))
        })
        .collect();
        assert!(moved.is_empty(), "an export's chunks render another file: {moved:#?}");
    }

    /// **A sample and hold that falls due while the LFO is carried on to
    /// the run's line draws there**, as the same frames called whole draw
    /// it inside the call. The generator it draws from is the one free
    /// oscillators take their phases from, so a draw skipped or doubled in
    /// the carry moves every strike after it, not the LFO alone, and the
    /// phrases above happen never to put a draw in a carry.
    ///
    /// So one is found: the fast sample and hold with its oscillators free,
    /// a note let go at the first of a sweep of frames from 8,000 whose
    /// retiring call, at 1-frame calls, wraps the LFO in the carry and not
    /// in the frame it renders. Then a second note after the silence, the
    /// performance rendered whole and at 1, 7, 64, 333 and 512-frame calls
    /// and at random cuts: the same to the bit.
    #[test]
    fn a_sample_and_hold_due_in_the_carry_draws_there() {
        let (name, v) = every_lfo_wave()
            .into_iter()
            .find(|(n, _)| n.contains("sample and hold") && n.contains("free"))
            .expect("a free-running sample and hold");
        let release = (8_000..10_600).step_by(37).find(|&off| {
            let mut d = Dx7::new(SR);
            d.set_voice(v);
            d.note_on(64, 0.8);
            for frame in 0..off + SR as usize {
                if frame == off {
                    d.note_off(64);
                }
                let (phase, step) = (d.lfo_phase, d.lfo_step);
                d.render(&mut [0.0_f32; 2], 1, 2);
                if !d.active() {
                    // At most one wrap in a call this short: it fell in the
                    // carry when the phase came back below where it began
                    // and the frame's own step had not taken it past 1.
                    return d.lfo_phase < phase && phase + step < 1.0;
                }
            }
            false
        });
        let off = release.expect("no release in the sweep puts a draw in the carry");
        let again = off + 40_000;
        let events = [
            (0, Ev::On(64)),
            (off, Ev::Off(64)),
            (again, Ev::On(67)),
            (again + 5_000, Ev::Off(67)),
        ];
        let frames = off + 70_000;
        let (whole, slept) = cut_render(v, &events, frames, &[], false, &[again]);
        assert!(slept, "{name} still sounded when the second note came");
        for (how, cuts, empty) in host_cuts(frames, 0x6c8e_9cf5) {
            let (got, _) = cut_render(v, &events, frames, &cuts, empty, &[]);
            let first = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(first, None, "{name}, let go at {off}, {how}: it moved from that frame");
        }
    }

    /// **A note still retires at the end of the call it finishes in, and
    /// `active` says so there.** Only the LFO waits for the run's line
    /// (`RUN_GRID`): the engine parks a lane, rests it and ends an audition
    /// by `active`, and those answers come call by call as they always did,
    /// so the LFO's grid moves no lane's rest. The three phrases in 64-frame
    /// calls: after every call the instrument is active exactly while a note
    /// is not through, and at least one silence begins off its run's grid,
    /// where the LFO is carried on to the line.
    #[test]
    fn a_note_still_retires_with_the_call_it_finishes_in() {
        const CALL: usize = 64;
        let (events, _, frames) = three_phrases();
        let (name, v) = heard_lfo().into_iter().next().expect("a factory voice whose LFO is heard");
        let mut d = Dx7::new(SR);
        d.set_voice(v);
        let (mut next, mut woke, mut off_grid) = (0, None, 0);
        for start in (0..frames).step_by(CALL) {
            while next < events.len() && events[next].0 < start + CALL {
                if !d.active() && woke.is_none() {
                    woke = Some(start);
                }
                tell(&mut d, events[next].1);
                next += 1;
            }
            d.render(&mut [0.0_f32; CALL * 2], CALL, 2);
            let keyed = d.notes.iter().any(|n| !n.through());
            assert_eq!(d.active(), keyed, "{name}: after the call ending at {}", start + CALL);
            if !d.active() {
                if let Some(w) = woke.take() {
                    off_grid += usize::from((start + CALL - w) % RUN_GRID != 0);
                }
            }
        }
        assert!(off_grid > 0, "{name}: every silence began on its run's grid, so no carry ran");
    }

    // ── the pitch wheel ─────────────────────────────────────────────────

    /// A wheel's 14-bit message as `set_bend` is handed it: the arithmetic
    /// the renderer reads a `Control::PITCH_BEND` by, the Analog's and the
    /// sampler's own.
    fn wheel(value: u16) -> f32 {
        (f32::from(value.min(16383)) - 8192.0) / 8192.0
    }

    /// **A patch that holds still to be measured**, built on the INIT
    /// VOICE: every operator in tune (detune at none), no keyboard level or
    /// rate scaling, no velocity, a flat pitch envelope and no LFO, so what
    /// moves the pitch is the wheel alone and a note played two keys up is
    /// the same patch at that pitch, level for level.
    fn steady(name: &str, edit: impl FnOnce(&mut Voice)) -> (String, Voice) {
        let mut v = Voice::init();
        edit(&mut v);
        (name.to_owned(), v)
    }

    /// The three patches the wheel is measured on: the INIT VOICE's sine (a
    /// carrier at ratio 1); two modulated pairs, ratios 1 by 3 and 2 by 5,
    /// so carriers AND modulators sit off 1.0 and a modulator left behind
    /// by the wheel is a different spectrum; and a fed-back operator, whose
    /// loop reads its own last two samples.
    fn steady_patches() -> Vec<(String, Voice)> {
        vec![
            steady("INIT VOICE", |_| {}),
            steady("TWO PAIRS", |v| {
                v.algorithm = 4; // 5: 6>5, 4>3, 2>1
                v.ops[0].output_level = 99;
                v.ops[1].output_level = 78;
                v.ops[1].coarse = 3;
                v.ops[2].output_level = 90;
                v.ops[2].coarse = 2;
                v.ops[3].output_level = 72;
                v.ops[3].coarse = 5;
            }),
            steady("FED BACK", |v| {
                v.algorithm = 31; // 32: six carriers, feedback on 6
                v.feedback = 6;
                v.ops[0].output_level = 0;
                v.ops[5].output_level = 99;
            }),
        ]
    }

    /// Normalised correlation of `x` with itself `lag` frames on.
    fn corr(x: &[f32], lag: usize) -> f64 {
        let n = x.len() - lag;
        let (mut xy, mut xx, mut yy) = (0.0_f64, 0.0_f64, 0.0_f64);
        for i in 0..n {
            let (a, b) = (f64::from(x[i]), f64::from(x[i + lag]));
            xy += a * b;
            xx += a * a;
            yy += b * b;
        }
        xy / (xx * yy).sqrt().max(1e-30)
    }

    /// The best-correlated lag in `lo..=hi`, refined by a parabola through
    /// it and its two neighbours.
    fn peak_lag(x: &[f32], lo: usize, hi: usize) -> f64 {
        let (mut best, mut top) = (lo, f64::MIN);
        for lag in lo..=hi {
            let c = corr(x, lag);
            if c > top {
                (best, top) = (lag, c);
            }
        }
        let (a, c) = (corr(x, best - 1), corr(x, best + 1));
        let den = a - 2.0 * top + c;
        best as f64 + if den.abs() > 1e-12 { 0.5 * (a - c) / den } else { 0.0 }
    }

    /// **The pitch of a steady note, in hertz**, by autocorrelation: its
    /// period found within a third of an octave of `guess`, then measured
    /// across as many whole periods as half the window holds, so a
    /// fraction of a frame of error is shared among fifty of them.
    fn pitch_of(x: &[f32], guess: f64) -> f64 {
        let t = f64::from(SR) / guess;
        let one = peak_lag(x, (t * 0.75) as usize, (t * 1.33) as usize);
        let periods = ((x.len() / 2) as f64 / one).floor();
        let span = periods * one;
        let many = peak_lag(x, (span - one / 3.0) as usize, (span + one / 3.0) as usize);
        f64::from(SR) * periods / many
    }

    /// **The shape of a spectrum**: the magnitudes of the first 4,096 frames
    /// under a Hann window, every bin up to a quarter of the rate, scaled to
    /// unit length so two notes compare by shape and not by level.
    fn shape(x: &[f32]) -> Vec<f64> {
        const N: usize = 4096;
        let tau = std::f64::consts::TAU;
        let turn: Vec<(f64, f64)> =
            (0..N).map(|m| (tau * m as f64 / N as f64).sin_cos()).collect();
        let w: Vec<f64> = (0..N)
            .map(|i| f64::from(x[i]) * (0.5 - 0.5 * (tau * i as f64 / N as f64).cos()))
            .collect();
        let mut mag: Vec<f64> = (1..N / 4)
            .map(|k| {
                let (mut re, mut im) = (0.0_f64, 0.0_f64);
                for (i, s) in w.iter().enumerate() {
                    let (sin, cos) = turn[(k * i) % N];
                    re += s * cos;
                    im -= s * sin;
                }
                (re * re + im * im).sqrt()
            })
            .collect();
        let len = mag.iter().map(|m| m * m).sum::<f64>().sqrt().max(1e-30);
        for m in &mut mag {
            *m /= len;
        }
        mag
    }

    /// How far apart two shapes are, in dB: the length of their difference.
    /// Two unit vectors at right angles, nothing in common, are +3 dB.
    fn shape_gap_db(a: &[f64], b: &[f64]) -> f64 {
        let d = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>().sqrt();
        20.0 * d.max(1e-12).log10()
    }

    /// **The wheel at rest is the DX7 it was, to the bit.** A held chord
    /// and its release, rendered on every factory voice whose LFO is heard,
    /// every LFO wave, the INIT VOICE and the tine piano: the hashes are
    /// the ones the instrument rendered before it had a wheel, taken from
    /// the code at 9ba392c7 with this same script. Then the same chord with
    /// the wheel told centre before the first key, under the held chord,
    /// on the frame the keys come up and in the release: not a bit moves.
    /// Bits, because the rest state is a promise to every export and every
    /// render golden made before the wheel arrived, not a level to stay
    /// under.
    ///
    /// Revert checks performed: the wheel's multiplier written with the
    /// reciprocal, `* (1.0 / 12.0)` for `/ 12.0`, failed on "the factory
    /// voices whose LFO is heard: the wheel's arrival moved the instrument
    /// at rest" (a one-ulp change on every LFO voice); centre read half a
    /// 14-bit step high in `set_bend` failed on "a wheel told centre moved
    /// the render from sample Some(101)", the chord's first strike; both put
    /// back, it passes.
    #[test]
    fn a_wheel_at_rest_is_the_dx7_it_was() {
        let chord = vec![
            (100usize, Ev::On(48)),
            (100, Ev::On(60)),
            (160, Ev::On(64)),
            (220, Ev::On(67)),
            (280, Ev::On(71)),
            (24_000, Ev::Off(48)),
            (24_000, Ev::Off(60)),
            (24_000, Ev::Off(64)),
            (24_000, Ev::Off(67)),
            (24_000, Ev::Off(71)),
        ];
        let mut centred = chord.clone();
        for f in [0, 5_000, 12_345, 24_000, 30_000] {
            centred.push((f, Ev::Bend(wheel(8192))));
        }
        const FRAMES: usize = 40_000;
        let sets: Vec<(&str, Vec<Voice>, u64)> = vec![
            ("the INIT VOICE and the tine piano", vec![Voice::default(), Voice::electric_piano()], 5_469_547_066_245_375_940),
            ("the factory voices whose LFO is heard", heard_lfo().into_iter().map(|(_, v)| v).collect(), 1_985_826_738_914_005_991),
            ("every wave, key sync on and off", every_lfo_wave().into_iter().map(|(_, v)| v).collect(), 2_321_477_806_276_331_101),
        ];
        for (set, voices, before) in sets {
            let mut never = Vec::new();
            let mut centre = Vec::new();
            for v in &voices {
                never.extend(cut_render(*v, &chord, FRAMES, &[], false, &[]).0);
                centre.extend(cut_render(*v, &centred, FRAMES, &[], false, &[]).0);
            }
            let first = never.iter().zip(&centre).position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(first, None, "{set}: a wheel told centre moved the render from sample {first:?}");
            // The hashes are aarch64 macOS floats, as every hash pin here is;
            // the bit-for-bit comparison above holds everywhere.
            if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
                assert_eq!(fnv(&never), before, "{set}: the wheel's arrival moved the instrument at rest");
                assert_eq!(fnv(&centre), before, "{set}: a wheel told centre moved the instrument");
            }
        }
    }

    /// **The wheel bends the DX7 by its range: two semitones either way.**
    /// Three patches, a key held, the wheel moved after the note has
    /// settled: full up, full down and half up, each measured against the
    /// same note unbent by autocorrelation over 0.4 seconds, the interval
    /// within 5 cents of +200, -200 and +100.
    ///
    /// **And it bends the PITCH, not the timbre.** Every operator has to
    /// move by the same ratio, modulators as much as carriers, or the bent
    /// note is another patch: so its spectrum's shape is held to that of
    /// the key PLAYED at the bent pitch, within -40 dB (the difference
    /// vector a hundredth of either spectrum's length). That comparison is
    /// only fair because these patches scale nothing by key: keyboard level
    /// and rate scaling follow the KEY on the hardware too, so a key played
    /// two up may rightly differ from one bent two up on a patch that uses
    /// them, and that difference is not the wheel's. The fed-back patch
    /// is held to the same: its loop reads its last two samples, and that
    /// is the same arithmetic at the same pitch either way.
    ///
    /// Revert checks performed: the wheel given to the carriers alone, the
    /// modulators left at the unbent pitch, failed on TWO PAIRS at +69.7,
    /// -56.4 and +33.8 cents with its shape -1.8 dB from the played key
    /// (the sine and the fed-back patch, all carriers, passed, as they
    /// should); the range set to one semitone failed every patch at +100,
    /// -100 and +50 cents; both put back, it passes, worst shape -61 dB.
    #[test]
    fn the_wheel_bends_the_dx7_by_its_range() {
        const KEY: u8 = 60;
        let moved = at(0.1);
        let (from, to) = (at(0.2), at(0.6));
        let hz = |key: f32| 440.0 * 2.0_f64.powf((f64::from(key) - 69.0) / 12.0);
        let mut report = Vec::new();
        let mut failed = Vec::new();
        for (name, v) in steady_patches() {
            let plain = script(v, &[(0, Ev::On(KEY))], to);
            let f0 = pitch_of(&plain[from..to], hz(f32::from(KEY)));
            for (what, value, cents, played) in
                [("full up", 16383_u16, 200.0, KEY + 2), ("full down", 0, -200.0, KEY - 2), ("half up", 12288, 100.0, KEY + 1)]
            {
                let bent = script(v, &[(0, Ev::On(KEY)), (moved, Ev::Bend(wheel(value)))], to);
                let f = pitch_of(&bent[from..to], hz(f32::from(KEY)) * 2.0_f64.powf(cents / 1200.0));
                let got = 1200.0 * (f / f0).log2();
                let there = script(v, &[(0, Ev::On(played))], to);
                let gap = shape_gap_db(&shape(&bent[from..]), &shape(&there[from..]));
                report.push(format!("{name}, {what}: {got:+.3} cents, shape {gap:.1} dB from key {played}"));
                if (got - cents).abs() > 5.0 || gap > -40.0 {
                    failed.push(format!("{name}, {what}: {got:+.3} cents (want {cents:+}), shape {gap:.1} dB from key {played}"));
                }
            }
        }
        eprintln!("{}", report.join("\n"));
        assert!(failed.is_empty(), "the wheel did not bend by its range, or bent the timbre:\n{}", failed.join("\n"));
    }

    /// **A wheel swept across its travel is a glide, not a staircase.**
    /// The wheel at the bottom before the key goes down, then up to the top
    /// in 200 ms: as 14-bit messages one a millisecond, about the wire's
    /// own rate, and as a keyboard that sends seven bits, 128 messages at
    /// 75-frame gaps. Measured frame by frame, one frame a call, over the
    /// sweep and 50 ms after it, on a sine and on the two modulated pairs:
    ///
    /// * the waveform takes no step from one sample to the next larger than
    ///   1.25 times the unbent note's own largest over the same frames (the
    ///   top of the sweep is 2^(2/12), 1.12 times the frequency, so a
    ///   sine's steepest step grows by that and no more);
    /// * the pitch, read off OP1's phase advance frame by frame, moves in
    ///   no one frame by more than twice what the sweep moves it per frame
    ///   on average. That is the staircase test: OP1's phase runs on
    ///   whatever the wheel does, so a stepped wheel puts no step in the
    ///   waveform for the first check to see, only in the pitch, a whole
    ///   message's worth (2 cents at 14 bits, 3.1 at seven) in one frame;
    /// * and the glide arrives: 50 ms after the last message the pitch is
    ///   the wheel's within half a cent.
    ///
    /// Revert check performed: `set_bend` taking the wheel at once, no
    /// glide, failed on the largest one-frame pitch move, 48.8 times the
    /// sweep's mean at 14 bits and 75.8 times at seven (a whole message in
    /// one frame), while the sample-step check stayed at 1.12 times, as
    /// the second point says it must; put back, it passes at 1.33 times.
    #[test]
    fn a_wheel_sweep_is_a_glide_and_not_a_staircase() {
        // A5, so a frame's phase advance is long against the phase's own
        // float step and the pitch reads clean to a few thousandths of a
        // cent per frame.
        const KEY: u8 = 81;
        let start = at(0.1);
        let len = ms(200.0);
        let end = start + len + ms(50.0);
        let tau = f64::from(std::f32::consts::TAU);
        // Mono samples and OP1's phase advance, frame by frame.
        let run = |v: Voice, wheel_at: &[(usize, u16)]| -> (Vec<f32>, Vec<f64>) {
            let mut d = Dx7::new(SR);
            d.set_voice(v);
            let (mut out, mut adv) = (Vec::with_capacity(end), Vec::with_capacity(end));
            let mut next = 0;
            for f in 0..end {
                while next < wheel_at.len() && wheel_at[next].0 == f {
                    d.set_bend(wheel(wheel_at[next].1));
                    next += 1;
                }
                if f == 0 {
                    d.note_on(KEY, 0.8);
                }
                let slot = d.notes.iter().position(|n| n.on).expect("the key is held");
                let before = f64::from(d.notes[slot].phase[0]);
                let mut frame = [0.0_f32; 2];
                d.render(&mut frame, 1, 2);
                let mut a = f64::from(d.notes[slot].phase[0]) - before;
                if a < 0.0 {
                    a += tau;
                }
                out.push(frame[0]);
                adv.push(a);
            }
            (out, adv)
        };
        let fourteen: Vec<(usize, u16)> = std::iter::once((0, 0))
            .chain((0..200).map(|k| (start + k * len / 200, (k * 16383 / 199) as u16)))
            .collect();
        let seven: Vec<(usize, u16)> = std::iter::once((0, 0))
            .chain((0..128).map(|k| (start + k * len / 128, (k as u16) << 7)))
            .collect();
        let mut report = Vec::new();
        let mut failed = Vec::new();
        for (name, v) in steady_patches().into_iter().take(2) {
            let (plain, plain_adv) = run(v, &[]);
            let plain_step = d1(&plain, start, end);
            let rest = plain_adv[end - 1];
            for (how, sweep) in [("14-bit, one a millisecond", &fourteen), ("seven bits", &seven)] {
                let (x, adv) = run(v, sweep);
                let step = d1(&x, start, end);
                let cents: Vec<f64> = adv.iter().map(|a| 1200.0 * (a / rest).log2()).collect();
                let travel = (cents[end - 1] - cents[start - 1]) / len as f64;
                let jump = (start..end).fold(0.0_f64, |m, f| m.max((cents[f] - cents[f - 1]).abs()));
                let top = f64::from(wheel(sweep[sweep.len() - 1].1)) * 200.0;
                let landed = cents[end - 1] - top;
                report.push(format!(
                    "{name}, {how}: largest sample step {:.3}x the unbent note's, largest one-frame pitch move \
                     {:.2}x the sweep's mean ({jump:.4} cents), {landed:+.4} cents from the wheel at the end",
                    step / plain_step,
                    jump / travel
                ));
                if step > plain_step * 1.25 || jump > travel * 2.0 || landed.abs() > 0.5 {
                    failed.push(report.last().cloned().unwrap_or_default());
                }
            }
        }
        eprintln!("{}", report.join("\n"));
        assert!(failed.is_empty(), "the sweep is a staircase or a click:\n{}", failed.join("\n"));
    }

    /// **A bend renders the same called whole or cut anywhere**, its glide
    /// and the LFO beside it, as every other thing the instrument is told
    /// does (`a_phrase_after_a_silence_renders_the_same_called_whole_or_cut_anywhere`).
    /// The glide moves frame by frame inside the render, so where the calls
    /// fall must not reach it: not inside a sweep, not when the wheel is
    /// told on a key's frame, not when it is told in a silence (where it is
    /// taken at once), and not when the last voice retires mid-glide and
    /// the run is carried on to its line (`RUN_GRID`), where the glide has
    /// to run on with the LFO or the next phrase after the silence starts
    /// at another pitch.
    ///
    /// Two scripts: the three phrases with the wheel swept, parked, told in
    /// the silences and on a strike, on every voice of both LFO sets; and a
    /// sine let go as a four-semitone glide begins, its fast release
    /// retiring it long before the glide lands, then a second note after a
    /// silence with nothing told between. Rendered whole and at 1, 7, 64,
    /// 333 and 512-frame calls and two runs of random cuts, one with empty
    /// calls: the same to the bit. And the wheel is heard: every render
    /// differs from the same script without it.
    ///
    /// Revert check performed: the glide left out of the carry to the
    /// run's line failed on the sine let go mid-glide at five of the seven
    /// cuts (from frame 30001, the second note, up to -0.4 dB re peak) and
    /// on two factory voices from frame 117014, the third phrase; put back,
    /// it passes.
    #[test]
    fn a_bend_renders_the_same_called_whole_or_cut_anywhere() {
        let (phrases, wakes, frames) = three_phrases();
        let mut swept = Vec::new();
        // Up from centre across the first chord, then down past it.
        for k in 0..100 {
            swept.push((3_000 + k * 50, Ev::Bend(wheel(8192 + (k as u16) * 81))));
        }
        for k in 0..40 {
            swept.push((10_000 + k * 50, Ev::Bend(wheel(16_291 - (k as u16) * 300))));
        }
        // Told as the first phrase's last key comes up: a glide into its
        // release. Then once in the silence, taken at once.
        swept.push((16_127, Ev::Bend(wheel(0))));
        swept.push((40_000, Ev::Bend(wheel(12_000))));
        // On the second phrase's first strike, ahead of it as the renderer
        // tells it, and under it.
        swept.push((61_007, Ev::Bend(wheel(4_000))));
        swept.push((65_432, Ev::Bend(wheel(9_999))));
        // As its last key comes up, and nothing in the silence after.
        swept.push((71_001, Ev::Bend(wheel(16_383))));
        // Home under the third.
        swept.push((120_000, Ev::Bend(wheel(8192))));
        let mut bent = phrases.clone();
        bent.extend(swept);
        bent.sort_by_key(|e| e.0);

        let sine = steady_patches().remove(0).1;
        let glide_off = 10_000;
        let again = 30_000;
        let retired = vec![
            (0usize, Ev::On(69)),
            (2_000, Ev::Bend(wheel(16_383))),
            (glide_off, Ev::Bend(wheel(0))),
            (glide_off, Ev::Off(69)),
            (again, Ev::On(72)),
            (again + 8_000, Ev::Off(72)),
        ];
        let plain_retired: Vec<(usize, Ev)> =
            retired.iter().copied().filter(|e| !matches!(e.1, Ev::Bend(_))).collect();

        let mut cases: Vec<(String, Voice, &[(usize, Ev)], &[(usize, Ev)], usize, Vec<usize>)> = heard_lfo()
            .into_iter()
            .chain(every_lfo_wave())
            .map(|(name, v)| (name, v, bent.as_slice(), phrases.as_slice(), frames, wakes.to_vec()))
            .collect();
        cases.push(("a sine let go mid-glide".to_owned(), sine, &retired, &plain_retired, 50_000, vec![again]));

        let mut moved = Vec::new();
        for (i, (name, v, script, plain, frames, wakes)) in cases.into_iter().enumerate() {
            let (whole, slept) = cut_render(v, script, frames, &[], false, &wakes);
            assert!(slept, "{name} still sounded when a phrase began, so no silence was tried");
            let (unbent, _) = cut_render(v, plain, frames, &[], false, &[]);
            assert!(
                whole.iter().zip(&unbent).any(|(a, b)| a.to_bits() != b.to_bits()),
                "{name}: the wheel changed nothing, so nothing was tried"
            );
            let peak = whole.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            for (how, cuts, empty) in host_cuts(frames, 0x5bd1_e995 ^ i as u32) {
                let (got, _) = cut_render(v, script, frames, &cuts, empty, &[]);
                let first = whole.iter().zip(&got).position(|(a, b)| a.to_bits() != b.to_bits());
                if let Some(first) = first {
                    let worst = whole.iter().zip(&got).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                    let db = 20.0 * (worst / peak).log10();
                    moved.push(format!("{name}, {how}: from frame {first}, {db:.1} dB re peak"));
                }
            }
        }
        let moved = moved.join("\n");
        assert!(moved.is_empty(), "a bend renders differently by where its calls fall:\n{moved}");
    }
}
