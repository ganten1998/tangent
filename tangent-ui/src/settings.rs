//! Settings persistence — Python-compatible `~/.config/tangent/settings.json`.
//!
//! Parity rules (spec §8):
//! - Literal `Path.home()/.config/tangent/settings.json` on ALL platforms
//!   (do NOT "improve" to dirs::config_dir(); Python hard-codes this).
//! - 13 keys, lowercase `#rrggbb` colors, JSON indent=2.
//! - Any read/parse error => all defaults. Per-key type mismatch => that key's default.
//! - Unknown keys are preserved across load/save (D-UI-5: additive `custom_font_path`).
//! - Write errors silently ignored.

use serde_json::{Map, Value};
use std::path::PathBuf;

/// A solid RGB color stored as in the Python settings file (`#rrggbb`, lowercase).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// What the settings file's shape is, so that a default this app changes can
/// reach somebody who already has the app.
///
/// **The problem this solves is not versioning, it is that a default is a
/// one-shot.** The file is written whole: every key the app knows goes into it
/// on every save, so the first save any user ever makes pins the day's default
/// for every key they never touched, and no later default can ever reach them.
/// Three changes to this app shipped into that hole — two corrections to the
/// recorder's brown and the change that made the app rather than the camera the
/// subject of a recording. The owner asked for the last one four times, was
/// told four times that it was done, and it had never once been true for them.
///
/// A version stamp fixes it properly where a list of superseded values did not:
/// the migration runs ONCE against a file written before the change, and after
/// that the same value chosen deliberately is never touched again. A file with
/// no stamp is version 0 — every file every previous build wrote.
///
/// **21: the insert seats are written as a whole head and a sparse tail** —
/// see `to_map`'s `strip_inserts`. No migration arm: the array is still an
/// array and the tail is an additive key, so a 20 reads here unchanged and a
/// 21 reads on a 20 build with its head intact. The stamp records the shape
/// the file was written in, which is what a stamp is for.
///
/// **22: a MIDI track names a SET of devices and a channel** — see
/// `channel_midi_inputs`. No migration arm, for the reason 21 had none: the
/// new key is additive and sparse, `channel_inputs` still says everything it
/// ever said, and a file with no `channel_midi_inputs` derives one from
/// `channel_inputs` at load whatever its stamp. The bump records the shape.
///
/// **23: the desk is one format-2 `desk` object** (`desk_format`), and the
/// stamp follows the shape rather than the build: it is 23 only when the
/// writer really writes format 2, which [`crate::desk_format::WRITE_V8`]
/// decides. No migration arm, because none is needed: the reader dispatches
/// on the desk's own `format`, never on this number, so a 23 opens here
/// whatever it says and a 22 written by this build is the 22 it always was.
const SETTINGS_VERSION: u64 = if crate::desk_format::WRITE_V8 {
    crate::desk_format::Format::V2.settings_stamp()
} else {
    crate::desk_format::Format::Legacy.settings_stamp()
};

/// **A legacy row's MIDI device set**, and its writer's trim, named here so
/// the frozen migrations and the dense rows below them spell no `recorder`
/// path (`the_historical_migrations_do_not_read_todays_constants`): the set
/// is a type, not a width, and it is the one live item they keep.
type LegacyMidiSel = crate::recorder::MidiInputSel;

fn trim_legacy_sels(sels: &mut Vec<LegacyMidiSel>) {
    crate::recorder::trim_midi_inputs(sels);
}

/// Where a desk channel written before the INPUT STRIPS ended up.
///
/// **The desk grew four input columns where there had been one**, and every
/// array indexed by [`crate::recorder::Strip::index`] moved with it: the
/// colours, the sends, and the bits in the mute and solo masks. Without this a
/// violet backing track comes back on input 2 and a muted click mutes an input
/// nobody has filled — on a file the user was happily using a minute earlier.
///
/// The one input there was becomes the FIRST of the four, which is what it is:
/// `wanted` is input 1 and the extras are inputs 2 upward.
///
/// **The numbers are frozen, and that is the point.** A migration describes a
/// move between two shapes the app HAD, and both of those are history. Reading
/// today's `SLOTS` and `INPUTS` here would mean the move silently redefines
/// itself the next time the desk changes shape — so a file written in the
/// one-input era, opened after some future rework, would be shuffled by a rule
/// that no longer describes anything. See [`V10_SLOTS`].
fn desk_channel_moved(old: usize) -> usize {
    if old <= V10_SLOTS {
        // The slots, then the one input, which keeps its place.
        old
    } else {
        // The backing track, the click, the bus and the master, all pushed
        // along by the inputs that were added in front of them.
        old + V10_INPUTS - 1
    }
}

/// **A strip's switch about its signal**: mute, solo or polarity, each one
/// bit of a row's mask or one flag of a special (`Settings::strip_switch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripSwitch {
    Mute,
    Solo,
    Phase,
}

/// **A desk's strip facts in the legacy strip space** (names and colours 36
/// wide, sends 35, the masks over strip bits): what `Settings::strip_space`
/// joins the rows and the specials into, for the legacy writer and the dense
/// desk (`V22Desk`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct StripSpace {
    pub(crate) names: Vec<String>,
    pub(crate) colors: Vec<i64>,
    pub(crate) sends: Vec<f64>,
    pub(crate) muted: u64,
    pub(crate) soloed: u64,
    pub(crate) phase: u64,
}

/// The desk arrays exactly as the FILE had them, before anything clamps.
///
/// **Because the desk is about to SHRINK, and truncation happens first.**
/// `from_map` read these with `.take(STRIPS + 1)` against the LIVE constant and
/// `shift_remove`d the key on the way past — so nothing over the new length was
/// read, and nothing was left in `extra` either. That is harmless while a desk
/// only ever grows and silently destructive the first time it does not:
/// twelve strips becoming eleven drops the master's colour, its name and its
/// three insert plugins, and hands the master whatever was at the old index 11,
/// which is the effects bus. On the first launch, for every existing user, with
/// the only copy being the file the next save overwrites.
///
/// So the file's own lengths are kept here, the migration renumbers against
/// them, and the clamp into the fixed arrays happens LAST. The caps are a
/// defence against a hand-edited file, not a description of any desk: they are
/// deliberately far larger than any shape this app has had or is planning.
#[derive(Debug, Default)]
struct LegacyDesk {
    colors: Vec<i64>,
    sends: Vec<f64>,
    inserts: Vec<String>,
    names: Vec<String>,
    /// The v11 rack and input trims, read for the migration and then spent:
    /// their instruments live in bays now and their levels in
    /// `channel_gains`, so no `Settings` field carries them any more — a
    /// field that did would be a second copy to disagree.
    plugin_slots: Vec<Option<String>>,
    plugin_gains: Vec<f64>,
    input_gains: Vec<f64>,
    /// **The desk's bays as they STAND when the file names none**: the
    /// default desk's, as the frozen dense table. The migrations that seat
    /// a plugin on a desk whose file staged no bays (`was < 17`'s drumpad,
    /// `was < 18`'s pad move) write here, at the legacy seats they always
    /// wrote; the fold binds whichever table the file ends up with to the
    /// rows' identities, once.
    standing: Vec<String>,
    /// **The strip masks as the file wrote them**, over its own strip space:
    /// staged here with the arrays for their reason, because the migrations
    /// move them by the shape the file had, and only the fold knows where a
    /// bit belongs once the specials have left strip space (W5). Absent is
    /// zero, which is what a file with no such key always meant.
    muted: u64,
    soloed: u64,
    phase: u64,
    /// **The per-row arrays as the file wrote them**, at the frozen width:
    /// see [`DenseRows`]. Folded into `Settings::rows` with the strip arrays.
    rows: DenseRows,
}

/// **A legacy file's per-row arrays, at the frozen V32 width**: the shape
/// every settings file before format 2 spelt its desk in, under the keys it
/// spelt them (`channel_gains`, `strip_to_theory`, the u32 `channel_armed`,
/// the u64 strip masks over rows), and the shape the frozen migrations
/// (`migrate_from`, `migrate_split_desk`) still read and write.
///
/// **Staged, and turned into rows once.** The live desk is
/// [`Settings::rows`], as long as the desk is; this is the legacy reader's
/// scratch, carried beside the strip arrays in [`LegacyDesk`] and folded
/// into rows by [`DenseRows::into_rows`] after the last migration, so no
/// migration ever meets a row past the width it was written for. The legacy
/// writer (tests' fixtures, and the key order a format-2 file keeps) reads
/// the rows back into it with [`DenseRows::of`]. Nothing live reads it.
///
/// Seeded from the shipped rows ([`Default`]), so a key a file does not
/// carry leaves the shipped value: what starting the read from
/// `Settings::default()` always did.
///
/// What the reader always knew about these keys still holds: a channel's
/// INPUT spec (`channel_inputs`) is the authority on its kind and the
/// summary of its MIDI device set (`channel_midi_inputs`, sparse and
/// trimmed of trailing defaults, reconciled against the specs after the
/// migrations); `channel_armed` absent is "never said", not "nothing armed".
#[derive(Debug, Clone)]
struct DenseRows {
    channel_gains: [f64; crate::desk_lift::V32_CHANNELS],
    channel_pans: [f64; crate::desk_lift::V32_CHANNELS],
    channel_inputs: Vec<String>,
    channel_midi_inputs: Vec<LegacyMidiSel>,
    channel_kinds: [u8; crate::desk_lift::V32_CHANNELS],
    channel_icons: [u8; crate::desk_lift::V32_CHANNELS],
    strip_dx7_cartridge: Vec<String>,
    strip_dx7_patch: Vec<usize>,
    strip_keys_patch: Vec<usize>,
    strip_keys_params: Vec<f64>,
    /// The rows' entries of the strip arrays and masks; the specials' are
    /// split off into `Settings::specials` at the fold.
    strip_colors: [i64; crate::desk_lift::V32_CHANNELS],
    strip_names: Vec<String>,
    strip_sends: [f64; crate::desk_lift::V32_CHANNELS],
    strip_muted: u64,
    strip_phase: u64,
    strip_soloed: u64,
    channel_armed: Option<u32>,
    strip_to_theory: Vec<bool>,
    strip_is_folder: Vec<bool>,
    strip_in_folder: Vec<bool>,
    strip_folder_shut: Vec<bool>,
    tracks_added: i64,
}

impl Default for DenseRows {
    fn default() -> Self {
        Self::of(&shipped_rows(), None)
    }
}

impl DenseRows {
    /// **The first legacy-width rows of a desk, dense**, with `armed` as the
    /// arm word (`None`: never said). Rows past the frozen width have no
    /// place in this shape and are not here; the one writer that asks for
    /// this shape is the legacy one, which no production road reaches since
    /// format 2 (`desk_format::WRITE_V8`).
    fn of(rows: &[crate::desk_model::TrackRow], armed: Option<u32>) -> Self {
        use crate::desk_lift::V32_CHANNELS as W;
        let rows = &rows[..rows.len().min(W)];
        let at = |r: usize| rows.get(r);
        let mask = |f: fn(&crate::desk_model::TrackRow) -> bool| {
            rows.iter().enumerate().filter(|(_, row)| f(row)).fold(0u64, |m, (r, _)| m | 1 << r)
        };
        let mut inputs: Vec<String> = rows.iter().map(|r| r.input.clone()).collect();
        while inputs.last().is_some_and(String::is_empty) {
            inputs.pop();
        }
        let mut midi: Vec<LegacyMidiSel> = rows.iter().map(|r| r.midi.clone()).collect();
        trim_legacy_sels(&mut midi);
        let mut names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        while names.last().is_some_and(String::is_empty) {
            names.pop();
        }
        // The legacy rack's stride (`desk_model::V32_KEYS_SPAN`): a dense
        // legacy array is read and written at it whatever the live rack is.
        let mut keys_params = crate::dialogs::keys_params_default_v32(W);
        for (r, row) in rows.iter().enumerate() {
            let span = crate::desk_model::V32_KEYS_SPAN;
            for (i, p) in row.keys.params.iter().take(span).enumerate() {
                keys_params[r * span + i] = *p;
            }
        }
        DenseRows {
            channel_gains: std::array::from_fn(|r| at(r).map_or(1.0, |x| x.gain)),
            channel_pans: std::array::from_fn(|r| at(r).map_or(0.0, |x| x.pan)),
            channel_inputs: inputs,
            channel_midi_inputs: midi,
            channel_kinds: std::array::from_fn(|r| at(r).map_or(0, |x| crate::desk_model::RowKind::byte(x.kind))),
            channel_icons: std::array::from_fn(|r| at(r).map_or(0, |x| x.icon)),
            strip_dx7_cartridge: (0..W).map(|r| at(r).map(|x| x.dx7.cart.clone()).unwrap_or_default()).collect(),
            strip_dx7_patch: (0..W).map(|r| at(r).map_or(0, |x| x.dx7.patch)).collect(),
            strip_keys_patch: (0..W).map(|r| at(r).map_or(0, |x| x.keys.patch)).collect(),
            strip_keys_params: keys_params,
            strip_colors: std::array::from_fn(|r| at(r).map_or(0, |x| x.color)),
            strip_names: names,
            strip_sends: std::array::from_fn(|r| at(r).map_or(0.0, |x| crate::desk_model::fx_send_level(&x.sends))),
            strip_muted: mask(|r| r.mute),
            strip_phase: mask(|r| r.phase),
            strip_soloed: mask(|r| r.solo),
            channel_armed: armed,
            strip_to_theory: (0..W).map(|r| at(r).is_some_and(|x| x.theory)).collect(),
            strip_is_folder: (0..W).map(|r| at(r).is_some_and(|x| x.folder)).collect(),
            strip_in_folder: (0..W).map(|r| at(r).is_some_and(|x| x.in_folder)).collect(),
            strip_folder_shut: (0..W).map(|r| at(r).is_some_and(|x| x.shut)).collect(),
            tracks_added: mask(|r| r.added) as i64,
        }
    }

    /// **These arrays as rows**, the legacy width of them, row r wearing
    /// `ids[r]`. A short array reads as a vacant row's value past its end,
    /// which is what a short array always meant here; nothing is frozen (a
    /// freeze is the document's). The arm word, when said, is applied; the
    /// caller keeps whether it was.
    fn into_rows(self, ids: &[crate::desk_id::TrackId]) -> Vec<crate::desk_model::TrackRow> {
        use crate::desk_model::{Dx7, KeysSel, RowKind, TrackRow, V32_KEYS_SPAN};
        let bit = |mask: u64, r: usize| r < 64 && mask >> r & 1 == 1;
        ids.iter()
            .enumerate()
            .take(crate::desk_lift::V32_CHANNELS)
            .map(|(r, id)| {
                let mut row = TrackRow::vacant(*id);
                row.kind = RowKind::from_byte(self.channel_kinds[r]);
                row.added = bit(self.tracks_added as u64, r);
                row.icon = self.channel_icons[r];
                row.name = self.strip_names.get(r).cloned().unwrap_or_default();
                row.color = self.strip_colors[r];
                row.gain = self.channel_gains[r];
                row.pan = self.channel_pans[r];
                row.input = self.channel_inputs.get(r).cloned().unwrap_or_default();
                row.midi = self.channel_midi_inputs.get(r).cloned().unwrap_or(LegacyMidiSel::EVERYTHING);
                row.mute = bit(self.strip_muted, r);
                row.solo = bit(self.strip_soloed, r);
                row.phase = bit(self.strip_phase, r);
                row.arm = self.channel_armed.is_some_and(|m| bit(u64::from(m), r));
                row.theory = self.strip_to_theory.get(r).copied().unwrap_or(false);
                row.folder = self.strip_is_folder.get(r).copied().unwrap_or(false);
                row.in_folder = self.strip_in_folder.get(r).copied().unwrap_or(false);
                row.shut = self.strip_folder_shut.get(r).copied().unwrap_or(false);
                crate::desk_model::set_fx_send_level(&mut row.sends, self.strip_sends[r]);
                row.dx7 = Dx7 {
                    cart: self.strip_dx7_cartridge.get(r).cloned().unwrap_or_default(),
                    patch: self.strip_dx7_patch.get(r).copied().unwrap_or(0),
                };
                let mut keys = KeysSel {
                    patch: self.strip_keys_patch.get(r).copied().unwrap_or(0),
                    ..KeysSel::default()
                };
                // A legacy row is the head of a live one (V32_KEYS_SPAN).
                if let Some(p) = self.strip_keys_params.get(r * V32_KEYS_SPAN..(r + 1) * V32_KEYS_SPAN) {
                    keys.params[..V32_KEYS_SPAN].copy_from_slice(p);
                }
                row.keys = keys;
                row
            })
            .collect()
    }

    /// **The rows' strip facts joined with the specials' in the legacy STRIP
    /// SPACE** (`desk_legacy::write_specials`, Appendix A): what the legacy
    /// writer spells.
    fn strip_space(&self, specials: &crate::desk_model::Specials) -> StripSpace {
        let mut v = StripSpace {
            names: self.strip_names.clone(),
            colors: self.strip_colors.to_vec(),
            sends: self.strip_sends.to_vec(),
            muted: crate::desk_legacy::strip_mask_of(self.strip_muted, |_| false),
            soloed: crate::desk_legacy::strip_mask_of(self.strip_soloed, |_| false),
            phase: crate::desk_legacy::strip_mask_of(self.strip_phase, |_| false),
        };
        crate::desk_legacy::write_specials(
            specials,
            &mut v.names,
            &mut v.colors,
            &mut v.sends,
            (&mut v.muted, &mut v.soloed, &mut v.phase),
        );
        v
    }

    /// [`Self::strip_space`]'s inverse: legacy strip-space arrays and masks
    /// split onto the rows and the specials. A row or a special an array
    /// does not reach keeps what it had.
    fn set_strip_space(&mut self, specials: &mut crate::desk_model::Specials, v: &StripSpace) {
        use crate::desk_legacy::{read_specials, strip_mask_rows, strip_rows};
        let names = strip_rows(&v.names);
        if self.strip_names.len() < names.len() {
            self.strip_names.resize(names.len(), String::new());
        }
        for (dst, n) in self.strip_names.iter_mut().zip(names) {
            *dst = n;
        }
        for (dst, c) in self.strip_colors.iter_mut().zip(strip_rows(&v.colors)) {
            *dst = c;
        }
        for (dst, x) in self.strip_sends.iter_mut().zip(strip_rows(&v.sends)) {
            *dst = x;
        }
        self.strip_muted = strip_mask_rows(v.muted);
        self.strip_soloed = strip_mask_rows(v.soloed);
        self.strip_phase = strip_mask_rows(v.phase);
        read_specials(specials, &v.names, &v.colors, &v.sends, (v.muted, v.soloed, Some(v.phase)));
    }
}

/// As many channels as a hand-edited file may claim before we stop reading.
const LEGACY_MAX_STRIPS: usize = 64;

/// **Every key the legacy writer spells the desk in**: what a format-2 file
/// carries in its one `desk` object instead. Never written beside a format-2
/// desk, and consumed unread when one is found beside it (see `from_map`).
/// `strip_colors` is the v1 spelling of `strip_colors_v2`, read only by the
/// legacy chain.
const LEGACY_DESK_KEYS: [&str; 29] = [
    "channel_armed",
    "channel_gains",
    "channel_icons",
    "channel_inputs",
    "channel_kinds",
    "channel_midi_inputs",
    "channel_pans",
    "insert_bypass",
    "insert_keys",
    "routes",
    "strip_colors",
    "strip_colors_v2",
    "strip_dx7_cartridge",
    "strip_dx7_patch",
    "strip_folder_shut",
    "strip_in_folder",
    "strip_inserts",
    "strip_inserts_tail",
    "strip_is_folder",
    "strip_keys_params",
    "strip_keys_params8",
    "strip_keys_patch",
    "strip_muted",
    "strip_names",
    "strip_phase",
    "strip_sends",
    "strip_soloed",
    "strip_to_theory",
    "tracks_added",
];

/// **The legacy settings file, exactly as it was**, written once beside it
/// before the first format-2 write replaces it (design 6.7): restoring it
/// hands a release build its desk back whole, because no new build renames
/// or deletes a legacy plugin-state file either.
pub const SETTINGS_BACKUP_NAME: &str = "settings.pre-v23.json";

/// **The global shelf's conversion is owed**, and from which shuffles: a
/// marker in the config dir, written before the first format-2 settings
/// write unless [`SHELF_DONE_NAME`] stands (design 6.6). It stores the SET a
/// load raised (`Settings::shelf_shuffles`) rather than the stamp, because
/// v19, v20 and v24 are raised by the desk's sends length, which the
/// format-2 file no longer has. The host's `convert_global_shelf` reads it
/// and removes it after writing [`SHELF_DONE_NAME`].
pub const SHELF_PENDING_NAME: &str = ".shelf-v23.pending";

/// The global shelf's conversion has run: never write the pending marker
/// again, so a pstate file deleted later never comes back.
pub const SHELF_DONE_NAME: &str = ".shelf-v23";

/// Where a format-2 desk the reader refused is kept, beside the settings
/// file: the first free of this name and `settings.desk-refused-N.json`.
pub const DESK_REFUSED_NAME: &str = "settings.desk-refused.json";

/// **The rows of one desk under another desk's ids**: row r's track
/// `from[r]` becomes `to[r]`, and anything not a track a row of `from`
/// holds stays itself. What a reset uses to put the fresh desk's bays and
/// wiring on the rows' new ids: an id substitution, row for row, never a
/// move between rows.
pub(crate) struct Rekey(std::collections::BTreeMap<crate::desk_id::TrackId, crate::desk_id::TrackId>);

impl Rekey {
    pub(crate) fn node(&self, n: crate::desk_id::Node) -> crate::desk_id::Node {
        match n {
            crate::desk_id::Node::Track(id) => crate::desk_id::Node::Track(self.0.get(&id).copied().unwrap_or(id)),
            other => other,
        }
    }

    pub(crate) fn bay(&self, sb: crate::desk_id::SeatBay) -> crate::desk_id::SeatBay {
        crate::desk_id::SeatBay::new(self.node(sb.seat.node), sb.seat.rack, sb.bay)
    }

    /// **A desk's four identity tables, re-keyed**: its bays, its bypass
    /// flags, its routes and its key edges, each track end taken across and
    /// every special and jack left as it is.
    #[allow(clippy::type_complexity)]
    pub(crate) fn tables(
        &self,
        s: &Settings,
    ) -> (
        std::collections::BTreeMap<crate::desk_id::SeatBay, String>,
        std::collections::BTreeSet<crate::desk_id::SeatBay>,
        crate::routing::Routes,
        crate::routing::KeyEdges,
    ) {
        let plugins = s.plugins.iter().map(|(sb, p)| (self.bay(*sb), p.clone())).collect();
        let bypass = s.bypass.iter().map(|sb| self.bay(*sb)).collect();
        let routes = crate::routing::Routes(
            s.routes
                .0
                .iter()
                .map(|r| crate::routing::Route {
                    from: self.node(r.from),
                    target: match r.target {
                        crate::routing::Target::Node(n) => crate::routing::Target::Node(self.node(n)),
                        hw => hw,
                    },
                    gain: r.gain,
                })
                .collect(),
        );
        let keys = crate::routing::KeyEdges(
            s.insert_keys
                .0
                .iter()
                .map(|k| crate::routing::KeyEdge { seat: self.bay(k.seat), from: self.node(k.from) })
                .collect(),
        );
        (plugins, bypass, routes, keys)
    }
}

/// [`Rekey`] from `from` to `to`, row for row.
pub(crate) fn rekey_rows(from: &[crate::desk_id::TrackId], to: &[crate::desk_id::TrackId]) -> Rekey {
    Rekey(from.iter().copied().zip(to.iter().copied()).collect())
}

/// The first name of the `stem.ext`, `stem-2.ext`, ... ladder nothing
/// stands on yet. `None` after a thousand, which only a folder somebody is
/// filling on purpose reaches.
fn first_free_beside(path: &std::path::Path, stem: &str, ext: &str) -> Option<PathBuf> {
    (1..1_000u32)
        .map(|n| {
            if n == 1 {
                path.with_file_name(format!("{stem}.{ext}"))
            } else {
                path.with_file_name(format!("{stem}-{n}.{ext}"))
            }
        })
        .find(|p| !p.exists())
}

/// **`bytes` at `path`, through a temp file and a rename**, the shape every
/// file this app owns is written in: a crash leaves the old file or the new
/// one, never half of either. `false` when it did not land.
pub(crate) fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// **The one line a desk notice says about what the reader dropped**:
/// how many, and the first few by name. No em dash, it is user copy.
pub(crate) fn dropped_notice(what: &str, dropped: &[crate::desk_format::Dropped]) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    let named: Vec<String> = dropped.iter().take(5).map(ToString::to_string).collect();
    let more = dropped.len().saturating_sub(named.len());
    Some(format!(
        "{what} named {} that no longer exist{}, so {} left out: {}{}.",
        if dropped.len() == 1 { "an entry" } else { "entries" },
        if dropped.len() == 1 { "s" } else { "" },
        if dropped.len() == 1 { "it was" } else { "they were" },
        named.join(", "),
        if more > 0 { format!(" and {more} more") } else { String::new() },
    ))
}

/// The desk's shape at settings_version 10, frozen.
///
/// Every constant a migration needs is written down here as a literal rather
/// than read from `crate::recorder`. The rule is simple and absolute: a
/// migration is about a shape the app used to have, and a shape that has passed
/// cannot be described by a constant that is still moving.
///
/// It has already almost bitten: `was < 11` computed the effects bus's insert
/// slot from `Strip::Fx.index() * INSERTS`, so the moment `Strip` gains or
/// loses a variant, every user upgrading from version 10 would have had their
/// bus reverb put on some other channel.
const V10_SLOTS: usize = 5;
const V10_INPUTS: usize = 4;
/// `SLOTS + INPUTS + 3` as it stood at version 11.
const V11_STRIPS: usize = 12;
/// Insert bays per channel at version 11.
const V11_INSERTS: usize = 3;
/// `Strip::Fx.index()` at version 11: five slots, four inputs, then the backing
/// track and the click before it.
const V11_FX_INDEX: usize = 11;
/// The desk's shape at version 12: eight general channels, then the backing
/// track, the click and the bus. Frozen like everything a migration reads.
const V12_CHANNELS: usize = 8;
const V12_STRIPS: usize = 11;

/// Move every desk array from the one-input layout to this one.
/// Version 12: the instrument/input split dies. Five slots and four inputs
/// become eight general channels; the track, the click, the bus and the
/// master all move down one.
///
/// **An occupancy pass, not a table.** Old generals are walked in order —
/// slots 0..5, then inputs 0..4 — and the OCCUPIED ones (a slot with a plugin,
/// input 0 always, an extra input that was chosen) take the first new indices,
/// so nobody's working channels land after their empty ones. The unoccupied
/// fill what is left in the same order, and the ninth — there are nine old
/// generals and eight new channels — is dropped from the END of the
/// unoccupied, where it can only ever be an empty column.
///
/// A slot's INSTRUMENT moves into bay 1 of its channel, pushing its effects
/// down; a slot that had an instrument and three effects keeps the first two
/// and drops the third — four things do not fit in three bays, and the
/// instrument is the one that cannot be re-chosen from a picker of effects.
///
/// Numbers frozen as [`V12_CHANNELS`]/[`V12_STRIPS`], per the rule the test
/// `the_historical_migrations_do_not_read_todays_constants` enforces.
fn migrate_split_desk(s: &mut Settings, desk: &mut LegacyDesk) {
    const OLD_GENERALS: usize = V10_SLOTS + V10_INPUTS; // 9, at v11
    let get = |v: &Vec<i64>, i: usize| v.get(i).copied().unwrap_or(0);
    let gets = |v: &Vec<String>, i: usize| v.get(i).cloned().unwrap_or_default();
    let getf = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(0.0);

    // ── occupancy ───────────────────────────────────────────────────────────
    // Old general k: k < V10_SLOTS is slot k, else input k - V10_SLOTS.
    let occupied = |k: usize| -> bool {
        if k < V10_SLOTS {
            desk.plugin_slots.get(k).is_some_and(Option::is_some)
        } else {
            let j = k - V10_SLOTS;
            j == 0
                || s.record_extra_inputs
                    .get(j - 1)
                    .is_some_and(|u| !u.is_empty())
        }
    };
    let mut order: Vec<usize> = (0..OLD_GENERALS).filter(|k| occupied(*k)).collect();
    order.extend((0..OLD_GENERALS).filter(|k| !occupied(*k)));
    // old general k -> new channel, or None for the dropped ninth.
    let mut to_new = [None::<usize>; OLD_GENERALS];
    for (new, old) in order.iter().take(V12_CHANNELS).enumerate() {
        to_new[*old] = Some(new);
    }

    // Every desk row, old index -> new index. Track 9->8, click 10->9,
    // fx 11->10, master 12->11.
    let moved = |old: usize| -> Option<usize> {
        if old < OLD_GENERALS {
            to_new[old]
        } else {
            Some(old - 1)
        }
    };

    // ── rebuild the staging vectors at the new shape ────────────────────────
    let mut colors = vec![0i64; V12_STRIPS + 1];
    let mut names = vec![String::new(); V12_STRIPS + 1];
    let mut sends = vec![0.0f64; V12_STRIPS];
    let mut inserts = vec![String::new(); (V12_STRIPS + 1) * V11_INSERTS];
    for old in 0..=OLD_GENERALS + 3 {
        let Some(new) = moved(old) else { continue };
        if new <= V12_STRIPS {
            colors[new] = get(&desk.colors, old);
            names[new] = gets(&desk.names, old);
        }
        if new < V12_STRIPS {
            sends[new] = getf(&desk.sends, old);
        }
        if new <= V12_STRIPS {
            for bay in 0..V11_INSERTS {
                inserts[new * V11_INSERTS + bay] = gets(&desk.inserts, old * V11_INSERTS + bay);
            }
        }
    }

    // ── kinds, gains, and the instrument into bay 1 ─────────────────────────
    let mut kinds = [0u8; V12_CHANNELS];
    let mut gains = [1.0f64; V12_CHANNELS];
    for old in 0..OLD_GENERALS {
        let Some(new) = to_new[old] else { continue };
        if old < V10_SLOTS {
            gains[new] = desk.plugin_gains.get(old).copied().unwrap_or(1.0);
            if let Some(Some(instrument)) = desk.plugin_slots.get(old) {
                kinds[new] = 1;
                // The instrument takes bay 1; the effects shuffle down and the
                // third, if there was one, goes. Silently — the alternative is
                // a dialog about a bay on a desk the user has not seen yet.
                let row = new * V11_INSERTS;
                let (b0, b1) = (inserts[row].clone(), inserts[row + 1].clone());
                inserts[row] = instrument.clone();
                inserts[row + 1] = b0;
                inserts[row + 2] = b1;
            }
            // An empty old slot stays unused: it was a "click to load" column
            // and the plus is exactly that.
        } else {
            let j = old - V10_SLOTS;
            gains[new] = desk.input_gains.get(j).copied().unwrap_or(1.0);
            if occupied(old) {
                kinds[new] = 2;
            }
        }
    }

    // **The default sound survives the upgrade.** Most v11 desks never loaded
    // a VST — the built-in played whenever no slot was filled. That fallback
    // is gone with the slots, so a desk with no instrument anywhere gets the
    // DX7 seeded into its first unused channel, which is the same sound
    // arriving by the new road.
    let any_instrument = kinds
        .iter()
        .enumerate()
        .any(|(n, k)| *k == 1 && !inserts[n * V11_INSERTS].is_empty());
    if !any_instrument {
        if let Some(free) = kinds.iter().position(|k| *k == 0) {
            kinds[free] = 1;
            inserts[free * V11_INSERTS] = crate::dialogs::BUILTIN_PATH.to_owned();
            sends[free] = 1.0;
        }
    }

    // ── masks, by the same map ──────────────────────────────────────────────
    // Types widened with the fields (u64 holds the 32-channel desk's
    // strips); the LOGIC stays this era's, per the frozen-migration rule.
    let move_mask = |mask: u64| -> u64 {
        let mut out = 0u64;
        for old in 0..=OLD_GENERALS + 3 {
            if mask & (1 << old) != 0 {
                if let Some(new) = moved(old) {
                    out |= 1 << new;
                }
            }
        }
        out
    };
    desk.muted = move_mask(desk.muted);
    desk.soloed = move_mask(desk.soloed);

    // The click has a column now and a stored zero is not a choice — nobody
    // could paint a column that did not exist. Amber, distinct from the
    // master's red and the track's violet.
    if colors[9] == 0 {
        colors[9] = 8;
    }

    desk.colors = colors;
    desk.names = names;
    desk.sends = sends;
    desk.inserts = inserts;
    // Copied, not assigned: `kinds`/`gains` are the FROZEN v12 width
    // (`V12_CHANNELS`), and the staged arrays are the frozen V32 width,
    // which is wider. The extra channels keep their defaults; a later
    // migration (`migrate_grow_channels_v19`) is what fills the gap
    // deliberately.
    for (dst, src) in desk.rows.channel_kinds.iter_mut().zip(kinds) {
        *dst = src;
    }
    for (dst, src) in desk.rows.channel_gains.iter_mut().zip(gains) {
        *dst = src;
    }
}

/// v13: **the BACKING strip retires.** The arrangement's lanes carry audio
/// now (see `docs/ARRANGEMENT.md`), so row 8 — the track — leaves every desk
/// array and the click, the bus and the master each step down one. The
/// track's own colour, name, send and inserts go with it; `track_path` and
/// `track_gain` stay as plain settings, because the band's timeline keeps
/// playing the remembered file until the scrubber replaces it.
///
/// Numbers frozen as [`V12_CHANNELS`]/[`V11_INSERTS`], per the rule the test
/// `the_historical_migrations_do_not_read_todays_constants` enforces.
fn migrate_retire_track(s: &mut Settings, desk: &mut LegacyDesk) {
    const TRACK: usize = V12_CHANNELS; // row 8, at v12
    if desk.colors.len() > TRACK {
        desk.colors.remove(TRACK);
    }
    if desk.names.len() > TRACK {
        desk.names.remove(TRACK);
    }
    if desk.sends.len() > TRACK {
        desk.sends.remove(TRACK);
    }
    if desk.inserts.len() > TRACK * V11_INSERTS {
        let end = ((TRACK + 1) * V11_INSERTS).min(desk.inserts.len());
        desk.inserts.drain(TRACK * V11_INSERTS..end);
    }
    // The masks, by the same move: bits below the track keep their place,
    // the track's own bit is dropped, everything above steps down one.
    let move_mask = |mask: u64| -> u64 {
        let keep = mask & ((1 << TRACK) - 1);
        let above = mask >> (TRACK + 1);
        keep | (above << TRACK)
    };
    desk.muted = move_mask(desk.muted);
    desk.soloed = move_mask(desk.soloed);
    // The HOST must shuffle the insert-state sidecar files once — they are
    // named by desk index, and the click's, the bus's and the master's all
    // just moved. A flag rather than doing it here: this crate does not
    // touch the filesystem. Not serialized; it lives exactly one launch.
    s.desk_state_shift_v13 = true;
}

/// v13 -> v14: the DRUM BUS arrives, left of the click — a new row at
/// index 8, so the click, the bus and the master each step UP one. The new
/// row gets defaults; nothing anybody set moves anywhere but up.
fn migrate_add_drums(s: &mut Settings, desk: &mut LegacyDesk) {
    const AT: usize = 8;
    if desk.colors.len() >= AT {
        desk.colors.insert(AT, 0);
    }
    if desk.names.len() >= AT {
        desk.names.insert(AT, String::new());
    }
    if desk.sends.len() >= AT {
        desk.sends.insert(AT, 0.0);
    }
    if desk.inserts.len() >= AT * V11_INSERTS {
        for _ in 0..V11_INSERTS {
            desk.inserts.insert(AT * V11_INSERTS, String::new());
        }
    }
    let move_mask = |mask: u64| -> u64 {
        let keep = mask & ((1 << AT) - 1);
        let above = mask >> AT;
        keep | (above << (AT + 1))
    };
    desk.muted = move_mask(desk.muted);
    desk.soloed = move_mask(desk.soloed);
    // The sidecars named 8, 9, 10 are the click's, the bus's and the
    // master's; the host walks them up one, once.
    s.desk_state_shift_v14 = true;
}

fn migrate_desk_channels(desk: &mut LegacyDesk) {
    // **On the staging arrays**, which are at the file's own length — see
    // `LegacyDesk`. Grown rather than bounds-checked against today's constant:
    // this move pushes rows UP, and a destination past the end of what the file
    // held is a row that has to exist before it can be written.
    let was = V10_SLOTS + 4; // the old `STRIPS`, before the input strips
    let need = desk_channel_moved(was) + 1;
    if desk.colors.len() < need {
        desk.colors.resize(need, 0);
    }
    if desk.sends.len() < need {
        desk.sends.resize(need, 0.0);
    }
    // Highest first, because every channel moves UP: writing low to high would
    // overwrite entries that have not been read yet.
    for old in (V10_SLOTS + 1..=was).rev() {
        let new = desk_channel_moved(old);
        if new == old {
            continue;
        }
        if old < desk.colors.len() && new < desk.colors.len() {
            desk.colors[new] = std::mem::replace(&mut desk.colors[old], 0);
        }
        if old < desk.sends.len() && new < desk.sends.len() {
            desk.sends[new] = std::mem::replace(&mut desk.sends[old], 0.0);
        }
    }
    let move_mask = |mask: u64| {
        let mut out = 0u64;
        for old in 0..=was {
            if mask & (1 << old) != 0 {
                out |= 1 << desk_channel_moved(old);
            }
        }
        out
    };
    desk.muted = move_mask(desk.muted);
    desk.soloed = move_mask(desk.soloed);
}

/// **A pre-lanes project's pad plugins follow their drumpad.**
///
/// Before a drum instrument could load on more than one channel, there was
/// exactly one drumpad and its hundred and twenty-eight pad racks sat right
/// after the master (seat 36 in V32). That block belongs to CHANNEL 0 now,
/// because a per-channel map has to key on something stable and the ordinal
/// among drum lanes moves whenever one is added.
///
/// So a session whose drumpad was on channel 7 would find its per-pad
/// plugins on channel 0's pads — somebody else's kit, or nobody's. This
/// moves them once, on load, before anything reads them.
///
/// **On the lifted V32 desk, at the V32 literals.** It read `STRIPS`,
/// `CHANNELS` and `pad_rack_index`, so the next desk shape would have moved
/// the legacy block it looks for along with everything else. It is part of
/// the legacy read and nothing else; a desk written in the identity format
/// has no legacy block to find.
///
/// It runs on every legacy load and is a no-op for the overwhelming
/// majority: the block is empty unless somebody put a plugin on an
/// individual pad.
fn move_legacy_pad_racks(inserts: &mut Vec<String>) {
    use crate::desk_lift::{v32_pad_seat, PADS, V32_BAYS, V32_CHANNELS, V32_INSERT_SPACE, V32_PAD_BLOCK};
    // Which channel carries the drumpad, by the same sentinel the engine
    // reads, and the LOWEST one, channel 0 included: the question
    // `load_drumpad_doc_beside` asks to place a pre-lanes kit, so the pad
    // plugins and the kit they belong to land on the same lane.
    //
    // **Channel 0 already owns the legacy block; nothing to do.** The search
    // used to start at 1, so a desk with drumpads on channels 0 and 3 (a
    // lanes-era session with two kits) read channel 0's own pad FX as the
    // pre-lanes block and moved them over channel 3's on every load: both
    // kits' per-pad plugins gone, the next save making it permanent.
    let Some(ch) = (0..V32_CHANNELS).find(|c| {
        inserts
            .get(c * V32_BAYS)
            .is_some_and(|p| p == crate::dialogs::DRUMPAD_PATH)
    }) else {
        return;
    };
    if ch == 0 {
        return;
    }
    let legacy = V32_PAD_BLOCK * V32_BAYS;
    let span = PADS * V32_BAYS;
    if inserts.len() < legacy + span
        || inserts[legacy..legacy + span].iter().all(String::is_empty)
    {
        return;
    }
    // **A destination that already holds pad FX is not a pre-lanes file.**
    // Per-lane pad blocks arrived with the lanes, so a pre-lanes desk has
    // nothing past the master's extra rack; one that does was written by a
    // build where the block at 36 was channel 0's own (pad FX left behind
    // when its drumpad was swapped out), and moving it would write over the
    // drum lane's real ones.
    let to = v32_pad_seat(ch, 0) * V32_BAYS;
    if inserts.get(to..to + span).is_some_and(|d| d.iter().any(|p| !p.is_empty())) {
        return;
    }
    // The destination has to exist before anything is written into it.
    if inserts.len() < V32_INSERT_SPACE {
        inserts.resize(V32_INSERT_SPACE, String::new());
    }
    for pad in 0..PADS {
        for bay in 0..V32_BAYS {
            let from = (V32_PAD_BLOCK + pad) * V32_BAYS + bay;
            let to = v32_pad_seat(ch, pad) * V32_BAYS + bay;
            if from == to {
                continue;
            }
            inserts[to] = std::mem::take(&mut inserts[from]);
        }
    }
}

/// Recorder backgrounds this app shipped as defaults before [`SETTINGS_VERSION`]
/// 1, and which are therefore not evidence that anybody chose them.
const V0_RECORDER_BG: [&str; 2] = ["#4a3b2c", "#33271b"];

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `#rrggbb` (case-insensitive) or `#rgb`. Returns None on anything else.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let hex = s.strip_prefix('#')?;
        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self { r, g, b })
            }
            3 => {
                let d = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
                let (r, g, b) = (d(0)?, d(1)?, d(2)?);
                Some(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                })
            }
            _ => None,
        }
    }

    /// Lowercase `#rrggbb`, exactly like `QColor.name()`.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn to_color32(self) -> egui::Color32 {
        egui::Color32::from_rgb(self.r, self.g, self.b)
    }

    pub fn from_color32(c: egui::Color32) -> Self {
        Self::new(c.r(), c.g(), c.b())
    }
}

/// **The legacy file's bypassed bays**: `(seat, bay)` in the frozen V32 seat
/// map, sparse and sorted, as every settings file and document before
/// format 2 wrote them (`insert_bypass`).
///
/// The live desk keeps them by identity (`Settings::bypass`, a set of
/// `SeatBay`), where a flag is the BAY's and so moves with nothing: a
/// reorder, an insert above and a delete elsewhere leave it on its plugin
/// with no remap, which is the one thing the seat-space set had to be
/// carried through by hand. This is the shape on disk, read and written
/// through `desk_legacy::{bay_at, seat_of}` under the desk's row ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BypassBays(pub Vec<(usize, usize)>);

impl BypassBays {
    pub fn to_json(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|(seat, bay)| {
                    let mut m = Map::new();
                    m.insert("seat".into(), Value::from(*seat as i64));
                    m.insert("bay".into(), Value::from(*bay as i64));
                    Value::Object(m)
                })
                .collect(),
        )
    }

    /// Read them back. A malformed entry is skipped rather than failing the
    /// whole list — the forgiveness `KeyEdges::from_json` extends — and
    /// `as_u64` rather than `as_i64` for the reason it gives: a negative
    /// index is malformed, and clamping it to zero would bypass a real
    /// plugin on the first channel.
    pub fn from_json(v: &Value) -> Self {
        let Value::Array(items) = v else {
            return Self::default();
        };
        let mut out = Self::default();
        for it in items {
            let Value::Object(m) = it else { continue };
            let (Some(seat), Some(bay)) = (
                m.get("seat").and_then(Value::as_u64),
                m.get("bay").and_then(Value::as_u64),
            ) else {
                continue;
            };
            // Sorted and once each, as every writer kept it.
            let at = (seat as usize, bay as usize);
            if let Err(i) = out.0.binary_search(&at) {
                out.0.insert(i, at);
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub dark_mode: bool,
    /// **What DARK MODE is painted with, when somebody has said.**
    ///
    /// Every role the app themes, again, and every one optional. Unset means
    /// "derive it", which is what dark mode has always done — the piano swaps
    /// its keys, the mixer darkens its face, the arrangement re-derives its
    /// field. A theme that says nothing here behaves exactly as before.
    ///
    /// Set, it WINS. That is the point: somebody who cares enough to write a
    /// theme should be able to say what every surface looks like in both
    /// modes rather than accept a transform that was designed for the colours
    /// this app shipped with. Keyed by the role name a theme file uses, so
    /// the file format and this map are the same vocabulary.
    pub dark_roles: std::collections::BTreeMap<String, Rgb>,
    /// The app's own background: behind the keyboard, and the ground every
    /// theory module draws on. A theme role since it was the one surface that
    /// had none — two fixed values, one per mode, on all sixteen themes.
    pub background_color: Rgb,
    pub white_key_idle_color: Rgb,
    pub black_key_idle_color: Rgb,
    pub white_key_active_color: Rgb,
    pub black_key_active_color: Rgb,
    pub sustain_color: Rgb,
    /// The cuts between piano keys — a theme role, so a themed keyboard does
    /// not keep the walnut of a desk it no longer matches.
    pub key_separator_color: Rgb,
    // ── theme roles ────────────────────────────────────────────────────────
    // Ten colours that used to be literals in a painter somewhere. They live
    // here because a THEME is a set of values for settings fields (see
    // `crate::theme`), and a colour a theme cannot reach is a colour that
    // makes a theme look half-applied. Defaults are exactly what those
    // literals were, so a settings file written before themes existed looks
    // identical after this change.
    /// Every line the theory modules draw.
    pub theory_line_color: Rgb,
    /// Interval names on the fretboard.
    pub interval_text_color: Rgb,
    /// The six effect dials under the VU strip.
    pub fx_knob_color: Rgb,
    /// The master, which is its own colour on purpose.
    pub master_knob_color: Rgb,
    /// The varispeed dial's face.
    ///
    /// Its own role rather than a shade of `fx_knob_color`, because it is not
    /// one of the six: it is the one control on the band that changes the
    /// PITCH of everything, and a theme has to be able to say so. Ships as
    /// the app's own cream, which is what the owner asked the default to be.
    pub varispeed_color: Rgb,
    /// **The velocity lane's two ends**: the colour a note at 127 wears and
    /// the colour one at 1 does, with every velocity between them on the line.
    ///
    /// Theme roles (`velocity_loud` / `velocity_quiet`), so a theme file can
    /// name both. The drawing side never trusts them blind — see
    /// `midi_editor::velocity_hue`, which pushes whatever it is handed away
    /// from the roll until it can be seen, so a hand-written theme naming two
    /// invisible colours still gets a lane somebody can read.
    pub velocity_loud_color: Rgb,
    pub velocity_quiet_color: Rgb,
    /// The well the timecode and oscilloscope sit in.
    pub meter_bg_color: Rgb,
    /// The oscilloscope trace.
    pub scope_draw_color: Rgb,
    /// Insert-bay strip faces, mixer and arrangement alike.
    pub fx_strip_color: Rgb,
    /// The input chip under a channel.
    pub input_chip_color: Rgb,
    pub fretboard_color: Rgb,
    pub string_color: Rgb,
    /// Which theme is applied. A NAME rather than a copy of its values: the
    /// values are already in the fields above, and storing the name is what
    /// lets the menu show a tick beside the right row.
    pub theme_name: String,
    /// Where each channel goes besides the master — see `crate::routing`.
    pub routes: crate::routing::Routes,
    /// Which strip keys each sidechained insert — see
    /// [`crate::routing::KeyEdges`]. Desk topology like `routes`, and like
    /// them by identity at both ends: the keyed bay and the source.
    pub insert_keys: crate::routing::KeyEdges,
    /// **Which insert bays are out of circuit — kept, loaded, editable, and
    /// not applied**, by identity.
    ///
    /// The wording is `TangentApp::arr_auto_bypassed`'s, on purpose: a
    /// bypassed automation row is still drawn, still editable and still
    /// holds every node somebody put down, and simply does not move its
    /// parameter. A bypassed BAY is that bargain one layer down: the plugin
    /// stays seated, its window still opens, its name still reads on the
    /// chip, and the audio walks past it.
    ///
    /// **Keyed by the bay itself**, the key `plugins` uses, so the flag and
    /// its plugin are one address and nothing can move one without the
    /// other: no edit renumbers a `SeatBay`, so a reorder carries no remap
    /// for either. Beside the key edges because both are facts about a BAY
    /// rather than about the plugin in it, and both outlive that plugin
    /// being swapped for another build of itself.
    pub bypass: std::collections::BTreeSet<crate::desk_id::SeatBay>,
    /// Wrap a saved project in its own folder. **On by default**, because a
    /// project is a DIRECTORY (document plus `media/`) and saving one into a
    /// folder that already has things in it scatters those parts among them.
    pub project_subdir: bool,
    pub prefer_flats: bool,
    pub chord_detection_enabled: bool,
    /// Whether the chord strip band is drawn under the theory band.
    ///
    /// **Separate from detection**, because the staff reads the same chord and
    /// needs detection running whether or not the strip is up. Off by default
    /// since 5.0: the sheet music panel carries the name. Turning it back on
    /// gives you piano-plus-strip, which is what this app was for years.
    pub show_chord_strip: bool,
    /// Letter names printed on the piano keys, and on the neck's dots.
    ///
    /// **Off by default, both of them.** They are a beginner's stickers: the
    /// fastest way to learn where the notes are, and clutter the moment you
    /// have. The staff's own labels are a separate switch with a separate
    /// default, because a staff without them is unreadable to the person the
    /// panel exists for and a keyboard without them is not.
    pub show_piano_note_names: bool,
    pub show_fret_note_names: bool,
    pub window_size_percent: i64,
    /// **The width of the monitor the app was last on**, in points. Zero
    /// until a window has existed long enough to ask.
    ///
    /// Remembered because the very first window is built before any monitor
    /// can be enumerated — `main.rs` says so — so the size a launch opens at
    /// has to come from what the LAST run saw. A machine whose display has
    /// changed since gets one launch at the old scale and is right from then
    /// on, which is the same bargain the remembered window position makes.
    pub monitor_width: i64,
    /// **The USABLE height of that monitor**, in points: the screen minus
    /// whatever the OS keeps for itself (a taskbar, a Dock, a menu bar) and
    /// minus the window's own title bar. Zero until a window has existed long
    /// enough to ask.
    ///
    /// Remembered for the same reason the width is, and it matters more. Every
    /// band's height is a fraction of the window's WIDTH, so the layout is a
    /// one-parameter family and its height is whatever that parameter implies
    /// — which for years was checked against nothing at all. On a laptop the
    /// stack of bands runs off the bottom of the screen, the transport and the
    /// recorder go with it, and no amount of dragging brings them back because
    /// the window is already as tall as the layout says it must be.
    ///
    /// See `app::fit_width_to_display`, which is the only reader.
    pub monitor_usable_h: i64,
    pub borderless_mode: bool,
    pub keytoggle_enabled: bool,
    /// Additive key (D-UI-5): optional path to a user font loaded at top
    /// priority in both font families. Absent from the file when None.
    pub custom_font_path: Option<String>,
    /// Built-in UI typeface key (see fonts::FontChoice). Additive key; unknown
    /// values fall back to Courier Prime.
    pub font_choice: String,
    /// Chord label colour.
    pub chord_text_color: Rgb,
    /// The Recorder band's background.
    ///
    /// A brown by default, and deliberately not the piano's grey: the band is a
    /// different KIND of surface — a set of controls rather than an instrument
    /// — and telling them apart at a glance while playing is worth a colour.
    /// Warm rather than neutral because everything else in this app already is,
    /// from the light ink to the rosewood fretboard.
    pub recorder_bg_color: Rgb,
    /// Show the welcome/support note at startup. Cleared by its own checkbox.
    pub show_welcome: bool,
    /// **The version whose Welcome card was last shown** ([`crate::VERSION`]).
    ///
    /// The owner, 2026-10-19: "every time there's a new version, we need the
    /// welcome card to come up for now -- features are coming in hot". So a
    /// launch on any other version shows the card once, whatever
    /// `show_welcome` says, and its checkbox hides it only until the next
    /// version. A settings file written before this key reads as "0", a
    /// version older than any, so its first launch on this build greets it
    /// (`from_map`). Empty is a fresh install's, or one whose card has not
    /// come up yet: `show_welcome` alone decides, as it always has, and the
    /// first card to come up writes its version. Never the version itself
    /// by default, so the settings a build writes do not change with it.
    pub welcome_seen: String,
    /// Stream the master out over ReaStream (to OBS/REAPER on the network).
    pub reastream_enabled: bool,
    /// The ReaStream identifier both ends match on. Default "default".
    pub reastream_identifier: String,
    /// The receiver's host. "127.0.0.1" for OBS on the same machine.
    pub reastream_host: String,
    /// The receiver's UDP port. 58710 is ReaStream's default.
    pub reastream_port: i64,
    /// **Send the master out to a second output device too** — a virtual
    /// cable (VB-Audio "CABLE Input", BlackHole) that OBS or Discord records
    /// from, while the interface keeps playing. The ReaStream send's
    /// sibling, for apps that cannot host its receiver.
    ///
    /// A machine setting and NOT a desk field, like `audio_output_device`:
    /// which cable this computer has is not a fact about the song, and it is
    /// not in the undo fingerprint for the same reason. Off by default.
    pub device_send_enabled: bool,
    /// The send's device, by the name its host lists it under (WASAPI on
    /// Windows, whatever the engine's system). Empty = none chosen yet.
    pub device_send_name: String,
    /// Supporter decoration: the pixel heart on the chord view.
    pub show_heart: bool,
    /// Index into chord_strip::HEART_COLORS. Wraps, so any stored value is safe.
    pub heart_color: i64,
    /// Remembered main-window position, in monitor coordinates.
    pub window_x: Option<i64>,
    pub window_y: Option<i64>,
    /// Initial state of "Apply in all keys" in Teach Chord Name. Remembers the
    /// last choice; starts on, because naming one voicing usually means naming
    /// the shape.
    pub teach_apply_all_keys: bool,
    /// D-UI-15: the guitar view. OFF by default, and deliberately so — turning
    /// it on makes the window taller, and a window that grows on its own after
    /// an update is exactly the kind of geometry surprise the 2.2.0 tester
    /// report was about. One line here is all it takes to change that mind.
    pub show_fretboard: bool,
    /// Name from `fretboard::TUNINGS`. Stored verbatim; an unknown name falls
    /// back to Standard at the point of use rather than being rewritten, so a
    /// settings file shared with a later build keeps its tuning.
    pub fretboard_tuning: String,
    /// A user-built tuning, as `name` and comma-separated open MIDI pitches.
    ///
    /// Two keys rather than one, and BOTH absent unless a custom tuning has
    /// actually been made. `fretboard_tuning` selects it by holding
    /// [`CUSTOM_TUNING`]; the pitches live here so that switching to a preset
    /// and back does not lose the tuning the user spent time entering.
    ///
    /// Stored as text rather than an array because the whole settings file is
    /// hand-serialised scalars (see `load_from`/`save_to`), and a nested array
    /// would be the only one — a shape a future reader of that code would have
    /// to special-case for no gain.
    pub fretboard_custom_name: Option<String>,
    pub fretboard_custom_open: Option<String>,
    /// Capo fret. 0 is none. Clamped at use, never on load.
    pub fretboard_capo: i64,
    /// Fingerboard wood: "rosewood" (default), "maple", "ebony". Stored
    /// verbatim; an unknown value falls back at use, like `font_choice`.
    pub fretboard_wood: String,
    /// What the capo is made of: "wood" (default), "black", "silver". Stored
    /// verbatim; an unknown value falls back at use, like `fretboard_wood`.
    /// Cycled by clicking the capo itself.
    pub capo_style: String,
    /// D-UI-17: which theory diagrams are showing. Three independent flags,
    /// because any combination is allowed and an enum would need a variant per
    /// combination to say so. All off by default, and deliberately so: the
    /// band is 300 points tall at full width, and a window that grows on its
    /// own after an update is the geometry surprise this app has been bitten
    /// by before (see `show_fretboard`).
    /// The theory band's elements, in order, as `Views::keys` writes them.
    ///
    /// **A string of names rather than a bool per diagram.** Flags can say what
    /// is showing and cannot say WHERE, so the band's arrangement used to be
    /// whatever order the enum was written in. A list says both, and one
    /// interaction — a number key — edits both. An empty string is a collapsed
    /// band, which is a real state and not a broken one.
    pub theory_order: String,
    /// Whether the theory band follows what you are PLAYING.
    ///
    /// **On by default**, reversing the original argument. That argument was
    /// that a diagram redrawing on every note is one you cannot read while
    /// touching notes, so the band should show only what you put there by
    /// clicking. It is a real objection and it describes the wrong user: with
    /// this off, somebody who has never opened the app plays a chord, watches
    /// three diagrams sit perfectly still, and concludes they are decoration.
    /// The band's whole claim is that it tells you what you just played.
    ///
    /// Anybody who wants it to hold still turns it off, and it stays off —
    /// which is the direction that survives being wrong.
    pub theory_follow_midi: bool,
    /// Each element of the theory band in a moulded frame of its own. **On for
    /// everybody**, a file from before there were frames included; off is the
    /// open view, a hairline between two elements and nothing round them. See
    /// `theory_panel`'s header.
    pub theory_frames: bool,
    /// How bright the theory band's page is in LIGHT mode, in per cent of the
    /// theme's own. One of `theory_panel::BRIGHTNESS` from the menu, and
    /// anything between the ends of it from a file.
    pub theory_brightness: u8,
    /// The camera preview, as a PANE OF THE WINDOW beside the theory band.
    ///
    /// **This is where the camera lives now, and it is why the video is just
    /// the window.** It used to be a box inside the Recorder band, seen only
    /// while setting up and never in what was exported; the export then carried
    /// its own separate model of where the camera went, and that duplication is
    /// the whole reason a user could pick a layout in a dialog, record, and get
    /// something else. One camera, one place, one picture.
    ///
    /// Off by default because the pane takes real width from the theory band
    /// and most sessions are not recordings. `V` turns it on.
    /// Extra folders to look for VST3 bundles in, on top of the standard ones.
    ///
    /// **Because the standard ones are not where everybody's plugins are.** A
    /// portable library on an external drive, a build tree, a shared network
    /// folder, or simply a machine where an installer put things somewhere its
    /// own: without this the answer to "my plugin is not in the list" is to
    /// move the plugin, which is not an answer.
    ///
    /// Searched BEFORE the standard paths, so a folder somebody pointed at
    /// deliberately shadows a copy of the same plugin in a system directory.
    pub plugin_paths: Vec<String>,
    /// Which staves it shows, as `StaffSet::key` writes it.
    ///
    /// A string rather than an enum because a custom set is a LIST of clefs and
    /// the settings file is flat — and because an unreadable value has to land
    /// on the grand staff rather than refuse to load, which is what
    /// `StaffSet::from_key` does.
    pub staff_set: String,
    /// Letter names printed inside the noteheads.
    pub staff_note_names: bool,
    /// The keyboard itself.
    ///
    /// **Not a user setting and deliberately not persisted.** The piano is the
    /// app; there is no menu row for this and there must not be one. It exists
    /// so that the Export dialog's "Piano" tick can take the band's HEIGHT away
    /// in the composite's copy of the settings, which is what every other
    /// panel's tick already does through its own flag.
    pub show_piano: bool,
    /// The key signature: sharps positive, flats negative, zero for none.
    ///
    /// Default zero, and that is a real choice rather than a missing feature.
    /// This band shows whatever is being played with no idea what key it is in,
    /// and a signature the app guessed would be a claim about the music that
    /// nothing here can support. It is the player's to declare.
    pub staff_key: i32,
    /// The user's own stack of clefs, remembered separately from the one that
    /// is showing.
    ///
    /// **Separate on purpose.** `staff_set` is what is on screen and `I` walks
    /// it through the presets; if the custom stack lived only there, one press
    /// of `I` would destroy a set somebody had built a clef at a time. This is
    /// where it is kept, and selecting it in the menu copies it across.
    pub custom_staff_set: Option<String>,
    pub show_camera_pane: bool,
    /// Which side of the theory band the pane sits on. Right by default: the
    /// diagrams are read left to right and the first one is the one people
    /// look at.
    pub camera_pane_left: bool,
    /// The Recorder band is showing.
    ///
    /// Off by default and deliberately NOT part of `first_launch()`, for the
    /// same reason `show_fretboard` is off for existing users: the band is 200
    /// points tall, and a window that grows on its own is the geometry surprise
    /// this app has already been bitten by twice. Someone who wants to record
    /// turns it on once; someone who wants a chord display never sees it.
    pub show_recorder: bool,
    /// Where takes are written. Absent means the platform's videos folder with
    /// a `Tangent` subfolder — resolved at the point of use by [`record_root`],
    /// never stored as a resolved string, so moving a home directory does not
    /// strand it.
    ///
    /// [`record_root`]: Settings::record_root
    pub record_dir: Option<String>,
    /// Where PROJECTS are written. Absent means [`Settings::media_root`]'s
    /// `Projects`.
    ///
    /// **Its own setting, and that is the point.** Projects used to be a
    /// subfolder of wherever takes went, so choosing a take folder moved the
    /// projects with it and there was no way to keep a session's documents
    /// on one disk and its video on another — which is the ordinary shape of
    /// a machine with a fast small drive and a big slow one.
    pub project_dir: Option<String>,
    /// Where an export lands when the export dialog does not name a folder.
    /// Absent means [`Settings::media_root`]'s `Exports`.
    pub export_dir: Option<String>,
    /// Where saved PRESETS live — the built-in effects', the Keys patches',
    /// the drum kits'. Absent means [`Settings::media_root`]'s `Presets`.
    /// Its own key for the same reason `project_dir` is: presets are small
    /// documents somebody may want on a different disk from their video.
    pub preset_dir: Option<String>,
    /// Where captured IMPULSE RESPONSES live — what the IR wizard writes and
    /// what the convolver's picker lists. Absent means
    /// [`Settings::media_root`]'s `IRs`. Its own key for the reason
    /// `preset_dir` is: an IR library is the kind of folder people already
    /// keep somewhere, and pointing Tangent at it beats copying it.
    pub irs_dir: Option<String>,
    /// The spectrum analyzer's choices, in `analyzer::Config::to_key` form —
    /// one key because it is one object, the way a theme is one name. Empty
    /// is the shipped analyzer, and is not written, so a settings file that
    /// never opened the menu keeps its byte-for-byte shape.
    pub analyzer: String,
    /// Whether this file has been through the move to `Documents/Tangent
    /// Media`.
    ///
    /// A one-off, and it needs a marker rather than a filesystem guess on
    /// every launch: the migration PINS an existing install to where its
    /// takes already are, and re-running it would re-pin a folder the user
    /// had since moved.
    pub media_root_v20: bool,
    /// Whether this file has been through the one-shot clearing of a
    /// `screen_reader_mode` that nobody asked for. See
    /// [`Settings::clear_guessed_reader_mode`].
    pub reader_mode_v20: bool,
    /// **The master is folded to mono on the way out.** A mix check: what a
    /// phone speaker, a club PA or an AM radio will do to a wide image. Off
    /// by default, and remembered, because somebody who works in mono works
    /// in mono all session.
    pub master_mono: bool,
    /// Whether the "a chosen camera means video" default has already been
    /// applied to this settings file.
    ///
    /// A one-off migration, and it needs a marker rather than being re-derived
    /// each launch: without one, somebody who keeps their camera and turns
    /// video off would have it switched back on every time they started the
    /// app. Video only became possible in 3.2.0, so nobody can have chosen to
    /// disable it before this key existed — which is exactly why the migration
    /// is safe to run once and unsafe to run twice.
    pub video_default_applied: bool,
    /// Whether the "the video shows every panel" default has been applied.
    ///
    /// Its OWN key rather than reusing `video_default_applied`: that one is
    /// already true for everybody who has launched 3.4.0, so folding a second
    /// migration into it would silently skip them — which is exactly what
    /// happened on the first attempt at this one.
    pub shows_default_applied: bool,
    /// Show the take's folder in the file manager as soon as it is finished.
    ///
    /// Off by default. Somebody recording take after take does not want a
    /// Finder window in front of the piano every ninety seconds, and the one
    /// who does want it is the one who will go and tick the box.
    pub record_open_when_done: bool,
    /// The take name, kept across takes.
    ///
    /// It persists because the timestamp already guarantees uniqueness, so the
    /// typed name never has to be unique — type "nocturne" once, press record
    /// five times, get five adjacent folders and no overwrite dialog ever.
    pub record_take_name: Option<String>,
    /// The camera's stable UID, not its name. Two identical webcams share a
    /// name, and a name changes with the OS language.
    pub record_camera_uid: Option<String>,
    /// The audio input's stable UID. Same reasoning.
    pub record_audio_device: Option<String>,
    /// **Which audio OUTPUT to open**, by NAME, or `None` for the system's
    /// own default.
    ///
    /// A name and not a uid, unlike the input beside it: cpal identifies
    /// outputs by name and ASIO has nothing else at all - a driver's identity
    /// IS its registry description. `instrument::resolve_output` matches it
    /// exactly first and then as a substring, so an interface whose driver
    /// appends a version to its name still resolves.
    ///
    /// **This exists because ASIO has no default.** cpal's ASIO host takes
    /// the first driver under `HKLM\SOFTWARE\ASIO` that loads, so a machine
    /// with FL Studio ASIO or ASIO4ALL registered beside a real interface
    /// opened the wrapper - and nothing in the app could say otherwise.
    ///
    /// A machine setting and NOT a desk field: which box the sound comes out
    /// of belongs to this computer, not to the song. It is not in the undo
    /// fingerprint for the same reason `record_audio_device` is not.
    pub audio_output_device: Option<String>,
    /// Inputs of an interface the microphone picker offers as rows of their
    /// own, as uids.
    ///
    /// **Opaque here, exactly like `record_audio_device` above.** The grammar
    /// belongs to the host — `tangent-ui` cannot spell one and must not learn to
    /// — so these are stored verbatim and handed straight back at startup. See
    /// `ports::AudioSetup::set_exposed`.
    pub record_input_channels: Vec<String>,
    /// Device keys the multichannel auto-expose has seeded, once each.
    pub auto_exposed: Vec<String>,
    /// **Why the settings on disk could not be read**, when they could not —
    /// carried to the app's first frame and said there, then dropped. Never
    /// written to the file: it is a report about the file. `None` on every
    /// ordinary launch.
    ///
    /// A Windows tester rewrote `settings.json` with PowerShell, which put a
    /// byte-order mark in front of it; the loader set the file aside as it
    /// always has, started from a first launch, and said NOTHING — not in
    /// the log, not on screen — so a whole desk looked to have been lost on
    /// its own. The mark is tolerated now (see `parse_object`), and every
    /// other way a file can be unreadable is named.
    pub unreadable: Option<String>,
    /// The inputs open BESIDE the first, as the host's own opaque uids.
    ///
    /// **Opaque here for the same reason `record_audio_device` is**: the
    /// grammar belongs to the host and `tangent-ui` must not learn to spell one.
    /// Stored verbatim, handed straight back, and dropped by the host if they
    /// name a different device from the first — one interface is one clock.
    ///
    /// Position matters: this is input 2 upward, in strip order.
    pub record_extra_inputs: Vec<String>,
    /// The user picked "None - record MIDI only" in the audio-input picker.
    ///
    /// Its own key, because `record_audio_source` used to carry BOTH this and
    /// what a take is made of, and the two are unrelated questions: "no
    /// microphone" and "record the instrument too" can each be true or false
    /// independently. Overloading them is how choosing no input and choosing
    /// what to record could not both be expressed.
    pub record_input_off: bool,
    /// Count-in length in BEATS, at the take's tempo: the legacy key, from
    /// before the count-in was counted in bars, and nothing counts in by it
    /// now. It is read as the file has it, unclamped, turned into
    /// `record_count_in_bars` once for a file that has no bars key
    /// (`convert_count_in_to_bars`), and kept in step with the bars and the
    /// signature by the app's `set_count_in_bars` and `set_time_signature`,
    /// so a build that reads beats still counts in for about as long.
    ///
    /// Beats rather than seconds because a count-in is a musical instruction
    /// and the click is playing beats — a countdown in seconds beside a click
    /// in beats is two clocks disagreeing in front of the person trying to come
    /// in on time. (The old `record_preroll_s` key is simply left in `extra`,
    /// preserved but unread: three seconds does not convert into a number of
    /// beats without knowing a tempo it was never measured against.)
    pub record_count_in_beats: i64,
    /// Count-in length in BARS, at the take's time signature.
    ///
    /// **Bars, not beats.** A count-in is "two bars" to everybody who has ever
    /// been counted in, and in 6/8 two bars is twelve clicks — a number nobody
    /// wants to set by hand and which changes the moment the signature does.
    /// The old `record_count_in_beats` is migrated once and then left alone.
    pub record_count_in_bars: i64,
    /// The take's time signature, as `"6/8"`.
    ///
    /// Text rather than two numbers, because that is how it is written, how it
    /// is read back, and how a file from a later build with `13/16` in it
    /// survives being loaded by a build that only offers eight of them.
    pub record_time_signature: String,
    /// Start writing at the button press, with the count-in inside the take.
    ///
    /// Off means the count-in happens BEFORE the file starts, which is the
    /// usual thing to want: the bars before the downbeat are not part of the
    /// performance. On means the recording starts instantly and the count is at
    /// the head of the file, to trim to or to keep.
    pub record_count_in_in_take: bool,
    /// Frames per audio callback, or 0 for the device's own default.
    ///
    /// Applies to BOTH streams: they are two halves of one path, and a
    /// round-trip figure made of a 64-frame input and a 1024-frame output is a
    /// number nobody can act on.
    pub record_buffer_frames: i64,
    /// Sample rate for both streams, or 0 for the device's own.
    ///
    /// Both, for the reason above and one more: the writer drains the
    /// instrument's ring at the INPUT's rate while the engine fills it at the
    /// OUTPUT's, so two devices that disagree make a take that drifts — which
    /// the Setup panel warns about and, before this existed, gave no way to fix.
    pub record_sample_rate: i64,
    /// Which audio system every stream opens through. Empty is the platform's.
    ///
    /// Stored by NAME rather than by index: cpal's host list is per-build, and
    /// an index would silently mean a different driver stack on a build with
    /// one more of them compiled in.
    pub audio_system: String,
    /// Whether the video defaults have already been lowered for a machine that
    /// renders on the CPU.
    ///
    /// **A one-shot, not a policy.** The lowering happens once, on the first
    /// launch that discovers there is no GPU driver, and never again — so a
    /// user who then asks for 1080p30 anyway keeps it. A default that reapplied
    /// itself every launch would not be a default, it would be a cap wearing a
    /// default's clothes.
    pub video_defaults_lowered: bool,
    /// **The desk: every row, in lane order** (design section 4's
    /// `DeskModel.rows`, live). A row's position is its lane, and everything
    /// true of one track (its kind, fader, pan, input, name, colour, send,
    /// switches, folder flags, instruments, freeze and its identity) is in
    /// its one [`crate::desk_model::TrackRow`], so a structural edit moves a
    /// track by moving one value and no fact can be left behind on a row.
    ///
    /// **As long as the desk is and no longer**: no part of its shape is a
    /// compile-time number. It used to be some twenty arrays and masks, each
    /// as wide as the fixed desk (`channel_gains[n]`, a bit of `strip_muted`,
    /// `track_ids[n]`), which every reorder had to permute in step and which
    /// stopped at their word: a u32 arm mask was full at 32 rows and
    /// `1 << n` is undefined past 63. Those arrays survive only as the frozen
    /// legacy shape the old files are read in (`DenseRows`).
    ///
    /// The plugins, bypass, routes and keys name rows by identity and live
    /// beside this ([`Self::plugins`], [`Self::bypass`], [`Self::routes`],
    /// [`Self::insert_keys`]); the specials are [`Self::specials`]. A freeze
    /// is the document's: a row's `frozen` mirrors the open document's and is
    /// never written to the settings file.
    pub rows: Vec<crate::desk_model::TrackRow>,
    /// **The arm was never written down**: a settings file from before the
    /// arm was persisted. The app resolves it once, at construction, through
    /// `app::default_armed` (the shipped rule: the row holding the built-in
    /// DX7, and nothing else) and clears this. Never serialised: a desk that
    /// was read says its arms, and saying "nothing armed" is an opinion.
    pub arm_unsaid: bool,
    /// The AUTO-PALETTE: on by default, a colour per slot from the chosen
    /// set — hand-painted channels keep their own.
    pub auto_palette: bool,
    pub palette_choice: i64,
    /// **How far ahead a track's effects are rendered, in milliseconds.
    /// Zero is off.**
    ///
    /// A machine setting, not a session one, which is why it lives here
    /// beside the buffer size and not in `DeskSnap`: it trades a little
    /// responsiveness for a lot of headroom and the right answer depends on
    /// the computer, not on the song.
    ///
    /// A track eligible for it is rendered in grains of this length instead
    /// of once per audio callback, with the grain boundaries staggered
    /// across tracks so each callback refills a share of the desk. **The
    /// output is not delayed**: a grain is rendered earlier in wall clock
    /// for the same positions. What IS delayed is the desk's answer to a
    /// change - a plugin knob, an automation edit or a clip edit lands on a
    /// grained track up to this many milliseconds late, while faders, sends,
    /// mute and solo are folded at consumption and are unaffected.
    ///
    /// **Zero is off and a NEGATIVE is auto**, which is the setting to
    /// reach for: the engine works the grain out per callback as eight
    /// buffers' worth, capped at `MAX_BLOCK` - 512 frames: 10.7 ms at 48 kHz,
    /// 11.6 ms at 44.1 kHz, 5.3 ms at 96 kHz - which measured best at every
    /// buffer size on a quiet machine. A fixed value is capped at the same 512
    /// frames (`set_grain_ms`), so the 10.7 chip is 5.3 ms at 96 kHz. See
    /// `instrument::GRAIN_AUTO_BLOCKS` for the table that decided the eight.
    ///
    /// Measured on 96 hosted reverbs, forked: at a 64-frame buffer the
    /// worst block goes from 83% of the deadline and 140 late blocks in
    /// 4200 to 36% and none; at 32 frames, from 124% and every block late
    /// to 48% and none.
    pub render_ahead_ms: f64,

    /// **Which of the three views the window was left showing**, so opening
    /// a session puts back the one it was saved with: 0 piano, 1 mixer,
    /// 2 arrangement. Anything else reads as the piano.
    ///
    /// It lives here rather than on the app because the document's copy
    /// travels through `DeskSnap::look`, and `App::desk_view` - the one
    /// place a document is built - is handed the settings and nothing else.
    /// Kept in step with `arrangement_open` and `mixer_open` once a frame
    /// rather than at each of the seven places they move, because a sync
    /// point that cannot be forgotten is worth more than one that is
    /// cheaper.
    pub open_view: u8,
    /// **Whether the palette FOLLOWS the theme.**
    ///
    /// On by default, which is what "auto" means in the track menu: every
    /// theme names a palette that suits it and picking a theme brings its
    /// palette along. Turned off the moment somebody chooses one by hand, so
    /// a deliberate pick is not quietly overwritten by the next theme —
    /// mixing and matching is the point of offering all of them.
    pub palette_auto: bool,
    /// The DRUM BUS: its fader and its pan. The pads sum through this
    /// strip — see `Strip::Drums`.
    pub drums_gain: f64,
    pub drums_pan: f64,
    /// The three effect knobs, 0..=1. All off by default: a first launch has to
    /// sound like the instrument, not like a room.
    pub reverb_mix: f64,
    pub delay_mix: f64,
    pub chorus_mix: f64,
    /// The phaser's wet mix, 0..=1. Off by default like the three above it.
    pub phaser_mix: f64,
    /// The high-pass corner, 0..=1. 0 is out of the way.
    pub hpf_mix: f64,
    /// The low-pass corner, 0..=1. **Up is darker.**
    pub lpf_mix: f64,
    /// Output gain into the limiter, 0..=1 across `GAIN_DB`. **0 is unity.**
    ///
    /// This is the knob that replaced the limiter's automatic makeup. The
    /// limiter used to give back exactly what its threshold took, so turning
    /// the threshold down was the loudness control and the ceiling was never
    /// somebody's to choose. Now the threshold is a ceiling and this is the
    /// loudness — which also means it can drive the master into clipping when
    /// the limiter is bypassed, and that is deliberate: a gain control that
    /// cannot be misused is not a gain control.
    pub gain_mix: f64,
    /// The limiter's threshold, 0..=1. **1.0 is bypass** — this is the one
    /// knob in the band whose resting position is the top of its travel,
    /// because that is what a threshold control is.
    pub limiter_mix: f64,
    /// What each effect is set to, under its right-click menu.
    ///
    /// **Stored as a flat map of 0..=1 values**, keyed by the same names the
    /// menu uses, so a build that learns a new parameter reads an old file
    /// without a migration and an old build ignores a new key. The one entry
    /// that is not a number is the delay's division, which is a name.
    pub effect_params: Map<String, Value>,
    /// The DX7 cartridge the built-in instrument last had loaded, if any.
    ///
    /// A path, and it may well not exist next launch: cartridges live in
    /// people's sample folders and get moved. A missing one is not an error —
    /// the built-in falls back to its own default patch, which always sounds.
    pub dx7_cartridge: String,
    /// Which of the cartridge's thirty-two patches, 0-based. Meaningless
    /// without `dx7_cartridge`, and ignored when that does not load.
    pub dx7_patch: usize,
    /// Which of the modelled keyboard's patches is loaded: an index into
    /// `keys::Patch::ALL`, so 0 is the piano and 1 the electric piano.
    ///
    /// An INDEX and not a name, because this file is read by a build that may
    /// be older than the session that wrote it, and an unknown name would have
    /// to fail somewhere. An index out of range clamps to the piano, which is
    /// the same thing `dx7_patch` does with a cartridge that got shorter.
    ///
    /// Since the instruments went per-lane this is the SEED for a strip that
    /// has no entry of its own below — which is exactly what every strip in
    /// an old session is, so an old session sounds unchanged.
    pub keys_patch: usize,
    pub metronome_gain: f64,
    /// The master, linear. Unity by default: it is a master, and a master that
    /// ships anywhere else is one every user has to put back.
    pub master_gain: f64,
    /// The backing track's level, linear.
    pub track_gain: f64,
    /// Which loudness window the ladder shows. A view preference, so it
    /// lives with the desk and is restored the way every other one is.
    pub lufs_window: crate::recorder::LoudnessWindow,
    /// The varispeed dial: where it sits and how far it reaches.
    ///
    /// **Kept as the model, not as three loose numbers.** The range has an
    /// invariant — normal speed lies between the ends, which is what makes
    /// twelve o'clock mean OFF — and a settings file is exactly the place a
    /// hand-edited pair of numbers would break it. Reading goes through
    /// `Varispeed`'s own setters so a file claiming `min: 150` comes back as
    /// a dial that still switches off.
    ///
    /// It PERSISTS, like every other dial on the band. A varispeed left
    /// engaged is louder about itself than a master fader left down — the
    /// readout says `+15.0%` and the well is lit — and a control that quietly
    /// reset itself while the seven beside it did not is the surprise, not
    /// the other way round.
    pub varispeed: crate::varispeed::Varispeed,
    /// **The tape's start and stop**: whether Play spins the whole desk up
    /// from a standstill and Stop or Pause wind it down, and the two times.
    /// See `crate::motor`; set in the varispeed's range panel.
    ///
    /// **Per project, like the dial it sits under**: how a song starts and
    /// stops is part of how it plays back, not a fact about this computer, so
    /// it travels in the document (`DeskSnap::start_stop`) and is undoable.
    /// **Off out of the box**, because a desk that never asked for it must
    /// start and stop at once, as every session before the switch did. Kept
    /// as the model, in whole centiseconds, for the reason the varispeed is:
    /// a hand-edited file goes through its setters on the way in.
    pub start_stop: crate::motor::StartStop,
    /// **What is assigned on every song's controls**: the tempo, Play, the
    /// master (`control_name::Home::App`). A fact about this desk and the
    /// controller beside it, so it stays when another project opens.
    pub midi_controls: crate::control_map::ControlList,
    /// **What is assigned on this project's controls**: its tracks, sends and
    /// plugins (`control_name::Home::Project`).
    ///
    /// **Per project, and undoable**, like the tracks it names: it travels in
    /// the document (`DeskSnap::controls`). It is here too because the
    /// settings are the live desk of the project that is open, which a launch
    /// goes on from without reading the document again.
    pub desk_midi_controls: crate::control_map::ControlList,
    /// A short name for the audio interface, used on every one of its inputs.
    ///
    /// **One name for the box, not one per channel.** "Scarlett 18i20 USB  -
    /// input 3" does not fit a mixer strip and never will, and the half worth
    /// shortening is the half that is the same on every channel of it: call it
    /// "x" and the strips read "x - 3", "x - 4/5".
    pub input_alias: String,
    /// **The interface `input_alias` was given to**, by the name the Setup
    /// panel showed it under when the short name was typed (the host's
    /// `devices::device_display_name`), or `None` for a short name from
    /// before this was kept.
    ///
    /// A short name names ONE box. With nothing chosen the session records
    /// from the system's default input, and a bare string applied to
    /// whatever that was: unplug the interface and the laptop's microphone
    /// was called "solo" while it recorded. See `devices::alias_for_open`.
    pub input_alias_for: Option<String>,
    /// **Every seated plugin, by the bay it sits in** (design 4): a bundle
    /// path, or a built-in's sentinel, keyed by [`crate::desk_id::SeatBay`].
    ///
    /// By identity and not by position. It used to be one flat string per
    /// bay of a 13,176-cell seat map, `strip * INSERTS + slot`, so a bay's
    /// address was where its track happened to stand: every reorder had to
    /// carry the table through a seat permutation, and the seats the
    /// permutation forgot (a lane's pad racks) parted those plugins from
    /// their tracks. A `SeatBay` names the track, its rack and the bay, and
    /// nothing renumbers it: a track's plugins are wherever the track is.
    ///
    /// Sparse: an empty bay has no entry, and an entry is never empty. The
    /// legacy files' dense table is read and written through
    /// `desk_legacy::{bind_bays, dense_bays}` under the rows' ids.
    pub plugins: std::collections::BTreeMap<crate::desk_id::SeatBay, String>,
    /// A user effect plugin across the effects bus, as a bundle path.
    ///
    /// **On the bus, not on every channel.** A reverb is a send effect: one
    /// instance that four channels feed at four different amounts is what a
    /// desk does, and per-channel inserts would be nine copies of the same
    /// reverb running for a machine this app is careful about.
    pub bus_effect: Option<String>,
    /// The interval column beside the guitar neck.
    ///
    /// **On by default.** It is the one part of the guitar view that answers a
    /// question rather than showing a position, and somebody who does not want
    /// it turns it off in one row.
    pub guitar_intervals: bool,
    /// The effects bus's return.
    ///
    /// **New with the mixer, and unity.** Every other level on the desk already
    /// existed and is already drawn in the band; this is the one channel that
    /// had no fader because it was not a channel yet — the instrument slots
    /// have had theirs since the rack did.
    pub fx_return_gain: f64,
    /// **The drum bus, the click, the effects return and the master**: each
    /// one's name, colour, sends and switches (design 4's `Specials`). They
    /// sat at strips 32..=35 of the strip arrays and masks above, after the
    /// rows; they live here now, by what each is, so the rows' arrays are
    /// rows and nothing else and no strip is found by adding to the width.
    /// Their faders never lived in strip space and keep their own keys.
    pub specials: crate::desk_model::Specials,
    /// Whether the after-a-take report appears. A take with a PROBLEM ignores
    /// this: see `App::report_take`.
    ///
    /// **The tick that wrote this is gone with the box it was on.** The report
    /// was a modal dialog with a "Don't show this again" checkbox in it; it is
    /// a four-second notification in the corner now, and this setting is still
    /// read and still obeyed — a user who switched the report off stays
    /// switched off — but `DialogAction::SetShowTakeSummary` is the only door
    /// left to it. Somewhere to put that switch is an open question for the
    /// owner, not a reason to stop honouring the answer somebody already gave.
    pub show_take_summary: bool,
    /// The audio file the backing track plays, or empty for none.
    ///
    /// **A path and not the audio.** A settings file that carried a hundred
    /// megabytes of decoded track would be a settings file nobody could sync,
    /// and the file on disk is the thing the user thinks they chose.
    pub track_path: String,
    /// The open PROJECT's document (`…/project.tangent`). Empty until the
    /// host bootstraps the first one. **A launch no longer reopens it** —
    /// since 2026-09-13 every launch stands on the default template, on the
    /// owner's instruction; the field is still written on every open and
    /// save so the road back (`reopen_remembered_project`) has something to
    /// read. See docs/ARRANGEMENT.md.
    pub project_path: String,
    /// The arrangement's magnet: edits snap to the grid. ON out of the box.
    pub arr_snap: bool,
    /// The grid, in bars as a power of two: 3 = 8 bars … 0 = 1 … -5 = 1/32.
    pub arr_grid_exp: i64,
    /// Whether the plugin picker's house folder has made its one automatic
    /// introduction. False on a fresh (or wiped) settings file, which is
    /// exactly when the introduction should happen again.
    pub labs_folder_seen: bool,
    /// The tempo lane is showing above the tracks. OFF out of the box: a
    /// song at one tempo has nothing to put in it, and the row would cost a
    /// track's worth of height to say so.
    pub arr_tempo_lane: bool,
    /// The arrangement header column's width in points; 0 = automatic.
    pub arr_header_w: f64,
    /// How many channels the MIXER shows at once, and how many LANES the
    /// arrangement shows — Shift+wheel over each surface zooms the count, one
    /// per tick. Persisted, because how dense a desk you want is a taste, not
    /// a scroll position.
    ///
    /// **Zero is the AUTO sentinel**, the same idiom as `arr_header_w`: at the
    /// shipped default the count is derived from the WINDOW (a bigger window
    /// shows more, snapped to a musician-friendly rung — see
    /// `app::default_mixer_visible` / `default_arr_visible`), and the first
    /// Shift+wheel writes a concrete number that is then the user's for good.
    /// A concrete value is clamped to `[1, CHANNELS]` on load; `0` is left as
    /// itself so the derivation still runs.
    ///
    /// It said "derived from the monitor" until the owner met what that gives
    /// at 100%: a dozen lanes in a window with room for eight. The derivation
    /// reads the pane the app is drawing into now, so the sentinel's answer
    /// also climbs when the window is maximised — see `app::count_pane`.
    pub mixer_visible: u8,
    pub arr_visible: u8,
    /// **The timeline height, in points, at which `arr_visible` was chosen**,
    /// and the desk's scrolling run at which `mixer_visible` was. Zero is
    /// "not recorded": a settings file from before this, or a count never
    /// chosen. A chosen count is a DENSITY, not a number - the lane height it
    /// gave on the display it was chosen on is what the hand asked for, and
    /// the same height is what it should get anywhere - so on a pane of a
    /// materially different size the count is carried by the ratio and
    /// snapped to the ladder; see `app::carried_count`. The owner met the
    /// alternative on 2026-09-17: a dozen lanes chosen on a 1440-point
    /// external display, thin as wire on the laptop's 982.
    pub arr_visible_at: f32,
    pub mixer_visible_at: f32,
    /// How many KEYS the MIDI editor shows at once (semitones); Shift+wheel
    /// over the roll zooms it. Clamped to a legible band on load.
    pub midi_keys_visible: u8,
    /// The MIDI editor FLOATS over the lanes instead of filling the view.
    /// Off by default — the owner wants the whole area below the band.
    pub midi_editor_floating: bool,
    /// **The MIDI editor opens in a window of its own** rather than over the
    /// canvas: the WIN chip on its strip. The drumpad's choice
    /// ([`Self::drumpad_window`]) on the same terms: per machine, in no
    /// document and no undo moment, off by default, and the canvas wherever
    /// a window is not allowed. [`Self::midi_editor_floating`] is what the
    /// editor does while it is IN the canvas, and neither touches the other.
    pub midi_editor_window: bool,
    /// Where that window stood last, its outer top-left in monitor points,
    /// and the size the hand gave it, in points. Absent until it has been
    /// placed and until it has been resized; clamped onto a screen at the
    /// next opening, not here.
    pub midi_editor_window_x: Option<i64>,
    pub midi_editor_window_y: Option<i64>,
    pub midi_editor_window_w: Option<i64>,
    pub midi_editor_window_h: Option<i64>,
    /// Where the Melody window stood last and the size the hand gave it, on
    /// the MIDI editor's terms. There is no switch beside them: it is a
    /// window wherever one is allowed.
    pub melody_window_x: Option<i64>,
    pub melody_window_y: Option<i64>,
    pub melody_window_w: Option<i64>,
    pub melody_window_h: Option<i64>,
    /// How this machine likes that window: each track in a lane of its own,
    /// the magnet, the grid notes are moved on, its light or dark face, and
    /// the seconds last left across it (0 before anybody has). None of it is
    /// the song's: the grid TIME moves notes to is a track's, in the document.
    pub melody_stacked: bool,
    pub melody_snap: bool,
    pub melody_grid_exp: i64,
    pub melody_triplet: bool,
    pub melody_swing_pct: f64,
    pub melody_dark: bool,
    pub melody_across_s: f64,
    /// The MIDI editor's own magnet, grid size and grid shape. Separate
    /// from the arrangement's on purpose: note grids run finer than clip
    /// grids, and toggling one surface must not surprise the other.
    pub midi_snap: bool,
    pub midi_grid_exp: i64,
    pub midi_swing: bool,
    /// Dark mode, PER VIEW — the arrange field and the editor each hold
    /// their own, beside `dark_mode` (the theory surfaces'). D toggles
    /// whichever view is open.
    pub arr_dark: bool,
    pub me_dark: bool,
    /// The media explorer's DEFAULT folder — the DEF chip writes it, and
    /// every fresh drumpad open starts there, across launches too.
    pub media_default_dir: String,
    /// Which PAGE of the pads the drumpad window shows — the bank band's
    /// lit cell. Defaults to the page holding the classic kit (keys
    /// 36..51).
    pub drumpad_page: u8,
    /// **The drumpad opens in a window of its own** rather than over the
    /// canvas: the WIN chip on its strip. Per machine (which screens a
    /// computer has is not a fact about the song), so it is in no document
    /// and no undo moment. Off by default, which is the panel in the canvas
    /// it has always been; and where a window is not allowed (fullscreen, a
    /// screen reader) the pads are in the canvas whatever this says.
    pub drumpad_window: bool,
    /// Where that window stood last: its outer top-left in monitor points,
    /// read off the window and written once the hand stops moving it.
    /// Absent until it has been placed; clamped onto a screen at the next
    /// opening, not here, as the main window's own place is.
    pub drumpad_window_x: Option<i64>,
    pub drumpad_window_y: Option<i64>,
    /// Where the swung off-beat sits, percent of its pair: 66.7 is the
    /// standard shuffle, 50 is straight. One decimal, the SWG menu's rule.
    pub midi_swing_pct: f64,
    /// **How hard a quantize pulls**, as a percentage: the quantize window's
    /// STRENGTH, for notes and audio alike (the name dates from the editor's
    /// own quantize, which the window replaced).
    ///
    /// 100 puts a note on the line; 50 moves it half way and keeps half of
    /// whatever the hand did. A setting rather than a constant because full
    /// quantize is the special case - see `crate::quantize::Quantize` - and
    /// the figure somebody wants is a taste, not a default worth arguing
    /// about.
    pub midi_quantize_pct: f64,
    /// **The quantize window's own grid**, which is deliberately NOT the grid
    /// the editor or the arrangement is drawing: somebody trying a 1/16
    /// quantize on a take while the arrangement shows bars should not have to
    /// move the arrangement's grid to do it, and should not accidentally move
    /// it either. `Q` opens that window from both surfaces; nothing quantizes
    /// to the grid on screen any more.
    pub quantize_grid_exp: i64,
    /// Three in the space of the next size up, for the window's grid.
    pub quantize_triplet: bool,
    /// Where the off-beat of each pair sits, as a PERCENTAGE. 50 is
    /// straight, which is how "no swing" is stored rather than as a
    /// separate flag: there is one number and 50 means the thing it says.
    pub quantize_swing_pct: f64,
    /// **Leave an event further than this from every line alone**, in
    /// milliseconds; 0 is off. See `crate::quantize::Quantize::window` for
    /// what it is protecting - a grace note is not a late note.
    pub quantize_window_ms: f64,
    /// How readily the audio side calls something an attack, 0 to 1.
    pub quantize_sensitivity: f64,
    /// How a warped segment gets where it belongs - the binary's
    /// `warp::Fit` by key. Empty is auto, which asks the material.
    pub quantize_fit: String,
    pub midi_triplet: bool,
    /// **How far HUMANIZE may pull a note off the grid**, as a percentage of
    /// one grid step, and **how far it may push a velocity**, as a percentage
    /// of the velocity it already has. Both zero is a no-op, which is why the
    /// menu ships with something in them.
    ///
    /// Remembered rather than asked for every time: humanizing is something
    /// somebody does to one part after another with the same feel, and a menu
    /// that forgot would be two extra presses on every one of them.
    pub midi_humanize_timing: u8,
    pub midi_humanize_vel: u8,
    /// **The MIDI editor's draw mode**, and it ships OFF.
    ///
    /// The editor always drew a note wherever you pressed on empty roll,
    /// which is a pen you cannot put down: every attempt to move the
    /// playhead, or to click past a note, left a note behind. With this off
    /// a press on empty roll locates and notes are selected, dragged and
    /// re-velocitied; the pencil on the strip — and `N` — puts the pen back
    /// in your hand.
    pub midi_draw_mode: bool,
    /// **The bottom lane shows the PEDAL rather than velocity**, and it ships
    /// off.
    ///
    /// One lane and not two, which is the whole argument: the editor is a
    /// tool strip, a ruler, the roll and a lane, and every row added to that
    /// stack is height the roll loses — the reason the navigator went into
    /// the strip's unused middle instead of onto a row of its own. Velocity
    /// and the pedal are both a curve under the notes and neither is wanted
    /// at the same instant as the other, so the chip on the strip swaps what
    /// the lane holds.
    ///
    /// Session-ish but persisted, exactly like `midi_draw_mode`: which lane
    /// you work in is a habit rather than a property of any one song.
    pub midi_pedal_lane: bool,
    /// **The MASTER's row on the timeline**, shown by default.
    ///
    /// `Cmd`/`Ctrl+Shift+M` hides it and brings it back (plain
    /// `Cmd`/`Ctrl+M` is the metronome panel, which took the chord from it).
    /// It cannot be REMOVED - a session always has an output, and a row you
    /// can delete and not get back is a row people delete once and then look
    /// for - so hiding is all the keystroke does.
    pub arr_master_row: bool,
    /// **Supporters only:** the heart drifts through the active palette's
    /// sixteen colours instead of sitting on one.
    ///
    /// On by default, so a key that has just been entered shows itself
    /// immediately rather than hiding behind a preference nobody was told
    /// about. A right-click puts it away.
    pub heart_animate: bool,
    /// Which of the palette's sixteen the heart wears once the drift is off.
    /// Advanced by each further right-click, so the whole set is reachable.
    pub heart_slot: i64,
    /// Transpose, in semitones, applied to every note the display and the
    /// chord detector see.
    ///
    /// Persisted, because it is a mode you are in rather than a keypress: a
    /// transpose that reset on relaunch would silently change what the chord
    /// name means between sessions.
    pub transpose: i64,
    /// The transpose arrows are drawn in the chord view. On by default.
    pub show_transpose: bool,
    /// The click is running.
    pub metronome_on: bool,
    /// **How often the click sounds, as a division of the bar's own beat.**
    ///
    /// 1 is one click per beat, 2 is twice a beat, and 0 means one per BAR.
    /// A division rather than a note value, because the beat is whatever the
    /// signature says it is — in 6/8 that is an eighth, and a click named in
    /// quarters would be counting something the music is not in.
    ///
    /// Compound meters are the reason this exists: 6/8 is felt in two dotted
    /// quarters, not six eighths, and a click that insists on all six is
    /// unusable for the meter it is most needed in.
    pub metronome_div: i64,
    /// **The click's sound file**, or empty for the one that ships.
    ///
    /// A path rather than the samples: a settings file is not where audio
    /// belongs, and a file that has moved should fall back to the built-in
    /// rather than to silence.
    pub click_sample: String,
    /// The click is mixed into the RECORDING as well as the monitors.
    ///
    /// **False by default and that is the important one.** A click bleeding
    /// into the take is a ruined take, and it is the mistake nobody notices
    /// until they open the file a week later.
    pub metronome_in_take: bool,
    /// Hide the running clock while recording. §5: after a blinking light, a
    /// running timer is the most-cited performance distraction, and no
    /// competitor offers the checkbox.
    pub record_hide_elapsed: bool,
    /// The Export dialog's whole state, when "use these settings for every
    /// take" is ticked.
    ///
    /// One nested object rather than eleven flat keys — see
    /// `ExportSpec::to_value` for why. A default spec is still written, so the
    /// file always shows what a take will produce.
    pub record_export: crate::recorder::ExportSpec,
    /// Unknown keys from the file, preserved verbatim on save (file order).
    pub extra: Map<String, Value>,
    /// **This launch crossed the v13 desk change**, so the insert-state
    /// sidecar files — named by desk index — need their one-time shuffle:
    /// the track's deleted, the click's, the bus's and the master's each
    /// down one. Set by `migrate_retire_track`, read by the host at startup,
    /// NEVER serialized: it lives exactly one launch.
    pub desk_state_shift_v13: bool,
    /// v14's own shuffle: the drum bus pushed indices 8.. up one.
    pub desk_state_shift_v14: bool,
    /// v17 -> v18: the pad seats moved (+36); the host renames their
    /// insert-state sidecars once. Not serialized.
    pub pad_state_shift_v18: bool,
    /// **The channel count grew 8 -> 16**, so every seat at or above the old
    /// channel block — drums, click, fx, master, and all 128 pad seats —
    /// stepped up 8. The host renames their insert-state sidecars once.
    /// Set by `adopt_desk` on an eight-channel-era desk, never serialized.
    pub desk_state_shift_v19: bool,
    /// **The channel count grew 16 -> 32**, so every seat at or above the
    /// old channel block stepped up 16. The host renames the insert-state
    /// sidecars once. Set by `adopt_desk` on a sixteen-channel-era desk
    /// (and, after v19, on an eight-channel one), never serialized.
    pub desk_state_shift_v20: bool,
    /// **The 24-channel window grew to 32**: every seat from 24 up stepped
    /// up 8. Set by `adopt_desk` on a 27-sends desk it LIFTED, never
    /// serialized, and so never set while `desk_lift::V24_LIFT` is off (the
    /// window then opens unlifted, each plugin beside its own sidecar).
    /// The host has no in-place rename for it and never will (a new build
    /// renames no legacy sidecar); the copy-only shelf conversion reads it
    /// through [`Settings::shelf_shuffles`], and the lift switches on with
    /// that conversion and not before.
    pub desk_state_shift_v24: bool,
    /// **The next id to mint**, above every id this desk has held. Only
    /// rises within a session: a minted id is never handed out twice.
    pub next_track_id: u64,
    /// **A format-2 desk this read refused**, kept whole for the caller: the
    /// file road puts it in `settings.desk-refused.json`, and `from_json`,
    /// which has no file to keep it beside, leaves it here. Never
    /// serialized; taken once.
    pub desk_refused: Option<crate::desk_format::DeskRefused>,
    /// **What the desk reader dropped or refused, as one line** for the
    /// first frame's notice, the `unreadable` bargain: said where somebody
    /// is looking, not only in a log. Never serialized; taken once.
    pub desk_notice: Option<String>,
    /// Draw the menu and the dialogs INSIDE the main window, so a screen
    /// reader can reach them.
    ///
    /// **Not a preference so much as a workaround with a good reason.** eframe
    /// 0.33 attaches its AccessKit adapter to the ROOT viewport only — two
    /// call sites, both hard-coded — and every dialog and the whole menu are
    /// child viewports on the desktop. So with a reader attached the painted
    /// surfaces speak and every dialog is silent, which is the half you need
    /// to load a plugin, pick a device or export.
    ///
    /// `tangent-ui` already knows how to draw them in the canvas: it is what
    /// `Caps::child_windows` off means, and this switches the desktop onto
    /// that path.
    ///
    /// Off by default, because native child windows are worth keeping — four
    /// years of X11 window-type hints, i3 floating, OS focus and the
    /// born-hidden white-flash fix live on that road. The host turns it on by
    /// itself when it sees a reader attach; this is the switch for saying so
    /// by hand.
    pub screen_reader_mode: bool,
    /// **The window's live displays keep moving while it is in the
    /// background**: the meters, an open face, the heart, the analyzer, the
    /// free-running click's picture and the IR wizard, at a stream's sixty
    /// a second (`host::STREAM_TICK`) when the window is behind another app,
    /// covered, on another Space or parked off the screen.
    ///
    /// **On by default, the owner's ruling (2026-11-04)**: he streams the
    /// Tangent window (Discord) while working in another app, and a window
    /// that rested its meters the moment it lost focus froze the stream. Off
    /// is the resting window that shipped first: ten a second behind another
    /// app, nothing at all covered or parked. Minimised or the app hidden
    /// stops either way, because nothing can capture those. See
    /// `host::Sight::meter_tick` for the whole table.
    ///
    /// Written to the file only when OFF, since on is how it ships, so a file
    /// from before this key reads as on and an untouched one keeps its shape.
    /// View > Window is where it is switched.
    pub background_meters: bool,
    /// The main window's size, if the user has ever chosen one.
    ///
    /// **Absent means "the size its bands come to"**, which is what every
    /// build until now could produce and the only thing `window_size_percent`
    /// could say. The window was pinned un-resizable (Min = Max = Inner), so
    /// there was no size to remember: only the position was stored. Now that
    /// the window can be dragged, forgetting the drag on every launch would
    /// be the same insult in a new place.
    ///
    /// `None` on both, not zero: zero is a legal-looking number that would
    /// open a window nobody can see, and "never chosen" is a real state that
    /// wants the natural size rather than a guess.
    pub window_w: Option<i64>,
    pub window_h: Option<i64>,
}

/// Where `Settings::path()` points during tests.
///
/// One file per THREAD, inside the OS temp dir.
///
/// Per thread and not per process, and that distinction is the whole point:
/// cargo runs tests in parallel threads, so a single per-process file still let
/// one test's `save_settings` land between another's before-and-after read.
/// That is exactly how `a_plugin_does_not_write_the_shared_settings_file` kept
/// failing — not because a plugin wrote anything, but because a DESKTOP test on
/// another thread did. Per thread, no two tests can see each other's file at
/// all.
#[cfg(test)]
fn test_path() -> PathBuf {
    thread_local! {
        static PATH: PathBuf = {
            let dir = std::env::temp_dir().join(format!(
                "tangent-test-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::create_dir_all(&dir);
            dir.join("settings.json")
        };
    }
    PATH.with(Clone::clone)
}

/// How far the transpose control will go, in semitones.
///
/// The whole keyboard. This was two octaves each way for a while, and the
/// owner hit the wall moving a keytoggle chord — the REAL limit is MIDI's
/// edges, and `transpose_by`'s all-or-nothing guard already enforces exactly
/// that: a chord steps until its top note would leave 127 or its bottom
/// would leave 0, and not one semitone further. This constant is only the
/// backstop for an EMPTY transpose — nothing held, nothing to guard — and
/// for a hand-edited settings file.
pub const TRANSPOSE_MAX: i64 = 127;

/// The most a stored gain may be, as a linear multiplier.
///
/// `GAIN_MAX_DB` is +12 dB, which is about 4.0. The ceiling here is generous
/// rather than exact: it exists to stop a hand-edited or corrupt file putting
/// 1e9 into a monitor path, not to second-guess a future build's fader range.
const MAX_GAIN: f64 = 16.0;

/// **The settings text as a JSON object, or why not.**
///
/// A byte-order mark in front of the text is stripped rather than refused:
/// PowerShell's `Set-Content -Encoding utf8` writes one, Notepad used to,
/// and serde will not look past it — so a hand-edited file was a "corrupt"
/// file, set aside and replaced with a first launch, over three invisible
/// bytes. Anything else that fails is named, with serde's line and column.
fn parse_object(text: &str) -> Result<Map<String, Value>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(other) => Err(format!(
            "the file holds {} where an object was expected",
            match other {
                Value::Null => "null",
                Value::Bool(_) => "a boolean",
                Value::Number(_) => "a number",
                Value::String(_) => "a string",
                Value::Array(_) => "an array",
                Value::Object(_) => "an object",
            }
        )),
        Err(e) => Err(e.to_string()),
    }
}

/// **The shipped desk's rows**: the legacy width (thirty-two, the width
/// every legacy desk is read at) on the identity ids, so a fresh install and
/// an upgraded one stand on the same shape. Two tracks and thirty vacant
/// rows, and a vacant row is neither drawn nor counted (design section 4):
/// the desk SHOWS its two tracks and one place to add the next, and Add
/// fills the vacant row it lands on rather than growing past it.
///
/// **Row 0 ships as the DRUMPAD, row 1 as Tangent Keys on its Intimate
/// Grand** (their bays are in `plugins`; the sound is `KeysSel::default`'s
/// sound 0). The two built-in instruments sit side by side, so a fresh
/// install makes a sound, has a kit the editor can write for, and the desk
/// shows both. The DRUMS come first by the owner's ruling: a desk is read
/// top down, and the kit is what a song is built on top of rather than what
/// sits under the melody. It also puts the one ARMED row (the piano, see
/// `app::default_armed`) second, where the record light is not the first
/// thing the eye lands on. Row 1 held the built-in DX7 until 5.2.
///
/// The drumpad wears the drum badge; everything else follows its kind.
/// **Only the shipped piano arrives wired to the reverb**, the owner's
/// ruling, riding with the instrument rather than the row; every other row
/// rests dry. **The one T on the desk** is the piano's too: the theory
/// surfaces are about what somebody is PLAYING, and on a fresh install that
/// is the keyboard rather than the kit. Nothing is hand-painted, the click
/// and the master included (`Palette::click`).
pub fn shipped_rows() -> Vec<crate::desk_model::TrackRow> {
    use crate::desk_model::{RowKind, TrackRow};
    let mut rows: Vec<TrackRow> = crate::desk_legacy::identity_ids(crate::desk_lift::V32_CHANNELS)
        .into_iter()
        .map(TrackRow::vacant)
        .collect();
    rows[0].kind = Some(RowKind::Midi);
    rows[0].icon = 1;
    rows[1].kind = Some(RowKind::Midi);
    rows[1].theory = true;
    crate::desk_model::set_fx_send_level(&mut rows[1].sends, 1.0);
    rows
}

/// **The legacy arm word of a desk's rows**: bit r for each armed row of the
/// legacy width. What a legacy file spelt `channel_armed` in, for the legacy
/// writer alone; a row past bit 31 has no place in the word.
fn arm_word(rows: &[crate::desk_model::TrackRow]) -> u32 {
    rows.iter()
        .take(32)
        .enumerate()
        .filter(|(_, r)| r.arm)
        .fold(0u32, |m, (n, _)| m | 1 << n)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // **The theory surfaces open LIGHT; the arrange field and the
            // editor open dark.** Three flags carry the three views — this
            // one for the theory surfaces, `arr_dark` for the arrangement
            // field, `me_dark` for the MIDI editor — and they used to agree
            // from the first launch. The owner's ruling of 2026-09-18: "make
            // light mode the default in just the theory view."
            dark_mode: false,
            desk_state_shift_v13: false,
            desk_state_shift_v14: false,
            pad_state_shift_v18: false,
            desk_state_shift_v19: false,
            desk_state_shift_v20: false,
            desk_state_shift_v24: false,
            // The shipped rows' ids are the identity ids 0..31, so the
            // counter starts above them.
            next_track_id: crate::desk_lift::V32_CHANNELS as u64,
            desk_refused: None,
            desk_notice: None,
            screen_reader_mode: false,
            background_meters: true,
            window_w: None,
            window_h: None,
            dark_roles: std::collections::BTreeMap::new(),
            background_color: Rgb::new(0xE8, 0xE8, 0xE8),
            white_key_idle_color: Rgb::new(0xE8, 0xDC, 0xC0),
            black_key_idle_color: Rgb::new(0x1a, 0x1a, 0x1a),
            white_key_active_color: Rgb::new(0x6C, 0x9B, 0xD2),
            black_key_active_color: Rgb::new(0x6C, 0x9B, 0xD2),
            sustain_color: Rgb::new(0xD2, 0xA3, 0x6C),
            key_separator_color: Rgb::new(0x5c, 0x3f, 0x1f),
            // The literals these replaced, so nothing moves on upgrade:
            // theory_panel's light `line`, the fretboard's on-board ink, the
            // band accent, REC_RED, and the scope's own face and green.
            theory_line_color: Rgb::new(0x9c, 0x8f, 0x74),
            interval_text_color: Rgb::new(0xE8, 0xDC, 0xC0),
            fx_knob_color: Rgb::new(0x6C, 0x9B, 0xD2),
            master_knob_color: Rgb::new(0xE8, 0x3A, 0x4E),
            varispeed_color: STOCK_DIAL,
            velocity_loud_color: Rgb::new(0xff, 0x8d, 0x89),
            velocity_quiet_color: Rgb::new(0x40, 0xbd, 0x51),
            meter_bg_color: Rgb::new(0x0B, 0x0E, 0x0A),
            scope_draw_color: Rgb::new(0xA3, 0xE0, 0x48),
            fx_strip_color: Rgb::new(0xE3, 0xD9, 0xBD),
            input_chip_color: Rgb::new(0xE3, 0xD9, 0xBD),
            fretboard_color: Rgb::new(0x4a, 0x2b, 0x22),
            string_color: Rgb::new(0xC9, 0xC4, 0xBC),
            // **The struct's own answer, which is the DEFAULT theme's** —
            // every colour role above is that theme's, and a name that did
            // not match them would be a desk labelled one thing and painted
            // another. A theme that SHIPS other than this one would be
            // applied in [`Settings::first_launch`], where the roles move
            // with the name.
            theme_name: "Default".to_owned(),
            routes: crate::routing::Routes::default(),
            insert_keys: crate::routing::KeyEdges::default(),
            bypass: std::collections::BTreeSet::new(),
            project_subdir: true,
            prefer_flats: true,
            chord_detection_enabled: true,
            show_chord_strip: false,
            show_piano_note_names: false,
            show_fret_note_names: false,
            window_size_percent: 100,
            monitor_width: 0,
            monitor_usable_h: 0,
            borderless_mode: false,
            keytoggle_enabled: false,
            custom_font_path: None,
            font_choice: crate::fonts::FontChoice::default().key().to_owned(),
            // The leather trim on a Tascam 388, sampled from a photograph of
            // one: the median of the hide rather than its mean, because the
            // photograph is lit and the mean carries the lamp. The light ink is
            // chosen against it at better than 6:1, so the band is comfortable
            // and not merely legible. See `SUPERSEDED_RECORDER_BG`.
            // 97, 55, 58 — the owner's wine, shipped and reset to.
            recorder_bg_color: Rgb {
                r: 97,
                g: 55,
                b: 58,
            },
            chord_text_color: Rgb {
                r: 0xE8,
                g: 0xDC,
                b: 0xC0,
            },
            show_welcome: true,
            welcome_seen: String::new(),
            reastream_enabled: false,
            reastream_identifier: "default".to_owned(),
            reastream_host: "127.0.0.1".to_owned(),
            reastream_port: 58710,
            device_send_enabled: false,
            device_send_name: String::new(),
            show_heart: true,
            heart_color: 0,
            window_x: None,
            window_y: None,
            teach_apply_all_keys: true,
            show_fretboard: false,
            fretboard_tuning: "Standard".to_owned(),
            fretboard_custom_name: None,
            fretboard_custom_open: None,
            fretboard_capo: 0,
            fretboard_wood: crate::fretboard_panel::Wood::default().key().to_owned(),
            capo_style: crate::fretboard_panel::CapoStyle::default()
                .key()
                .to_owned(),
            theory_order: String::new(),
            theory_follow_midi: true,
            theory_frames: true,
            theory_brightness: 100,
            staff_set: "grand".to_owned(),
            staff_note_names: true,
            staff_key: 0,
            show_piano: true,
            custom_staff_set: None,
            plugin_paths: Vec::new(),
            show_camera_pane: false,
            camera_pane_left: false,
            show_recorder: false,
            record_dir: None,
            project_dir: None,
            export_dir: None,
            preset_dir: None,
            irs_dir: None,
            analyzer: String::new(),
            media_root_v20: false,
            reader_mode_v20: false,
            master_mono: false,
            video_default_applied: false,
            shows_default_applied: false,
            record_open_when_done: false,
            record_take_name: None,
            record_camera_uid: None,
            record_audio_device: None,
            audio_output_device: None,
            record_input_channels: Vec::new(),
            auto_exposed: Vec::new(),
            unreadable: None,
            record_extra_inputs: Vec::new(),
            record_input_off: false,
            record_count_in_beats: 4,
            record_count_in_bars: 1,
            record_time_signature: "4/4".to_owned(),
            record_count_in_in_take: false,
            record_buffer_frames: 0,
            record_sample_rate: 0,
            audio_system: String::new(),
            video_defaults_lowered: false,
            drums_gain: 1.0,
            drums_pan: 0.0,
            auto_palette: true,
            palette_choice: 0,
            // **AUTO, not off.** The owner's ruling once the knob had been
            // measured: a negative is the auto sentinel and the engine
            // resolves it per callback from the buffer size, landing on the
            // best fixed value at every buffer and never worse. Off was the
            // right default only while the feature was new and unproven.
            // See `Settings::render_ahead_ms` and `Renderer::resolve_grain`.
            render_ahead_ms: -1.0,
            open_view: 0,
            palette_auto: true,
            // **Row 0 ships as the DRUMPAD, row 1 as Tangent Keys**, and the
            // rest of the legacy width vacant: see [`shipped_rows`].
            rows: shipped_rows(),
            // Nothing written down: the app resolves the shipped rule once.
            // See the field.
            arm_unsaid: true,
            reverb_mix: 0.0,
            delay_mix: 0.0,
            chorus_mix: 0.0,
            phaser_mix: 0.0,
            hpf_mix: 0.0,
            lpf_mix: 1.0,
            gain_mix: 0.0,
            // In circuit at a −1 dBFS ceiling; see the constant for why.
            limiter_mix: f64::from(crate::recorder::LIMITER_SHIPS_AT),
            effect_params: Map::new(),
            dx7_cartridge: String::new(),
            dx7_patch: 0,
            keys_patch: 0,
            metronome_gain: 0.5,
            master_gain: 1.0,
            lufs_window: crate::recorder::LoudnessWindow::default(),
            varispeed: crate::varispeed::Varispeed::default(),
            start_stop: crate::motor::StartStop::default(),
            midi_controls: crate::control_map::ControlList::default(),
            desk_midi_controls: crate::control_map::ControlList::default(),
            track_gain: 1.0,
            bus_effect: None,
            guitar_intervals: true,
            fx_return_gain: 1.0,
            // Row 0's first bay holds the DRUMPAD, and row 1's holds Tangent
            // Keys, whose sound 0 (Intimate Grand, `KeysSel::default`) is a
            // fresh install's sound, on the shipped rows' identity ids (see
            // [`shipped_rows`] for the order). It was the built-in DX7 until
            // 5.2; see `dialogs::SHIPPED_PIANOS`.
            plugins: {
                use crate::desk_id::{Node, Rack, SeatBay, TrackId};
                let first = |row: u32| SeatBay::new(Node::Track(TrackId(row)), Rack::Chain(0), 0);
                std::collections::BTreeMap::from([
                    (first(0), crate::dialogs::DRUMPAD_PATH.to_owned()),
                    (first(1), crate::dialogs::KEYS_PATH.to_owned()),
                ])
            },
            input_alias: String::new(),
            input_alias_for: None,
            // Nothing named, painted, sent, muted, soloed or flipped.
            specials: crate::desk_model::Specials::default(),
            show_take_summary: true,
            track_path: String::new(),
            project_path: String::new(),
            arr_snap: true,
            arr_tempo_lane: false,
            labs_folder_seen: false,
            // 1/4 out of the box, both grids — the owner's default.
            arr_grid_exp: -2,
            arr_header_w: 0.0,
            // **Auto out of the box** — derived from the WINDOW, so the box
            // shows a sensible density on a laptop and on a 5K alike, and the
            // same density again when either one is maximised. Zero is the
            // sentinel; Shift+wheel writes a concrete count and makes it a
            // choice. See `mixer_visible`'s doc and `app::default_arr_visible`.
            mixer_visible: 0,
            arr_visible: 0,
            arr_visible_at: 0.0,
            mixer_visible_at: 0.0,
            // Three octaves of keys, the editor's long-standing default.
            midi_keys_visible: 36,
            midi_editor_floating: false,
            midi_editor_window: false,
            midi_editor_window_x: None,
            midi_editor_window_y: None,
            midi_editor_window_w: None,
            midi_editor_window_h: None,
            melody_window_x: None,
            melody_window_y: None,
            melody_window_w: None,
            melody_window_h: None,
            melody_stacked: false,
            melody_snap: true,
            // A sixteenth: a note is moved by less than a clip is.
            melody_grid_exp: -4,
            melody_triplet: false,
            melody_swing_pct: 0.0,
            melody_dark: true,
            melody_across_s: 0.0,
            midi_snap: true,
            // 1/4, matching the arrange grid's own default.
            // **-3, and it is the same grid it always was.** The ladder in
            // `grid_quarters` gained a half-note rung, so every division
            // below it moved one place down the exponent; -3 is now the
            // eighth note that -2 used to be. The editor opens on exactly
            // what it opened on before — only the box's label changed, and
            // it changed from a lie to the truth.
            midi_grid_exp: -3,
            midi_swing: false,
            // The arrange field ships LIGHT (owner, 2026-10-11: "default
            // should still be light until changed and or saved"); a saved
            // choice wins. The editor still ships dark, the theory surfaces
            // light.
            arr_dark: false,
            media_default_dir: String::new(),
            drumpad_page: 2,
            drumpad_window: false,
            drumpad_window_x: None,
            drumpad_window_y: None,
            // The editor SHIPPED dark — its warm browns are the dark face
            // now, and its light face is the arrange view's greys.
            me_dark: true,
            midi_swing_pct: 66.7,
            midi_quantize_pct: 100.0,
            quantize_grid_exp: -3,
            quantize_triplet: false,
            quantize_swing_pct: 50.0,
            quantize_window_ms: 0.0,
            quantize_sensitivity: 0.5,
            quantize_fit: String::new(),
            // A quiet default: enough to be heard as a hand rather than a
            // grid, not enough to be heard as a mistake.
            midi_humanize_timing: 25,
            midi_humanize_vel: 15,
            midi_triplet: false,
            midi_draw_mode: false,
            midi_pedal_lane: false,
            arr_master_row: true,
            heart_animate: true,
            heart_slot: 0,
            transpose: 0,
            show_transpose: true,
            metronome_on: false,
            metronome_div: 1,
            click_sample: String::new(),
            metronome_in_take: false,
            record_hide_elapsed: false,
            record_export: crate::recorder::ExportSpec::default(),
            extra: Map::new(),
        }
    }
}

/// How much of the settings a reset puts back.
///
/// **One row became six, because "Reset Settings to Default" was answering a
/// question nobody asks.** It destroyed all one hundred and sixty-four fields
/// — the desk, every colour, the chosen audio interface and camera, the
/// record folder, and `project_path`, which defaults to empty and so silently
/// orphaned the open session at the next launch — from a row sitting directly
/// under About in every context menu the app opens, with no confirmation.
///
/// The overwhelmingly common real intent is "undo what I did to the colours".
/// A confirmation in front of the old behaviour would have made that intent
/// cost the user their audio setup slightly less often. Naming the scopes
/// makes it cost them nothing.
///
/// The five parts partition the struct: every field belongs to exactly one,
/// except `strip_colors` which belongs to two, and the ten bookkeeping fields
/// that belong to none and must never be reset (`extra`, the migration
/// flags). `the_scopes_together_are_everything` is what keeps that true — a
/// field added to `Settings` and to no scope fails it by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetScope {
    Colours,
    Layout,
    Playing,
    Desk,
    Devices,
    Everything,
    /// **The default TEMPLATE, on disk.** Appended at the END, this enum's
    /// law — and the only scope that touches no setting at all.
    ///
    /// The template is what every launch opens and every New is cloned from,
    /// and it lives in the user's Projects folder rather than in the app. So
    /// a template that has been written over is not something a reinstall can
    /// fix, and until this row there was no way to fix it from inside either.
    /// The owner's had a whole four-track session saved into it and reported
    /// the symptom: "startup project is NOT loaded from the default template,
    /// but rather a stale state from earlier on."
    ///
    /// The doors that let that happen are shut now (see
    /// `app::inside_template_shelf`), but shutting them does not heal a
    /// template already written over — which is the answer to "will this be a
    /// problem for testers upgrading from older versions": for anyone whose
    /// template is already wrong, yes, and this row is what they do about it.
    Template,
}

impl ResetScope {
    /// Every scope, in the order the menu offers them: the four narrow ones
    /// a person actually wants, then the one that used to be the only one.
    pub const ALL: [ResetScope; 7] = [
        ResetScope::Colours,
        ResetScope::Layout,
        ResetScope::Playing,
        ResetScope::Desk,
        ResetScope::Devices,
        // **Before `Everything`, though the VARIANT is appended after it.**
        //
        // This array is the order the MENU offers, not an identity — the
        // enum's own order is the append-only one. `Everything` stays the
        // last row because it is the nuclear one and
        // `learning_block_sits_after_the_teach_block` pins it there, and a
        // narrow scope listed below it would read as narrower still.
        //
        // It also does not belong INSIDE `Everything`: that row is defined as
        // "all five of the above at once", it says so on screen, and a reset
        // of the colours must never take somebody's template with it.
        ResetScope::Template,
        ResetScope::Everything,
    ];

    /// The five parts, without `Everything` — what the exhaustiveness test
    /// walks, and what `Everything` is defined as applying all of.
    pub const PARTS: [ResetScope; 5] = [
        ResetScope::Colours,
        ResetScope::Layout,
        ResetScope::Playing,
        ResetScope::Desk,
        ResetScope::Devices,
    ];

    /// The menu row. Ends in an ellipsis because every one of them opens a
    /// confirmation — the app's own convention for a row that asks before it
    /// acts.
    pub fn row(self) -> &'static str {
        match self {
            ResetScope::Colours => "Colours and Theme...",
            ResetScope::Layout => "Layout and Windows...",
            ResetScope::Playing => "Playing and Theory...",
            ResetScope::Desk => "The Desk...",
            ResetScope::Devices => "Devices and Folders...",
            ResetScope::Everything => "Everything...",
            ResetScope::Template => "The Default Template...",
        }
    }

    /// The confirmation's title.
    pub fn title(self) -> &'static str {
        match self {
            ResetScope::Colours => "Reset Colours and Theme",
            ResetScope::Layout => "Reset Layout and Windows",
            ResetScope::Playing => "Reset Playing and Theory",
            ResetScope::Desk => "Reset the Desk",
            ResetScope::Devices => "Reset Devices and Folders",
            ResetScope::Everything => "Reset Everything",
            ResetScope::Template => "Reset the Default Template",
        }
    }

    /// What it will do, in the words somebody would use for it.
    pub fn body(self) -> &'static str {
        match self {
            ResetScope::Colours => {
                "This puts every colour, the theme and the font back to how \
                 Tangent came, and lets the channels take their colours from \
                 the theme again."
            }
            // **Its opening SIZE, and not its position.** The size is asked
            // of the window on the spot (`TangentApp::reset_settings`); a
            // position there is nothing to ask for - a fresh install opens
            // wherever the system puts a new window - and the window stays
            // where it is on screen, so the sentence no longer promises it.
            ResetScope::Layout => {
                "This puts the window back to its opening size and shows the \
                 bands a fresh install shows."
            }
            ResetScope::Playing => {
                "This puts the tuning, capo, key, note names, grids, snap, \
                 swing and transpose back to how Tangent came."
            }
            ResetScope::Desk => {
                "This empties every channel: names, colours, inputs, inserts, \
                 sends, faders, pans, mutes, solos, the routes, the buses, \
                 the effects, and the built-in instrument's patch. It also \
                 clears this project's MIDI assignments."
            }
            ResetScope::Devices => {
                "This forgets your audio interface, camera and inputs, and \
                 the MIDI assignments that hold in every project. It puts \
                 the record folder and the open project back to their \
                 defaults."
            }
            ResetScope::Everything => {
                "This puts all five of the above back at once: colours, \
                 layout, playing, the desk, and your devices and folders, \
                 with every MIDI assignment - and then opens a fresh session from the default template, \
                 so the desk you are left looking at is the one a new \
                 install shows. Changes to the open project since its last \
                 save are discarded, as the save prompt's Discard does."
            }
            ResetScope::Template => {
                "Every launch opens the default template, and every New is a \
                 copy of it. This puts its DESK back to the one Tangent \
                 ships with. Use it if the app keeps starting on a session \
                 you recognise instead of a clean one. The open session is \
                 then replaced by a fresh one from it, and unsaved changes \
                 are asked about first."
            }
        }
    }

    /// What survives. Its own line, because the reason this row was
    /// frightening is that it never said.
    pub fn kept(self) -> &'static str {
        // The three that survive ANY reset are named every time: taught
        // chords live in `overrides.json`, saved themes in the `user themes`
        // folder, and neither is written by a reset. Projects on disk are
        // never touched by any of this.
        match self {
            ResetScope::Colours => {
                "Kept: the desk, your devices, the record folder, the open \
                 project, your taught chords, and your saved theme files."
            }
            ResetScope::Layout => {
                "Kept: every colour, the desk, your devices, the record \
                 folder, the open project, and your taught chords."
            }
            ResetScope::Playing => {
                "Kept: every colour, the desk, your devices, the open \
                 project, and your taught chords."
            }
            ResetScope::Desk => {
                "Kept: your devices, the MIDI assignments that hold in every \
                 project, the record folder, the open project, every \
                 recording you have made, your taught chords, and your saved \
                 theme files."
            }
            ResetScope::Devices => {
                "Kept: every colour, the desk, this project's MIDI \
                 assignments, your projects and recordings on disk, and your \
                 taught chords."
            }
            ResetScope::Everything => {
                "Kept: your projects and recordings on disk, your taught \
                 chords, and your saved theme files. Nothing you have \
                 recorded is deleted."
            }
            ResetScope::Template => {
                "Kept: the template's drum kit and its samples, and every \
                 project you have ever saved. This changes no setting at \
                 all - only the template's own desk."
            }
        }
    }
}

/// The pitch dial as it ships: the app's own cream.
const STOCK_DIAL: Rgb = Rgb { r: 0xE8, g: 0xDC, b: 0xC0 };

/// The pitch dial of the theme called `name`, one that ships or one that used
/// to, or the stock one where there is no such theme: what a settings file that
/// does not name the dial's colour means.
fn theme_dial(name: &str) -> Rgb {
    let named = |all: Vec<crate::theme::Theme>| all.into_iter().find(|t| t.name == name);
    let theme = named(crate::theme::factory()).or_else(|| named(crate::theme::retired()));
    theme.and_then(|t| t.varispeed).unwrap_or(STOCK_DIAL)
}

impl Settings {
    /// The colour a theme named for `role` in DARK mode, if it named one.
    ///
    /// The one door every panel's dark-mode branch goes through: ask first,
    /// derive only when the answer is `None`. Roles are spelled exactly as a
    /// theme file spells them — see `theme::ROLES`.
    pub fn dark_role(&self, role: &str) -> Option<Rgb> {
        self.dark_roles.get(role).copied()
    }

    /// `dark_role`, but only when `dark` is set — for the panels that carry
    /// their own dark flag rather than reading `dark_mode`.
    pub fn dark_role_if(&self, dark: bool, role: &str) -> Option<Rgb> {
        if dark { self.dark_role(role) } else { None }
    }


    /// Which staves the sheet music band is showing.
    pub fn staff_set(&self) -> crate::staff::StaffSet {
        crate::staff::StaffSet::from_key(&self.staff_set)
    }

    pub fn set_staff_set(&mut self, set: &crate::staff::StaffSet) {
        self.staff_set = set.key();
    }
    /// Literal `~/.config/tangent/settings.json` on every platform (parity).
    ///
    /// **Under `cargo test` this is redirected to a temporary directory.** It
    /// has to be: several tests exercise code paths that save, and they were
    /// therefore rewriting the developer's real settings — colours, tunings,
    /// window positions and all — every time the suite ran. It also made
    /// `a_plugin_does_not_write_the_shared_settings_file` flaky, because it
    /// reads the file before and after and another test running in parallel
    /// would change it in between. A test that mutates the machine it runs on
    /// is a test nobody can trust twice.
    /// **A channel with an input bound and no KIND cannot exist**, and this
    /// is what says so about a desk that already has one.
    ///
    /// "The input IS the kind" is the model (`set_channel_input_spec`, the
    /// owner's REAPER ruling): a non-empty spec makes the channel Audio or
    /// MIDI, an empty one makes it neither. `remove_channel` broke that in
    /// one direction — it cleared the kind, the added-bit, the name, the
    /// colour, the clips and the bays, and left `channel_inputs` holding the
    /// interface channel the deleted track used to listen to.
    ///
    /// What that produces is a slot nothing can repair by hand. It is not
    /// "used", so the desk draws it as an empty plus; press the plus and
    /// `add_bare_track` sets the added-bit WITHOUT touching the kind, so the
    /// strip comes back wearing switches, its R toggles, its arm bit sets —
    /// and `audio_ordinal` still answers `None`, because that asks for
    /// `ChannelKind::Audio`. The result is a track that looks armed and can
    /// never monitor or record, which is how the owner found it: "track 8 in
    /// a folder no longer works for record arming and monitoring ... it
    /// worked for another track then it now won't work at all."
    ///
    /// **The orphan INPUT goes, not the other way round.** Deriving the kind
    /// from the leftover string would resurrect a track somebody deleted —
    /// on their template, on every launch, without being asked. The removal's
    /// intent was that the track is gone; this finishes the job it left half
    /// done. Rebinding is one press of the chip and it now works, which is
    /// the state the model always promised.
    ///
    /// Answers how many it healed, so a caller can say so.
    pub fn heal_orphan_inputs(&mut self) -> usize {
        let mut healed = 0;
        for row in &mut self.rows {
            if row.kind.is_none() && !row.input.is_empty() {
                row.input.clear();
                // The device set follows the string, exactly as it does at
                // the binding: a set on a channel with no input is
                // meaningless.
                crate::recorder::reconcile_midi_input(&mut row.midi, &row.input);
                healed += 1;
            }
        }
        healed
    }

    pub fn path() -> PathBuf {
        // **An override honoured in EVERY build, not just this crate's tests.**
        //
        // `#[cfg(test)]` below only applies while `tangent-ui` itself is being
        // compiled for test. A test in the BINARY crate links an ordinary
        // `tangent-ui`, so it takes the branch that finds the real home
        // directory — and any such test that builds an `TangentApp` and runs a
        // frame writes the user's own settings file. That is not theoretical:
        // an offscreen screenshot test did exactly that and emptied the
        // owner's instrument slots.
        if let Some(p) = std::env::var_os("TANGENT_SETTINGS_PATH") {
            return PathBuf::from(p);
        }
        #[cfg(test)]
        {
            return test_path();
        }
        #[cfg(not(test))]
        {
            tangent_core::config::file("settings.json")
        }
    }

    /// Load without an OS answer about screen readers.
    ///
    /// The road in for tests, where nobody asked the OS anything: `false` is
    /// the conservative reading ("no reader is provably attached"), under
    /// which the pre-v20 one-shot behaves exactly as it always has. The
    /// desktop binary, which CAN ask, comes in through
    /// [`Self::load_with_reader`] instead.
    pub fn load() -> Self {
        Self::load_with_reader(false)
    }

    /// Load, knowing whether a screen reader is attached right now.
    ///
    /// The bool feeds [`Self::clear_guessed_reader_mode`], which must not
    /// wipe a deliberate pre-v20 `screen_reader_mode` out from under a
    /// running reader. Plain data across the firewall, like every other
    /// platform fact this crate is handed.
    pub fn load_with_reader(reader_attached_now: bool) -> Self {
        // A settings file that has never existed means nobody has arranged
        // anything yet, so show the app off rather than hiding two thirds of
        // it behind a menu nobody has opened.
        //
        // This is NOT the same question as the one `show_fretboard: false`
        // answers. That default exists because a window that grows on its own
        // AFTER AN UPDATE is a geometry surprise, and that was a real tester
        // complaint in 2.2.0. It is about people who already have a layout.
        // Someone opening Tangent for the first time has no layout to
        // surprise, and every band off means the guitar view and the theory
        // band are invisible features.
        //
        // The two cases really are distinguishable: an absent file, not an
        // unreadable one. Garbage still yields plain defaults, because a
        // corrupt file is not a first launch and quietly rearranging someone's
        // window because their settings failed to parse would be worse.
        let path = Self::path();
        if !path.exists() {
            // A first launch has no camera chosen, so there is nothing for the
            // migration to do — but marking it done stops it looking at an
            // empty file on the second launch.
            let mut s = Self::first_launch();
            s.video_default_applied = true;
            s.shows_default_applied = true;
            // Nothing on disk to keep and nothing wrong written down yet, so
            // both one-shots are done before they start.
            s.media_root_v20 = true;
            s.reader_mode_v20 = true;
            return s;
        }
        // **A file that will not parse is moved aside, not overwritten.**
        //
        // `load_from` answers an unreadable file with plain defaults, and the
        // app then saves those over it the first time anything changes — which
        // is every setting somebody ever chose, gone, with no message. The
        // write side was made atomic to stop a torn file happening; this is the
        // other half, and its own comment up there has named the hazard for
        // several releases.
        //
        // A Linux tester saw the shape of it from the outside: a settings write
        // that recorded every instrument slot as null while the file on disk
        // had one. See `docs/LINUX-4.11-FINDINGS.md`, finding 5.
        //
        // Renamed rather than deleted, so it is recoverable by hand. And what
        // comes up is a FIRST LAUNCH rather than bare defaults: the comment
        // above is right that quietly rearranging somebody's window is worse
        // than not — but their arrangement is gone either way at this point,
        // and a usable app beats a half-empty one.
        let mut s = match Self::load_report(&path) {
            Ok(mut s) => {
                s.keep_refused_desk(&path);
                s
            }
            Err(why) => {
                let aside = path.with_extension("json.unreadable");
                // **Said, in both places.** The log line is for the report
                // that arrives a week later; the note is for the person
                // sitting in front of a desk that has just reset itself.
                let moved = std::fs::rename(&path, &aside).is_ok();
                log::warn!(
                    "settings: {} could not be read ({why}); {} - starting from a first launch",
                    path.display(),
                    if moved {
                        format!("set aside as {}", aside.display())
                    } else {
                        "and it could not be set aside either".to_owned()
                    }
                );
                let mut s = Self::first_launch();
                s.video_default_applied = true;
                s.shows_default_applied = true;
                // Nothing on disk to keep and nothing wrong written down yet, so
                // both one-shots are done before they start.
                s.media_root_v20 = true;
                s.reader_mode_v20 = true;
                s.unreadable = Some(format!(
                    "Your settings file could not be read ({why}). {} Starting from a fresh desk.",
                    if moved {
                        format!(
                            "It was set aside as {} beside it.",
                            aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                        )
                    } else {
                        "It could not be set aside, so the next save replaces it.".to_owned()
                    }
                ));
                return s;
            }
        };
        s.apply_video_default();
        s.apply_shows_default();
        // An install with work already in the old place keeps it — see
        // `pin_legacy_media_root`. Saved right away, because the pin is only
        // right while the old folder is still where it was.
        let pinned = s.pin_legacy_media_root();
        let cleared = s.clear_guessed_reader_mode(reader_attached_now);
        if pinned || cleared {
            s.save();
        }
        s
    }

    /// A camera that was chosen before video existed still means video.
    ///
    /// Choosing a camera is the one act in this app with no other purpose —
    /// opening one makes a light come on, and nobody does it to look at a
    /// preview. Everybody who picked one before 3.2.0 did so for a video the
    /// app could not yet produce, so this turns it on for them once.
    fn apply_video_default(&mut self) {
        if self.video_default_applied {
            return;
        }
        self.video_default_applied = true;
        if self.record_camera_uid.is_some() && self.record_export.video == crate::recorder::VideoMode::None {
            self.record_export.video = crate::recorder::VideoMode::Composite;
        }
    }

    /// A spec saved before the panel default changed still says
    /// piano-and-chord, so somebody with every band on would go on getting two
    /// of them.
    fn apply_shows_default(&mut self) {
        if self.shows_default_applied {
            return;
        }
        self.shows_default_applied = true;
        self.record_export.composite.shows = crate::recorder::DisplayShows::default();
    }

    /// What a brand-new install opens with: everything on.
    ///
    /// The Recorder is in here too, and it carries one consequence worth
    /// knowing: the band opens an audio input so the meter is live, which means
    /// macOS raises its microphone prompt on first launch rather than at the
    /// moment somebody asks to record. That is the price of the recorder being
    /// visible rather than hidden behind a menu nobody opens, and it is the
    /// trade the owner chose.
    pub fn first_launch() -> Self {
        let s = Self {
            show_fretboard: true,
            theory_order: crate::theory_panel::Views::all().keys(),
            show_recorder: true,
            ..Self::default()
        };
        // **The Default theme ships**, and this is where a shipped theme
        // would be APPLIED if it were another one: nothing re-reads
        // `theme_name` to paint a desk — the roles ARE the settings and the
        // name is the label beside them — so a different shipped theme has
        // to be applied here, where "what does a fresh install wear" and
        // "what does Reset everything go back to" are the same answer
        // (`Settings::reset` takes its values from this function). It was
        // Centennial for a day; the owner: "change the default theme back
        // to the original Default theme. Also make sure reset all sets it as
        // well." Default's roles are the struct's own, so there is nothing
        // to apply. Dark mode is unchanged and ships on.
        // The built-in needs no seeding here: the default desk already
        // carries it, in channel 1's first bay. One definition of "the
        // instrument that ships", and `Settings::default` is it.
        s
    }

    /// A settings file, or plain defaults if it cannot be used.
    ///
    /// **The read half of `save_to`, kept because it is named as one with
    /// it.** Three comments in this file explain themselves by pointing at
    /// the pair — the hand-serialised shape at `fretboard_custom_name`, the
    /// move-aside note in `load` ("`load_from` answers an unreadable file
    /// with plain defaults, and the app then saves those over it"), and the
    /// temp-dir note in the tests. `load` reaches the same code through
    /// `load_report`, because it needs the reason as well as the answer,
    /// which is why nothing calls this one today.
    #[allow(dead_code)]
    fn load_from(path: &std::path::Path) -> Self {
        Self::try_load_from(path).unwrap_or_default()
    }

    /// Read a settings file, or `None` if there is one and it cannot be used.
    ///
    /// The distinction matters: "no file" is a first launch, and "a file I
    /// cannot read" is somebody's settings that must not be written over. See
    /// [`Settings::load`].
    fn try_load_from(path: &std::path::Path) -> Option<Self> {
        Self::load_report(path).ok()
    }

    /// The same, saying WHY when it cannot: the read error or the parse
    /// error, in serde's own words with the line and column.
    fn load_report(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Ok(Self::from_map(parse_object(&text)?))
    }

    /// Round-trip through the same JSON the settings file holds.
    ///
    /// Deliberately the same text as the file, unknown keys and all, so a
    /// round trip proves what the file would keep without touching a file:
    /// the tests' road. It was also the road the retired VST3 kept its
    /// settings by, inside a DAW project, and the era corpus still reads the
    /// blobs it saved.
    pub fn to_json(&self) -> String {
        Value::Object(self.to_map()).to_string()
    }

    /// The inverse, forgiving in the same way the file loader is: anything
    /// unreadable yields defaults rather than an error. A desk the reader
    /// refused is left in `desk_refused` for the caller, as `from_map`
    /// leaves it for the file road's `keep_refused_desk`.
    pub fn from_json(text: &str) -> Self {
        match parse_object(text) {
            Ok(map) => Self::from_map(map),
            Err(_) => Self::default(),
        }
    }

    /// See `recorder::reconcile_midi_inputs` — the rule lives beside the
    /// type, because the project document reconciles the same two values and
    /// two copies of this would be two answers.
    fn reconcile_midi_inputs(&mut self) {
        for row in &mut self.rows {
            crate::recorder::reconcile_midi_input(&mut row.midi, &row.input);
        }
    }

    fn from_map(mut map: Map<String, Value>) -> Self {
        let mut s = Self::default();
        // Whether the FILE carried an explicit theory order. A file that did
        // not is one written before the band was a list, and only such a file
        // is migrated from the three bools — see `migrate_from`.
        let mut saw_order = false;
        // Absent means version 0 — every file every build before this one
        // wrote. Removed from the map like every other known key, so it does
        // not also survive in `extra` and get written twice. `shift_remove`
        // like every other known key too: this one sits right before the
        // preserved extras in a file this build wrote, so a swap_remove
        // rotated the LAST extra into its slot on every load — the exact
        // churn the rule below exists to prevent.
        let was = map
            .shift_remove("settings_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        // **A format-2 desk is dispatched on its SHAPE, never on the stamp**
        // (`desk_format::is_format2`), and every legacy desk key beside it is
        // consumed unread: a format-2 file never writes one, so one found
        // here is a stranger's or a hand-edit's, and reading it would run
        // the era lifts (and raise their shelf shuffles) over a desk that
        // has none. The legacy chain below then sees no desk at all and
        // leaves the default standing; `adopt_format2_desk` replaces it.
        let desk2 = match map.get("desk") {
            Some(d) if crate::desk_format::is_format2(d) => map.shift_remove("desk"),
            _ => None,
        };
        if desk2.is_some() {
            for key in LEGACY_DESK_KEYS {
                let _ = map.shift_remove(key);
            }
        }

        let take_bool = |map: &mut Map<String, Value>, key: &str, dst: &mut bool| {
            if let Some(v) = map.shift_remove(key) {
                if let Some(b) = v.as_bool() {
                    *dst = b;
                }
            }
        };
        take_bool(&mut map, "dark_mode", &mut s.dark_mode);
        take_bool(&mut map, "prefer_flats", &mut s.prefer_flats);
        take_bool(
            &mut map,
            "chord_detection_enabled",
            &mut s.chord_detection_enabled,
        );
        take_bool(&mut map, "show_chord_strip", &mut s.show_chord_strip);
        take_bool(&mut map, "show_piano_note_names", &mut s.show_piano_note_names);
        take_bool(&mut map, "show_fret_note_names", &mut s.show_fret_note_names);
        take_bool(&mut map, "borderless_mode", &mut s.borderless_mode);
        // **The popout windows' keys are not read any more.** Nothing has
        // detached since 4.82.0 and the windows are gone, so
        // `chord_window_detached`, `fretboard_detached`, `theory_detached`,
        // `recorder_detached` and the geometry that placed them
        // (`detached_chord_*`, `fretboard_win_*`, `theory_win_*`,
        // `recorder_win_*`) are left in `extra` like any key this build does
        // not know, and carried through unread. A file that still says
        // `theory_detached: true` opens with the band in the window, because
        // nothing reads it.
        take_bool(&mut map, "keytoggle_enabled", &mut s.keytoggle_enabled);

        let take_color = |map: &mut Map<String, Value>, key: &str, dst: &mut Rgb| {
            if let Some(v) = map.shift_remove(key) {
                if let Some(c) = v.as_str().and_then(Rgb::parse) {
                    *dst = c;
                }
            }
        };
        if let Some(Value::Object(d)) = map.shift_remove("dark_roles") {
            for (role, v) in d {
                if let Some(c) = v.as_str().and_then(Rgb::parse) {
                    s.dark_roles.insert(role, c);
                }
            }
        }
        take_color(&mut map, "background_color", &mut s.background_color);
        take_color(
            &mut map,
            "white_key_idle_color",
            &mut s.white_key_idle_color,
        );
        take_color(
            &mut map,
            "black_key_idle_color",
            &mut s.black_key_idle_color,
        );
        take_color(
            &mut map,
            "white_key_active_color",
            &mut s.white_key_active_color,
        );
        take_color(
            &mut map,
            "black_key_active_color",
            &mut s.black_key_active_color,
        );
        take_color(&mut map, "sustain_color", &mut s.sustain_color);
        take_color(&mut map, "key_separator_color", &mut s.key_separator_color);
        take_color(&mut map, "theory_line_color", &mut s.theory_line_color);
        take_color(&mut map, "interval_text_color", &mut s.interval_text_color);
        take_color(&mut map, "fx_knob_color", &mut s.fx_knob_color);
        take_color(&mut map, "master_knob_color", &mut s.master_knob_color);
        take_color(&mut map, "velocity_loud_color", &mut s.velocity_loud_color);
        take_color(&mut map, "velocity_quiet_color", &mut s.velocity_quiet_color);
        take_color(&mut map, "meter_bg_color", &mut s.meter_bg_color);
        take_color(&mut map, "scope_draw_color", &mut s.scope_draw_color);
        take_color(&mut map, "fx_strip_color", &mut s.fx_strip_color);
        take_color(&mut map, "input_chip_color", &mut s.input_chip_color);
        take_color(&mut map, "fretboard_color", &mut s.fretboard_color);
        take_color(&mut map, "string_color", &mut s.string_color);
        if let Some(v) = map.shift_remove("project_subdir") {
            if let Some(b) = v.as_bool() {
                s.project_subdir = b;
            }
        }
        // **The routes, keys and bypassed bays in the file's own terms**:
        // lanes, strips and seats. Bound to the rows' identities after the
        // desk is adopted, when the rows are known (see `bind_legacy_wiring`).
        let legacy_routes = map.shift_remove("routes").map(|v| crate::routing::LaneRoutes::from_json(&v));
        // Beside the routes it belongs with; absent in every file from
        // before sidechains existed, and absence is simply no keys.
        let legacy_keys = map.shift_remove("insert_keys").map(|v| crate::routing::LaneKeys::from_json(&v));
        // And the bypassed bays, beside them; absent in every file written
        // before the gesture existed, and absence is simply "everything is
        // in circuit" — which is the only safe reading, because the opposite
        // default would open old sessions with plugins silently switched off.
        let legacy_bypass = map.shift_remove("insert_bypass").map(|v| BypassBays::from_json(&v));
        if let Some(v) = map.shift_remove("theme_name") {
            if let Some(t) = v.as_str() {
                s.theme_name = t.to_owned();
            }
        }
        // Behind the theme's name, because a file that says nothing about the
        // dial means the dial that theme has: see where it is written.
        s.varispeed_color = theme_dial(&s.theme_name);
        take_color(&mut map, "varispeed_color", &mut s.varispeed_color);

        if let Some(n) = map.shift_remove("monitor_width").and_then(|v| v.as_i64()) {
            // A stored width outside anything a display has is a file to
            // ignore rather than a window to open off-screen.
            s.monitor_width = if (320..=32_768).contains(&n) { n } else { 0 };
        }
        if let Some(n) = map.shift_remove("monitor_usable_h").and_then(|v| v.as_i64()) {
            // Same guard, same reason: a height from a file that has been
            // hand-edited or carried off another machine must not be able to
            // pin the window to a hundred points.
            s.monitor_usable_h = if (240..=32_768).contains(&n) { n } else { 0 };
        }
        if let Some(v) = map.shift_remove("window_size_percent") {
            if let Some(n) = v.as_i64() {
                if n > 0 {
                    s.window_size_percent = n;
                }
            }
        }
        if let Some(v) = map.shift_remove("custom_font_path") {
            if let Some(p) = v.as_str() {
                s.custom_font_path = Some(p.to_owned());
            }
        }
        if let Some(v) = map.shift_remove("font_choice") {
            if let Some(f) = v.as_str() {
                // Stored verbatim; an unknown key resolves to Courier at use.
                s.font_choice = f.to_owned();
            }
        }
        if let Some(v) = map.shift_remove("recorder_bg_color") {
            if let Some(c) = v.as_str().and_then(Rgb::parse) {
                s.recorder_bg_color = c;
            }
        }
        if let Some(v) = map.shift_remove("chord_text_color") {
            if let Some(c) = v.as_str().and_then(Rgb::parse) {
                s.chord_text_color = c;
            }
        }
        if let Some(v) = map.shift_remove("show_welcome") {
            if let Some(b) = v.as_bool() {
                s.show_welcome = b;
            }
        }
        // A file that does not say is older than the key: version "0".
        s.welcome_seen = map
            .shift_remove("welcome_seen")
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "0".to_owned());
        if let Some(v) = map.shift_remove("reastream_enabled") {
            if let Some(b) = v.as_bool() {
                s.reastream_enabled = b;
            }
        }
        if let Some(v) = map.shift_remove("reastream_identifier") {
            if let Some(t) = v.as_str() {
                s.reastream_identifier = t.to_owned();
            }
        }
        if let Some(v) = map.shift_remove("reastream_host") {
            if let Some(t) = v.as_str() {
                s.reastream_host = t.to_owned();
            }
        }
        if let Some(v) = map.shift_remove("reastream_port") {
            if let Some(n) = v.as_i64() {
                s.reastream_port = n;
            }
        }
        if let Some(v) = map.shift_remove("show_take_summary") {
            if let Some(b) = v.as_bool() {
                s.show_take_summary = b;
            }
        }
        if let Some(v) = map.shift_remove("show_heart") {
            if let Some(b) = v.as_bool() {
                s.show_heart = b;
            }
        }
        if let Some(v) = map.shift_remove("heart_color") {
            if let Some(n) = v.as_i64() {
                s.heart_color = n;
            }
        }

        // Geometry keys are optional and stay absent until something is placed,
        // so a hand-written file without them still gets computed defaults
        // rather than a stored zero. Negative coordinates are legitimate on
        // multi-monitor setups, so no sign check here; placement is clamped to
        // the monitor at the point of use instead.
        let take_opt_i64 = |map: &mut Map<String, Value>, key: &str, dst: &mut Option<i64>| {
            if let Some(v) = map.shift_remove(key) {
                if let Some(n) = v.as_i64() {
                    *dst = Some(n);
                }
            }
        };
        take_opt_i64(&mut map, "window_x", &mut s.window_x);
        take_opt_i64(&mut map, "window_y", &mut s.window_y);
        // Absent in every file written before the window could be resized,
        // which is what `Option` is for here.
        take_bool(&mut map, "screen_reader_mode", &mut s.screen_reader_mode);
        take_opt_i64(&mut map, "window_w", &mut s.window_w);
        take_opt_i64(&mut map, "window_h", &mut s.window_h);
        take_bool(
            &mut map,
            "teach_apply_all_keys",
            &mut s.teach_apply_all_keys,
        );
        take_bool(&mut map, "show_fretboard", &mut s.show_fretboard);
        // The three bools this used to be. Read but never written: they are
        // the input to the version-4 migration and nothing else. See
        // `migrate_from`.
        let mut legacy = [false; 3];
        take_bool(&mut map, "theory_circle", &mut legacy[0]);
        take_bool(&mut map, "theory_tonnetz", &mut legacy[1]);
        take_bool(&mut map, "theory_triangles", &mut legacy[2]);
        // 4.0.0's `show_staff`, which shipped the sheet music as a band of its
        // own with a key and a menu row. Read here so that somebody who turned
        // it OFF is not handed it back by the migration below — the evidence of
        // their choice would otherwise sit unread in `extra` for ever.
        let mut legacy_staff = true;
        take_bool(&mut map, "show_staff", &mut legacy_staff);
        if let Some(v) = map.shift_remove("theory_order") {
            if let Some(k) = v.as_str() {
                s.theory_order = k.to_owned();
                saw_order = true;
            }
        }
        take_bool(&mut map, "theory_follow_midi", &mut s.theory_follow_midi);
        take_bool(&mut map, "theory_frames", &mut s.theory_frames);
        if let Some(n) = map.shift_remove("theory_brightness").and_then(|v| v.as_i64()) {
            let [most, .., least] = crate::theory_panel::BRIGHTNESS;
            s.theory_brightness = n.clamp(i64::from(least), i64::from(most)) as u8;
        }
        if let Some(Value::Array(v)) = map.shift_remove("plugin_paths") {
            s.plugin_paths = v
                .into_iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .filter(|x| !x.trim().is_empty())
                .collect();
        }
        take_bool(&mut map, "staff_note_names", &mut s.staff_note_names);
        if let Some(n) = map.shift_remove("staff_key").and_then(|v| v.as_i64()) {
            s.staff_key = (n as i32).clamp(-crate::staff::MAX_KEY, crate::staff::MAX_KEY);
        }
        if let Some(v) = map.shift_remove("staff_set") {
            if let Some(k) = v.as_str() {
                s.staff_set = k.to_owned();
            }
        }
        if let Some(v) = map.shift_remove("custom_staff_set") {
            s.custom_staff_set = v.as_str().map(str::to_owned).filter(|k| !k.is_empty());
        }
        take_bool(&mut map, "show_camera_pane", &mut s.show_camera_pane);
        take_bool(&mut map, "camera_pane_left", &mut s.camera_pane_left);
        if let Some(v) = map.shift_remove("capo_style") {
            if let Some(t) = v.as_str() {
                s.capo_style = t.to_owned();
            }
        }
        if let Some(Value::String(v)) = map.shift_remove("fretboard_custom_name") {
            s.fretboard_custom_name = Some(v);
        }
        if let Some(Value::String(v)) = map.shift_remove("fretboard_custom_open") {
            s.fretboard_custom_open = Some(v);
        }
        if let Some(v) = map.shift_remove("fretboard_tuning") {
            if let Some(t) = v.as_str() {
                s.fretboard_tuning = t.to_owned();
            }
        }
        if let Some(v) = map.shift_remove("fretboard_capo") {
            if let Some(n) = v.as_i64() {
                s.fretboard_capo = n;
            }
        }
        if let Some(v) = map.shift_remove("fretboard_wood") {
            if let Some(t) = v.as_str() {
                s.fretboard_wood = t.to_owned();
            }
        }

        // ── the recorder ────────────────────────────────────────────────────
        take_bool(&mut map, "show_recorder", &mut s.show_recorder);
        let take_opt_str = |map: &mut Map<String, Value>, key: &str, dst: &mut Option<String>| {
            if let Some(Value::String(v)) = map.shift_remove(key) {
                // An empty string is not a path, a uid or a name. Written by
                // hand or by an earlier build clearing a field, it would
                // otherwise be "chosen" and resolve to the process's working
                // directory the first time a take was written.
                if !v.trim().is_empty() {
                    *dst = Some(v);
                }
            }
        };
        take_opt_str(&mut map, "record_dir", &mut s.record_dir);
        take_opt_str(&mut map, "project_dir", &mut s.project_dir);
        take_opt_str(&mut map, "export_dir", &mut s.export_dir);
        take_bool(&mut map, "media_root_v20", &mut s.media_root_v20);
        take_bool(&mut map, "reader_mode_v20", &mut s.reader_mode_v20);
        take_bool(&mut map, "master_mono", &mut s.master_mono);
        take_bool(
            &mut map,
            "record_open_when_done",
            &mut s.record_open_when_done,
        );
        take_bool(
            &mut map,
            "video_default_applied",
            &mut s.video_default_applied,
        );
        take_bool(
            &mut map,
            "shows_default_applied",
            &mut s.shows_default_applied,
        );
        take_opt_str(&mut map, "record_take_name", &mut s.record_take_name);
        take_opt_str(&mut map, "record_camera_uid", &mut s.record_camera_uid);
        take_opt_str(&mut map, "record_audio_device", &mut s.record_audio_device);
        take_opt_str(&mut map, "audio_output_device", &mut s.audio_output_device);
        take_opt_str(&mut map, "bus_effect", &mut s.bus_effect);
        // **A NEW key, because the old one's numbers mean something else
        // now.** The palette went from eight colours to twenty-seven, which
        // renumbered every index anybody had already saved: a desk with a teal
        // microphone and a violet backing track came back dark red and brown.
        //
        // So `strip_colors` is read through the map that says where each of
        // the eight went, and `strip_colors_v2` is written. A file with both
        // is a downgrade and back, and the newer key wins — which is the same
        // bargain every other renamed key here makes.
        // **At the FILE's length, not at today's.** See `LegacyDesk`: the
        // clamp has to happen after the migration, or a desk that shrinks
        // destroys the rows past the new end before anything can move them.
        let mut desk = LegacyDesk {
            standing: crate::desk_legacy::dense_bays(&s.plugins, &s.desk_ids()),
            ..LegacyDesk::default()
        };
        for (key, migrate) in [("strip_colors", true), ("strip_colors_v2", false)] {
            let Some(Value::Array(v)) = map.shift_remove(key) else {
                continue;
            };
            desk.colors = v
                .iter()
                .take(LEGACY_MAX_STRIPS + 1)
                .map(|x| {
                    let n = x.as_i64().unwrap_or(0);
                    let n = if migrate {
                        let old = n.rem_euclid(crate::mixer_panel::PALETTE_V1_TO_V2.len() as i64);
                        crate::mixer_panel::PALETTE_V1_TO_V2[old as usize] as i64
                    } else {
                        n
                    };
                    n.rem_euclid(crate::mixer_panel::STRIP_COLORS.len() as i64)
                })
                .collect();
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_sends") {
            desk.sends = v
                .iter()
                .take(LEGACY_MAX_STRIPS)
                .map(|x| x.as_f64().unwrap_or(0.0).clamp(0.0, 1.0))
                .collect();
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_inserts") {
            desk.inserts = v
                .into_iter()
                .map(|x| x.as_str().unwrap_or_default().to_owned())
                // The cap covers the PADS too — 128 of them since v18; the
                // old (65*3) ceiling silently ate the pad seats on load.
                // The cap covers every seat the map can name — strips, the
                // master's extra, and the pads of every drum LANE. It has
                // been too small twice; when the seat map grows, this grows
                // with it or the tail is silently eaten on load.
                .take(crate::desk_legacy::V32_INSERT_SPACE)
                .collect();
        }
        // **The far seats of a v21 file**, merged onto the staged array — a
        // seat the array already fills keeps the array's word, because the
        // array is the fresher writer's whenever an older build has saved
        // in between (it rewrites the array and carries this key through
        // unread). Taken out of the map here so it never lands in `extra`,
        // where a stale copy would win over the head on the next write.
        // Same shape as the document's `inserts_tail`.
        if let Some(Value::Object(tail)) = map.shift_remove("strip_inserts_tail") {
            for (k, v) in &tail {
                let (Ok(bay), Some(path)) = (k.parse::<usize>(), v.as_str()) else {
                    continue;
                };
                if path.is_empty() || bay >= crate::desk_legacy::V32_INSERT_SPACE {
                    continue;
                }
                if desk.inserts.len() <= bay {
                    desk.inserts.resize(bay + 1, String::new());
                }
                if let Some(slot) = desk.inserts.get_mut(bay) {
                    if slot.is_empty() {
                        *slot = path.to_owned();
                    }
                }
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_names") {
            desk.names = v
                .into_iter()
                .map(|x| x.as_str().unwrap_or_default().to_owned())
                .take(LEGACY_MAX_STRIPS + 1)
                .collect();
        }
        take_opt_str(&mut map, "input_alias_for", &mut s.input_alias_for);
        if let Some(Value::String(v)) = map.shift_remove("input_alias") {
            s.input_alias = v;
        }
        // The three strip masks, at the file's own strip space: staged with
        // the arrays (`LegacyDesk`), split into rows and specials at the fold.
        if let Some(n) = map.shift_remove("strip_phase").and_then(|v| v.as_u64()) {
            desk.phase = n;
        }
        if let Some(n) = map.shift_remove("strip_muted").and_then(|v| v.as_u64()) {
            desk.muted = n;
        }
        if let Some(n) = map.shift_remove("strip_soloed").and_then(|v| v.as_u64()) {
            desk.soloed = n;
        }
        if let Some(Value::Array(v)) = map.shift_remove("record_extra_inputs") {
            s.record_extra_inputs = v
                .into_iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .filter(|x| !x.trim().is_empty())
                // The bound this was always read at (the inputs one interface
                // had room for, less the first), frozen: a hostile file's cap,
                // never a desk's shape.
                .take(31)
                .collect();
        }
        if let Some(Value::Array(v)) = map.shift_remove("record_input_channels") {
            s.record_input_channels = v
                .into_iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .filter(|x| !x.trim().is_empty())
                .collect();
        }
        if let Some(Value::Array(v)) = map.shift_remove("auto_exposed") {
            s.auto_exposed = v
                .into_iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .filter(|x| !x.trim().is_empty())
                .collect();
        }
        take_bool(&mut map, "record_input_off", &mut s.record_input_off);
        // `record_sources` is NOT read, and is left in `extra` to be written
        // back untouched — the same treatment `record_audio_source` got when it
        // was retired before it. A take is the desk now and there is nothing
        // left for the key to say (the `record::TakeSource` choice it fed is
        // gone). Reading it would
        // mean honouring `input`, which is a microphone with none of the
        // effects that were audible while it was played.
        // Whether the FILE carried a bars key. A local rather than a field on
        // `Settings`, because it is a fact about the file and not about the
        // user: a field would have to round-trip, and two settings that differ
        // only in how they were loaded are not different settings.
        let mut saw_bars = false;
        if let Some(v) = map.shift_remove("record_count_in_bars") {
            if let Some(n) = v.as_i64() {
                s.record_count_in_bars = n;
                saw_bars = true;
            }
        }
        if let Some(Value::String(t)) = map.shift_remove("record_time_signature") {
            s.record_time_signature = t;
        }
        take_bool(
            &mut map,
            "record_count_in_in_take",
            &mut s.record_count_in_in_take,
        );
        if let Some(v) = map.shift_remove("record_buffer_frames") {
            if let Some(n) = v.as_i64() {
                s.record_buffer_frames = n;
            }
        }
        if let Some(v) = map.shift_remove("record_sample_rate") {
            if let Some(n) = v.as_i64() {
                s.record_sample_rate = n;
            }
        }
        if let Some(Value::String(t)) = map.shift_remove("audio_system") {
            s.audio_system = t;
        }
        take_bool(
            &mut map,
            "video_defaults_lowered",
            &mut s.video_defaults_lowered,
        );
        if let Some(v) = map.shift_remove("record_count_in_beats") {
            if let Some(n) = v.as_i64() {
                s.record_count_in_beats = n;
            }
        }
        // Slots, with migration. The single-instrument build wrote
        // `plugin_path`/`plugin_gain`; a file from it must not silently lose
        // the instrument somebody chose, so those become slot 0 when the array
        // form is absent. Both old keys are then consumed rather than left in
        // `extra`, or they would be written back forever and a later build
        // would migrate them a second time over whatever slot 0 had become.
        let mut legacy_path: Option<String> = None;
        take_opt_str(&mut map, "plugin_path", &mut legacy_path);
        let legacy_gain = map.shift_remove("plugin_gain").and_then(|v| v.as_f64());
        match map.shift_remove("plugin_slots") {
            Some(Value::Array(items)) => {
                desk.plugin_slots = items
                    .into_iter()
                    .take(LEGACY_MAX_STRIPS)
                    .map(|item| match item {
                        Value::String(path) if !path.trim().is_empty() => Some(path),
                        _ => None,
                    })
                    .collect();
            }
            _ => desk.plugin_slots = vec![legacy_path],
        }
        if let Some(Value::Array(items)) = map.shift_remove("plugin_gains") {
            desk.plugin_gains = items
                .iter()
                .take(LEGACY_MAX_STRIPS)
                .map(|item| match item.as_f64() {
                    Some(g) if g.is_finite() && (0.0..=MAX_GAIN).contains(&g) => g,
                    _ => 1.0,
                })
                .collect();
        } else if let Some(g) = legacy_gain {
            if g.is_finite() && (0.0..=MAX_GAIN).contains(&g) {
                desk.plugin_gains = vec![g];
            }
        }
        if let Some(Value::Array(items)) = map.shift_remove("channel_gains") {
            for (gain, item) in desk.rows.channel_gains.iter_mut().zip(items) {
                if let Some(g) = item.as_f64() {
                    if g.is_finite() && (0.0..=MAX_GAIN).contains(&g) {
                        *gain = g;
                    }
                }
            }
        }
        take_bool(&mut map, "auto_palette", &mut s.auto_palette);
        // Said, and not only defaulted to: a file from before the key was
        // written may hold a set somebody picked by hand.
        let follows_theme = map.get("palette_auto").and_then(Value::as_bool) == Some(true);
        take_bool(&mut map, "palette_auto", &mut s.palette_auto);
        if let Some(v) = map
            .shift_remove("render_ahead_ms")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.render_ahead_ms = Self::sane_render_ahead(v);
        }
        if let Some(n) = map.shift_remove("open_view").and_then(|v| v.as_i64()) {
            // Anything that is not one of the three reads as the piano,
            // which is what a settings file from before this says by
            // saying nothing.
            s.open_view = u8::try_from(n).unwrap_or(0).min(2);
        }
        if let Some(n) = map.shift_remove("palette_choice").and_then(|v| v.as_i64()) {
            s.palette_choice =
                n.rem_euclid(crate::mixer_panel::PALETTES.len() as i64);
            // **Following the theme means the theme's own set, wherever it
            // stands today.** The number beside it is only where the set stood
            // when the file was written, and a theme can move: Stillwater was
            // 8 for a day and is 5, and its tracks came back in Centennial's
            // colours. A session has always been read this way
            // (`Theme::apply`). A theme that is out of the menu, or that
            // somebody made, keeps the number in the file.
            if follows_theme {
                let worn = crate::theme::factory().into_iter().find(|t| t.name == s.theme_name);
                if let Some(own) = worn.and_then(|t| t.channel_palette) {
                    s.palette_choice = own;
                }
            }
        }
        if let Some(n) = map.shift_remove("drums_gain").and_then(|v| v.as_f64()) {
            if n.is_finite() && (0.0..=MAX_GAIN).contains(&n) {
                s.drums_gain = n;
            }
        }
        if let Some(n) = map.shift_remove("drums_pan").and_then(|v| v.as_f64()) {
            if n.is_finite() && (-1.0..=1.0).contains(&n) {
                s.drums_pan = n;
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("channel_inputs") {
            desk.rows.channel_inputs = v
                .into_iter()
                .map(|x| x.as_str().unwrap_or_default().to_owned())
                .collect();
        }
        if let Some(Value::Array(items)) = map.shift_remove("channel_pans") {
            for (pan, item) in desk.rows.channel_pans.iter_mut().zip(items) {
                if let Some(v) = item.as_f64() {
                    if v.is_finite() && (-1.0..=1.0).contains(&v) {
                        *pan = v;
                    }
                }
            }
        }
        let mut derive_icons = false;
        match map.shift_remove("channel_icons") {
            Some(Value::Array(items)) => {
                for (icon, item) in desk.rows.channel_icons.iter_mut().zip(items) {
                    if let Some(v) = item.as_u64() {
                        *icon =
                            v.min(u64::from(crate::recorder_panel::ICON_MAX)) as u8;
                    }
                }
            }
            _ => {
                // A file from before the badges: DERIVE them rather than
                // defaulting a drum onto whatever the user made of track 8.
                // Deferred to after `adopt_desk` — at this point
                // `s.plugins` is still the DEFAULT desk (the file's
                // is staged in `LegacyDesk`), and deriving from it painted
                // the default's drum badge onto whatever the file keeps on
                // channel 2 while the file's real drumpad went unbadged.
                derive_icons = true;
            }
        }
        if let Some(Value::Array(items)) = map.shift_remove("channel_kinds") {
            for (kind, item) in desk.rows.channel_kinds.iter_mut().zip(items) {
                if let Some(k) = item.as_u64() {
                    // A byte this build has no picture for reads as unused
                    // rather than as whichever kind is variant 3 next year.
                    if k <= 2 {
                        *kind = k as u8;
                    }
                }
            }
        }
        if let Some(Value::Object(m)) = map.shift_remove("effect_params") {
            s.effect_params = m;
        }
        for (key, dst) in [
            ("reverb_mix", &mut s.reverb_mix),
            ("delay_mix", &mut s.delay_mix),
            ("chorus_mix", &mut s.chorus_mix),
            ("phaser_mix", &mut s.phaser_mix),
            ("hpf_mix", &mut s.hpf_mix),
            ("lpf_mix", &mut s.lpf_mix),
            ("gain_mix", &mut s.gain_mix),
            ("limiter_mix", &mut s.limiter_mix),
        ] {
            if let Some(v) = map.shift_remove(key).and_then(|v| v.as_f64()) {
                // Clamped on read: this multiplies into a feedback loop, and a
                // NaN there is not a display glitch.
                *dst = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
            }
        }
        if let Some(Value::String(path)) = map.shift_remove("dx7_cartridge") {
            s.dx7_cartridge = path;
        }
        // Clamped on read, because it indexes a 32-element array the moment a
        // cartridge loads.
        if let Some(n) = map.shift_remove("dx7_patch").and_then(|v| v.as_u64()) {
            s.dx7_patch = (n as usize).min(crate::dialogs::CARTRIDGE_VOICES - 1);
        }
        if let Some(n) = map.shift_remove("keys_patch").and_then(|v| v.as_u64()) {
            s.keys_patch = (n as usize).min(crate::dialogs::KEYS_PATCHES - 1);
        }
        // The per-strip instrument state. Parsed AFTER the session-wide
        // fields above because a missing array seeds from them: an old
        // session that said "keys_patch 1" gets the EP on every strip that
        // holds the keyboard, which is the sound it had.
        // The frozen legacy width the arrays are staged at.
        let n = crate::desk_lift::V32_CHANNELS;
        desk.rows.strip_dx7_cartridge = vec![s.dx7_cartridge.clone(); n];
        desk.rows.strip_dx7_patch = vec![s.dx7_patch; n];
        desk.rows.strip_keys_patch = vec![s.keys_patch; n];
        desk.rows.strip_keys_params = crate::dialogs::keys_params_default_v32(n);
        if let Some(Value::Array(v)) = map.shift_remove("strip_dx7_cartridge") {
            for (dst, x) in desk.rows.strip_dx7_cartridge.iter_mut().zip(v) {
                *dst = x.as_str().unwrap_or_default().to_owned();
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_dx7_patch") {
            for (dst, x) in desk.rows.strip_dx7_patch.iter_mut().zip(v) {
                *dst = (x.as_u64().unwrap_or(0) as usize)
                    .min(crate::dialogs::CARTRIDGE_VOICES - 1);
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_keys_patch") {
            for (dst, x) in desk.rows.strip_keys_patch.iter_mut().zip(v) {
                *dst = (x.as_u64().unwrap_or(0) as usize).min(crate::dialogs::KEYS_PATCHES - 1);
            }
        }
        // **The two knobs that shipped first, read as knobs 0 and 1.** They
        // were per strip and patch-blind, so they seed BOTH sounds; width
        // was 0..=1.5 in that build and normalises here, which is the whole
        // reason the rack made everything 0..=1.
        if let Some(Value::Array(v)) = map.shift_remove("strip_keys_voicing") {
            for (ch, x) in v.iter().enumerate().take(n) {
                let val = x.as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
                for patch in 0..crate::dialogs::V32_KEYS_PATCHES {
                    let at = crate::dialogs::keys_param_index_v32(ch, patch, 0);
                    if let Some(slot) = desk.rows.strip_keys_params.get_mut(at) {
                        *slot = val;
                    }
                }
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_keys_width") {
            for (ch, x) in v.iter().enumerate().take(n) {
                let val = (x.as_f64().unwrap_or(1.0).clamp(0.0, 1.5)) / 1.5;
                for patch in 0..crate::dialogs::V32_KEYS_PATCHES {
                    let at = crate::dialogs::keys_param_index_v32(ch, patch, 1);
                    if let Some(slot) = desk.rows.strip_keys_params.get_mut(at) {
                        *slot = val;
                    }
                }
            }
        }
        // The rack itself, last, so it wins over the two it replaced. TWO
        // keys, because the keyboard grew from two sounds to eight and the
        // flat index bakes the sound count into every element's position:
        // reading an old stride-2 array by plain zip would land strip 1's
        // knobs in strip 0's new sounds and shear every strip after it.
        // The original key keeps its original meaning — patches 0 and 1 at
        // the old stride, re-indexed into the wider rack — and the full
        // rack rides `strip_keys_params8`, read after so it wins where
        // both exist.
        if let Some(Value::Array(v)) = map.shift_remove("strip_keys_params") {
            // Frozen at that era's shape, per the migration rule: two
            // sounds, eight knobs, whatever the live constants become.
            const OLD_PATCHES: usize = 2;
            const OLD_KNOBS: usize = 8;
            for (i, x) in v.iter().enumerate() {
                let knob = i % OLD_KNOBS;
                let patch = (i / OLD_KNOBS) % OLD_PATCHES;
                let ch = i / (OLD_KNOBS * OLD_PATCHES);
                let at = crate::dialogs::keys_param_index_v32(ch, patch, knob);
                if let Some(slot) = desk.rows.strip_keys_params.get_mut(at) {
                    *slot = x.as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
                }
            }
        }
        if let Some(Value::Array(v)) = map.shift_remove("strip_keys_params8") {
            for (dst, x) in desk.rows.strip_keys_params.iter_mut().zip(v) {
                *dst = x.as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
            }
        }
        if let Some(Value::Bool(b)) = map.shift_remove("labs_folder_seen") {
            s.labs_folder_seen = b;
        }
        // Gains are sanitised HERE rather than at the point of use, unlike the
        // tuning and the capo, because a NaN or a negative multiplied into an
        // audio buffer is not a display glitch — it is a burst of noise into
        // somebody's monitors at whatever level the interface is set to.
        let take_gain = |map: &mut Map<String, Value>, key: &str, dst: &mut f64| {
            if let Some(g) = map.shift_remove(key).and_then(|v| v.as_f64()) {
                if g.is_finite() && (0.0..=MAX_GAIN).contains(&g) {
                    *dst = g;
                }
            }
        };
        take_gain(&mut map, "metronome_gain", &mut s.metronome_gain);
        // The v11 input trims, staged like the rack: the migration folds them
        // into `channel_gains` and nothing else reads them.
        let mut legacy_input = 1.0f64;
        take_gain(&mut map, "input_gain", &mut legacy_input);
        desk.input_gains = vec![legacy_input];
        if let Some(Value::Array(v)) = map.shift_remove("input_gains") {
            desk.input_gains = v
                .iter()
                .take(LEGACY_MAX_STRIPS)
                .map(|x| match x.as_f64() {
                    Some(n) if n.is_finite() && (0.0..=16.0).contains(&n) => n,
                    _ => 1.0,
                })
                .collect();
        }
        take_gain(&mut map, "master_gain", &mut s.master_gain);
        if let Some(n) = map.shift_remove("lufs_window").and_then(|v| v.as_u64()) {
            // By INDEX, and the table is append-only: a saved 2 has to keep
            // meaning Integrated. Out of range falls back to the default
            // rather than panicking on a hand-edited file.
            s.lufs_window = crate::recorder::LoudnessWindow::from_index(n as usize);
        }
        // **The range first, then the position.** `set_pos` snaps against
        // the range it is given, so a position read against the default
        // 85..115 and then handed a range of 50..200 would be a different
        // speed than the one that was saved.
        {
            let num = |map: &mut Map<String, Value>, key: &str| -> Option<u16> {
                map.shift_remove(key)
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u16::try_from(n).ok())
            };
            let lo = num(&mut map, "varispeed_min").unwrap_or(crate::varispeed::DEFAULT_MIN);
            let hi = num(&mut map, "varispeed_max").unwrap_or(crate::varispeed::DEFAULT_MAX);
            s.varispeed = crate::varispeed::Varispeed::with_range(lo, hi);
            if let Some(p) = map.shift_remove("varispeed_pos").and_then(|v| v.as_f64()) {
                // Through the setter: a NaN or a 12.0 in the file is a dial
                // that resamples the master by a nonsense ratio, and the one
                // place to stop it is where it enters.
                s.varispeed.set_pos(p as f32);
            }
        }
        take_gain(&mut map, "track_gain", &mut s.track_gain);
        take_gain(&mut map, "fx_return_gain", &mut s.fx_return_gain);
        take_bool(&mut map, "guitar_intervals", &mut s.guitar_intervals);
        if let Some(Value::String(path)) = map.shift_remove("project_path") {
            s.project_path = path;
        }
        take_bool(&mut map, "arr_snap", &mut s.arr_snap);
        take_bool(&mut map, "arr_tempo_lane", &mut s.arr_tempo_lane);
        if let Some(Value::Array(v)) = map.shift_remove("strip_to_theory") {
            let mut out = vec![false; crate::desk_lift::V32_CHANNELS];
            for (slot, val) in out.iter_mut().zip(v.iter()) {
                *slot = val.as_bool().unwrap_or(false);
            }
            desk.rows.strip_to_theory = out;
        }
        for (key, dst) in [
            ("strip_is_folder", &mut desk.rows.strip_is_folder),
            ("strip_in_folder", &mut desk.rows.strip_in_folder),
            ("strip_folder_shut", &mut desk.rows.strip_folder_shut),
        ] {
            if let Some(Value::Array(v)) = map.shift_remove(key) {
                let mut out = vec![false; crate::desk_lift::V32_CHANNELS];
                for (slot, val) in out.iter_mut().zip(v.iter()) {
                    *slot = val.as_bool().unwrap_or(false);
                }
                *dst = out;
            }
        }
        if let Some(n) = map.shift_remove("arr_grid_exp").and_then(|v| v.as_i64()) {
            // -6: see `grid_quarters`, whose ladder gained a rung.
            s.arr_grid_exp = n.clamp(-6, 3);
        }
        if let Some(n) = map.shift_remove("arr_header_w").and_then(|v| v.as_f64()) {
            s.arr_header_w = n.clamp(0.0, 1000.0);
        }
        let chans = crate::recorder::VISIBLE_MAX as u64;
        // Zero survives as itself — the auto sentinel; any other value is a
        // deliberate count and is clamped to what a view can lay out
        // (`VISIBLE_MAX`), which is a geometry number and not the desk's
        // width: a desk wider than it scrolls.
        if let Some(n) = map.shift_remove("mixer_visible").and_then(|v| v.as_u64()) {
            s.mixer_visible = if n == 0 { 0 } else { n.clamp(1, chans) } as u8;
        }
        if let Some(n) = map.shift_remove("arr_visible").and_then(|v| v.as_u64()) {
            s.arr_visible = if n == 0 { 0 } else { n.clamp(1, chans) } as u8;
        }
        // The heights the counts were chosen at: a finite, positive number
        // or nothing. See `arr_visible_at`.
        if let Some(v) = map.shift_remove("arr_visible_at").and_then(|v| v.as_f64()) {
            s.arr_visible_at = if v.is_finite() && v > 0.0 { v as f32 } else { 0.0 };
        }
        if let Some(v) = map.shift_remove("mixer_visible_at").and_then(|v| v.as_f64()) {
            s.mixer_visible_at = if v.is_finite() && v > 0.0 { v as f32 } else { 0.0 };
        }
        if let Some(n) = map.shift_remove("midi_keys_visible").and_then(|v| v.as_u64()) {
            s.midi_keys_visible = n.clamp(12, 96) as u8;
        }
        if let Some(n) = map.shift_remove("tracks_added").and_then(|v| v.as_i64()) {
            desk.rows.tracks_added = n;
        }
        if let Some(b) = map.shift_remove("midi_editor_floating").and_then(|v| v.as_bool()) {
            s.midi_editor_floating = b;
        }
        take_bool(&mut map, "midi_snap", &mut s.midi_snap);
        if let Some(n) = map.shift_remove("midi_grid_exp").and_then(|v| v.as_i64()) {
            // -7: see `grid_quarters`, whose ladder gained a rung.
            s.midi_grid_exp = n.clamp(-7, 3);
        }
        take_bool(&mut map, "midi_swing", &mut s.midi_swing);
        if let Some(n) = map.shift_remove("quantize_grid_exp").and_then(|v| v.as_i64()) {
            s.quantize_grid_exp = n.clamp(-7, 3);
        }
        take_bool(&mut map, "quantize_triplet", &mut s.quantize_triplet);
        for (key, slot, lo, hi) in [
            ("quantize_swing_pct", &mut s.quantize_swing_pct, 50.0, 95.0),
            ("quantize_window_ms", &mut s.quantize_window_ms, 0.0, 500.0),
            ("quantize_sensitivity", &mut s.quantize_sensitivity, 0.0, 1.0),
        ] {
            if let Some(v) = map
                .shift_remove(key)
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
            {
                *slot = v.clamp(lo, hi);
            }
        }
        if let Some(Value::String(t)) = map.shift_remove("quantize_fit") {
            s.quantize_fit = t;
        }
        if let Some(v) = map
            .shift_remove("midi_quantize_pct")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.midi_quantize_pct = v.clamp(0.0, 100.0);
        }
        take_bool(&mut map, "arr_dark", &mut s.arr_dark);
        if let Some(v) = map.shift_remove("drumpad_page").and_then(|v| v.as_u64()) {
            s.drumpad_page = (v as u8).min(crate::recorder::DRUM_PAGES as u8 - 1);
        }
        take_bool(&mut map, "drumpad_window", &mut s.drumpad_window);
        take_bool(&mut map, "midi_editor_window", &mut s.midi_editor_window);
        // Optional, like the main window's place: absent until placed, and
        // a negative coordinate is a display to the left, not an error.
        for (key, dst) in [
            ("drumpad_window_x", &mut s.drumpad_window_x),
            ("drumpad_window_y", &mut s.drumpad_window_y),
            ("midi_editor_window_x", &mut s.midi_editor_window_x),
            ("midi_editor_window_y", &mut s.midi_editor_window_y),
            ("midi_editor_window_w", &mut s.midi_editor_window_w),
            ("midi_editor_window_h", &mut s.midi_editor_window_h),
            ("melody_window_x", &mut s.melody_window_x),
            ("melody_window_y", &mut s.melody_window_y),
            ("melody_window_w", &mut s.melody_window_w),
            ("melody_window_h", &mut s.melody_window_h),
        ] {
            if let Some(n) = map.shift_remove(key).and_then(|v| v.as_i64()) {
                *dst = Some(n);
            }
        }
        take_bool(&mut map, "melody_stacked", &mut s.melody_stacked);
        take_bool(&mut map, "melody_snap", &mut s.melody_snap);
        take_bool(&mut map, "melody_triplet", &mut s.melody_triplet);
        take_bool(&mut map, "melody_dark", &mut s.melody_dark);
        if let Some(n) = map.shift_remove("melody_grid_exp").and_then(|v| v.as_i64()) {
            s.melody_grid_exp = n.clamp(-7, 3);
        }
        if let Some(f) = map.shift_remove("melody_swing_pct").and_then(|v| v.as_f64()) {
            // Straight, or an off-beat somewhere in its pair.
            s.melody_swing_pct = if f <= 0.0 { 0.0 } else { (f.clamp(50.0, 95.0) * 10.0).round() / 10.0 };
        }
        if let Some(f) = map.shift_remove("melody_across_s").and_then(|v| v.as_f64()) {
            s.melody_across_s = if f <= 0.0 { 0.0 } else { f.clamp(0.25, 600.0) };
        }
        if let Some(Value::String(v)) = map.shift_remove("media_default_dir") {
            s.media_default_dir = v;
        }
        take_bool(&mut map, "me_dark", &mut s.me_dark);
        if let Some(Value::Number(n)) = map.shift_remove("midi_swing_pct") {
            if let Some(f) = n.as_f64() {
                s.midi_swing_pct = (f.clamp(50.0, 95.0) * 10.0).round() / 10.0;
            }
        }
        take_bool(&mut map, "midi_triplet", &mut s.midi_triplet);
        for (key, slot) in [
            ("midi_humanize_timing", &mut s.midi_humanize_timing),
            ("midi_humanize_vel", &mut s.midi_humanize_vel),
        ] {
            if let Some(Value::Number(n)) = map.shift_remove(key) {
                if let Some(v) = n.as_u64() {
                    *slot = u8::try_from(v.min(100)).unwrap_or(100);
                }
            }
        }
        take_bool(&mut map, "midi_draw_mode", &mut s.midi_draw_mode);
        take_bool(&mut map, "midi_pedal_lane", &mut s.midi_pedal_lane);
        take_bool(&mut map, "arr_master_row", &mut s.arr_master_row);
        take_bool(&mut map, "heart_animate", &mut s.heart_animate);
        // Absent in every file from before the switch, which leaves the
        // default: on.
        take_bool(&mut map, "background_meters", &mut s.background_meters);
        if let Some(v) = map.shift_remove("heart_slot") {
            if let Some(n) = v.as_i64() {
                s.heart_slot = n;
            }
        }
        if let Some(Value::String(path)) = map.shift_remove("track_path") {
            s.track_path = path;
        }
        // **Trim is retired.** The keys are consumed and DISCARDED — not left
        // in `extra`, where a downgraded build would apply a stale trim to a
        // track whose playhead has since moved. `shift_remove`, never
        // `remove`, per the note at the bottom of this function.
        for key in ["track_in", "track_out"] {
            let _ = map.shift_remove(key);
        }
        if let Some(v) = map.shift_remove("transpose") {
            if let Some(n) = v.as_i64() {
                s.transpose = n.clamp(-TRANSPOSE_MAX, TRANSPOSE_MAX);
            }
        }
        take_bool(&mut map, "show_transpose", &mut s.show_transpose);
        take_bool(&mut map, "metronome_on", &mut s.metronome_on);
        if let Some(s2) = map.shift_remove("click_sample").and_then(|v| v.as_str().map(str::to_owned)) {
            s.click_sample = s2;
        }
        if let Some(v) = map.shift_remove("metronome_div") {
            if let Some(n) = v.as_i64() {
                // 0 is "once a bar"; anything past 8 is a buzz, not a click.
                s.metronome_div = n.clamp(0, 8);
            }
        }
        take_bool(&mut map, "metronome_in_take", &mut s.metronome_in_take);
        take_bool(&mut map, "record_hide_elapsed", &mut s.record_hide_elapsed);
        if let Some(v) = map.shift_remove("record_export") {
            s.record_export = crate::recorder::ExportSpec::from_value(&v);
        }
        // The arm mask — read at the END, like it is written at the end, and
        // ABSENT is not zero: a file from before this key says nothing about
        // arming and the app resolves the shipped rule for it. See
        // `Settings::channel_armed` and `app::default_armed`.
        if let Some(n) = map.shift_remove("channel_armed").and_then(|v| v.as_u64()) {
            desk.rows.channel_armed = Some(n as u32);
        }
        // The presets' own folder — read at the END, like it is written at
        // the end, because it joined after every key above it.
        take_opt_str(&mut map, "preset_dir", &mut s.preset_dir);
        // And the IRs' folder, which joined after the presets'.
        take_opt_str(&mut map, "irs_dir", &mut s.irs_dir);
        // The analyzer's choices, which joined after the IRs' folder.
        if let Some(v) = map.shift_remove("analyzer").and_then(|v| v.as_str().map(str::to_owned)) {
            s.analyzer = v;
        }
        // The device send, which joined after the analyzer. Read at the END
        // like it is written at the end; absent is off and unchosen.
        take_bool(&mut map, "device_send_enabled", &mut s.device_send_enabled);
        if let Some(v) = map
            .shift_remove("device_send_name")
            .and_then(|v| v.as_str().map(str::to_owned))
        {
            s.device_send_name = v;
        }
        // **The per-track MIDI device sets, read at the END like they are
        // written at the end.** A sparse object keyed by channel index, the
        // `strip_inserts_tail` shape and for its reason: writing thirty-two
        // objects that nearly all say "everything" would put a hundred
        // near-empty rows in every settings file.
        //
        // **Reconciled against `channel_inputs` immediately, never trusted on
        // its own.** A build without this feature carries this key through
        // untouched as a stranger's key (see `extra`) while rewriting
        // `channel_inputs` from its own one-device menu — so a downgrade
        // round-trip can leave the two contradicting each other, and the key
        // an older build actually WROTE has to win. See
        // `reconcile_midi_inputs`.
        let stored_midi = map.shift_remove("channel_midi_inputs");
        desk.rows.channel_midi_inputs = crate::recorder::read_midi_inputs(stored_midi.as_ref());
        // **The tape's start and stop**, which joined after the MIDI device
        // sets. Read at the END like it is written at the end; absent is off
        // at the shipped times, and every member goes through the model's
        // setters (`StartStop::from_json`).
        if let Some(v) = map.shift_remove("start_stop") {
            s.start_stop = crate::motor::StartStop::from_json(&v);
        }
        // **What a controller is assigned to**, the app's list and the open
        // project's. An entry this build cannot read stays in its place and
        // goes back into the file (`ControlList::read`).
        {
            use crate::{control_map::ControlList, control_name::Home};
            s.midi_controls = ControlList::read(map.shift_remove("midi_controls").as_ref(), Home::App);
            s.desk_midi_controls = ControlList::read(map.shift_remove("desk_midi_controls").as_ref(), Home::Project);
        }

        // Whatever is left, in the order the FILE had it.
        //
        // `shift_remove` and not `remove` above, throughout: with the
        // `preserve_order` feature, `Map::remove` is `swap_remove` — it moves
        // the last entry into the hole — so thirty-five known-key removals
        // would shuffle a later build's unknown keys into an arbitrary order
        // every time this build opened the file.
        s.extra = map;
        if !saw_bars {
            s.convert_count_in_to_bars();
        }
        s.migrate_from(was, legacy, legacy_staff, saw_order, &mut desk);
        // **The clamp, LAST.** Everything above this line worked at the shape
        // the file had; from here on the desk is this build's shape. See
        // `LegacyDesk`.
        s.adopt_desk(desk);
        s.bind_legacy_wiring(legacy_routes, legacy_keys, legacy_bypass);
        if let Some(raw) = desk2 {
            s.adopt_format2_desk(raw);
            // The rows said their badges; deriving would paint over them.
            derive_icons = false;
        }
        if derive_icons {
            // Now the desk is the FILE's, migrations included — the badge
            // lands on the channel that really holds the drumpad.
            for i in 0..s.rows.len() {
                let drum = s.row_holds(i, crate::dialogs::DRUMPAD_PATH);
                s.rows[i].icon = u8::from(drum);
            }
        }
        // **After the migrations**, which are the last writers of
        // `channel_inputs` — `was < 16` and `was < 17` both put "midi:all"
        // into it, and a set reconciled before them would be reconciled
        // against a string that had not finished changing. This is also the
        // one place an OLD file grows a set at all: it has no
        // `channel_midi_inputs`, so every MIDI channel arrives here holding
        // the default and leaves holding what its legacy string says.
        s.reconcile_midi_inputs();
        // **And an orphan input loses its binding**, after the migrations for
        // the same reason the reconcile is: they are the last writers of
        // `channel_inputs`, and a heal run before them would judge a string
        // that had not finished changing. See `heal_orphan_inputs`.
        s.heal_orphan_inputs();
        s
    }

    /// **The file's desk, lifted onto the frozen V32 shape, then folded into
    /// this build's arrays.**
    ///
    /// Two halves, and the line between them is the point. Everything here is
    /// history: the era comes off the file's own lengths
    /// ([`crate::desk_lift::era_of`]), and every strip row, every strip mask
    /// (phase included) and every bay goes through `desk_lift` at the V32
    /// literals, as does the pre-lanes pad move. A lift that read today's
    /// `CHANNELS` would redefine itself the next time the desk changed shape,
    /// which is how the 24-channel window came to have no arm at all: its
    /// buses and its master opened on channels 24..26. Only
    /// [`Self::fold_v32_desk`] knows this build's widths.
    ///
    /// Rows past the end are dropped in the fold, after the migration has had
    /// its chance to move anything worth keeping, which is the whole point of
    /// [`LegacyDesk`]. A row that reaches the fold and does not fit is a row
    /// the migration decided not to carry.
    fn adopt_desk(&mut self, desk: LegacyDesk) {
        use crate::desk_lift::{self as lift, DeskEra};
        let era = lift::era_of(desk.sends.len(), desk.inserts.len());
        let mut colors = lift::lift_strip_rows(era, desk.colors, 0, true, true);
        let names = lift::lift_strip_rows(era, desk.names, String::new(), true, true);
        let sends = lift::lift_strip_rows(era, desk.sends, 0.0, false, true);
        let mut inserts = lift::lift_bays(era, desk.inserts, true);
        // **Phase with mute and solo.** It arrived inside the sixteen-channel
        // era and was the one strip mask this lift left where the file had
        // it, so a phase-inverted drum bus came back as an inverted channel
        // 16 while the real drum bus played the right way up.
        let masks = (
            lift::lift_strip_mask(era, desk.muted, true),
            lift::lift_strip_mask(era, desk.soloed, true),
            lift::lift_strip_mask(era, desk.phase, true),
        );
        // The host renames the seat-numbered global sidecars once, by the
        // in-place shuffles that take this era to V32 (`shelf_shuffles`
        // names the same set). **The eight-channel era needs v20 as well
        // as v19**: v19 only ever took it to sixteen (+8), and since the
        // desk grew past sixteen the lift has moved its buses, master and
        // pads +24 while the shelf followed +8, so the master's saved
        // knobs were looked for on what is now channel 19.
        match era {
            DeskEra::V8Pads16 | DeskEra::V8 => {
                self.desk_state_shift_v19 = true;
                self.desk_state_shift_v20 = true;
            }
            DeskEra::V16 => self.desk_state_shift_v20 = true,
            // Reached only once `desk_lift::V24_LIFT` is on: until the
            // copy-only shelf can honour it, `era_of` reads the window as
            // V32 and nothing here moves.
            DeskEra::V24 => self.desk_state_shift_v24 = true,
            DeskEra::V16NoDrumBus | DeskEra::V32 => {}
        }
        // **The click and the master rejoin the palette.** Both used to SHIP
        // hand-painted — amber and red — so every desk ever saved carries a
        // colour in those two slots that nobody picked, and `strip_color`
        // reads any non-zero slot as a deliberate choice. Left alone they
        // would be the only two strips a theme could never move, which is
        // exactly what the owner saw. Recognised by their old default value
        // and only there: a click somebody really did paint amber is a click
        // that stays amber. At V32's click (33) and master (35).
        for (slot, legacy) in [
            (lift::V32_CLICK, crate::mixer_panel::LEGACY_CLICK_COLOR),
            (lift::V32_MASTER, crate::mixer_panel::LEGACY_MASTER_COLOR),
        ] {
            if let Some(c) = colors.get_mut(slot).filter(|c| **c == legacy) {
                *c = 0;
            }
        }
        if !inserts.is_empty() {
            // **The whole V32 seat map**, which includes the master's second
            // rack. Truncating to the old length would drop the three bays
            // that live past the pads every time a session was loaded.
            inserts.truncate(lift::V32_INSERT_SPACE);
            inserts.resize(lift::V32_INSERT_SPACE, String::new());
            move_legacy_pad_racks(&mut inserts);
        }
        let mut rows = desk.rows;
        self.fold_v32_desk(&mut rows, colors, names, sends, masks, inserts, desk.standing);
        // **The rows, once**, on the identity ids every legacy desk obeys
        // (legacy row r is `TrackId(r)`); the counter above them. A file that
        // never wrote its arms leaves them for the app's shipped rule.
        self.arm_unsaid = rows.channel_armed.is_none();
        let ids = crate::desk_legacy::identity_ids(lift::V32_CHANNELS);
        self.rows = rows.into_rows(&ids);
        self.next_track_id = self.next_track_id.max(lift::V32_CHANNELS as u64);
    }

    /// **The one place a settings file's strip space is split** (W5): the
    /// rows' entries go to the staged per-row arrays (`rows`, which
    /// `adopt_desk` turns into the live rows) and the four specials' to
    /// `specials`, through the frozen strip map (`desk_legacy`). An array
    /// too short to reach a row or a special leaves it as it stood, which
    /// is what a short array always meant here; the masks reach everybody.
    /// Every lift before this line is literal, so the desk this lands is the
    /// V32 shape whatever the live desk's width is.
    #[allow(clippy::too_many_arguments)]
    fn fold_v32_desk(
        &mut self,
        rows: &mut DenseRows,
        colors: Vec<i64>,
        names: Vec<String>,
        sends: Vec<f64>,
        masks: (u64, u64, u64),
        inserts: Vec<String>,
        standing: Vec<String>,
    ) {
        let (muted, soloed, phase) = masks;
        rows.set_strip_space(&mut self.specials, &StripSpace { names, colors, sends, muted, soloed, phase });
        // **The bays, by identity, once**: the file's lifted table when it
        // had one, else the desk as it stood (the default, as the
        // migrations left it), each bay's row bound to its track by the
        // identity rule every legacy desk obeys (legacy row r is
        // `TrackId(r)`).
        let table = if inserts.is_empty() { standing } else { inserts };
        self.plugins = crate::desk_legacy::bind_bays(&table, &self.desk_ids());
    }

    /// **A legacy file's routes, keys and bypassed bays, by identity**: the
    /// lanes, strips and seats the file wrote, bound to the rows the desk
    /// adopted (`desk_ids`, the identity rule on every legacy desk). A key
    /// a file does not carry leaves the desk's own standing, which is what
    /// "absent" has always meant here. An entry naming no row is one the
    /// publish never played (`Routes::prune`) and is not carried.
    fn bind_legacy_wiring(
        &mut self,
        routes: Option<crate::routing::LaneRoutes>,
        keys: Option<crate::routing::LaneKeys>,
        bypass: Option<BypassBays>,
    ) {
        let ids = self.desk_ids();
        if let Some(r) = routes {
            self.routes = crate::routing::Routes::from_lanes(&r, &ids);
        }
        if let Some(k) = keys {
            self.insert_keys = crate::routing::KeyEdges::from_lanes(&k, &ids);
        }
        if let Some(b) = bypass {
            self.bypass = b.0.iter().filter_map(|&(seat, bay)| crate::desk_legacy::bay_at(&ids, seat, bay)).collect();
        }
    }

    /// **Bay `bay` of row `row`'s own rack**, by identity: the track on the
    /// row, its first chain. Where a track's instrument sits (bay 0), which
    /// is what most row questions ask.
    pub fn row_bay(&self, row: usize, bay: usize) -> Option<crate::desk_id::SeatBay> {
        use crate::desk_id::{Node, Rack, SeatBay};
        let id = self.rows.get(row)?.id;
        Some(SeatBay::new(Node::Track(id), Rack::Chain(0), u8::try_from(bay).ok()?))
    }

    /// The plugin in [`Self::row_bay`], if any.
    pub fn row_plugin(&self, row: usize, bay: usize) -> Option<&str> {
        self.plugins.get(&self.row_bay(row, bay)?).map(String::as_str).filter(|p| !p.is_empty())
    }

    /// **Whether the track on `row` holds `path` in any of its six bays**
    /// (`desk_id::chain_bays`): where an instrument may sit.
    pub fn row_holds(&self, row: usize, path: &str) -> bool {
        use crate::desk_id::{Node, SeatBay};
        self.rows.get(row).is_some_and(|r| {
            crate::desk_id::chain_bays()
                .any(|(rack, bay)| self.plugins.get(&SeatBay::new(Node::Track(r.id), rack, bay)).is_some_and(|p| p == path))
        })
    }

    /// **The bays as the frozen dense table** (`strip_inserts` as the legacy
    /// files wrote it), under the rows' ids: what a test pins legacy seat
    /// numbers against. Read-only; the desk is the map.
    #[cfg(test)]
    pub(crate) fn legacy_inserts(&self) -> Vec<String> {
        crate::desk_legacy::dense_bays(&self.plugins, &self.desk_ids())
    }

    /// **Seat `path` at the frozen map's flat bay `flat`** under the rows'
    /// ids, or empty it for an empty path: a test's way to build a desk by
    /// legacy seat numbers.
    #[cfg(test)]
    pub(crate) fn set_legacy_insert(&mut self, flat: usize, path: &str) {
        let Some(sb) = crate::desk_legacy::bay_of_flat(&self.desk_ids(), flat) else {
            return;
        };
        if path.is_empty() {
            self.plugins.remove(&sb);
        } else {
            self.plugins.insert(sb, path.to_owned());
        }
    }

    /// **Take `path` out of every bay it sits in**, with each bay's bypass:
    /// the host's road for a plugin that killed the last launch, which must
    /// not be loaded again from any bay. Answers how many bays it left.
    pub fn pull_plugin(&mut self, path: &str) -> usize {
        let gone: Vec<crate::desk_id::SeatBay> =
            self.plugins.iter().filter(|(_, p)| p.as_str() == path).map(|(sb, _)| *sb).collect();
        for sb in &gone {
            self.plugins.remove(sb);
            self.bypass.remove(sb);
        }
        gone.len()
    }

    // ── A strip's settings, by what the strip is (W5) ───────────────────
    //
    // The doors every reader and writer of a strip's name, colour, send and
    // switches goes through. A track's are its ROW's own fields, and a
    // special's are in `specials`, keyed by `StripRef::special`: no caller
    // works out where a strip's settings sit. A row past the desk is no
    // strip: it reads as nothing and is not written.

    /// What the user called a strip, or empty for its own name.
    pub fn strip_name(&self, s: crate::recorder::StripRef) -> &str {
        match (s.special(), s.row()) {
            (Some(n), _) => self.specials.get(n).map_or("", |sp| sp.name.as_str()),
            (None, Some(r)) => self.rows.get(r).map_or("", |row| row.name.as_str()),
            (None, None) => "",
        }
    }

    /// Name a strip; empty gives it its own name back.
    pub fn set_strip_name(&mut self, s: crate::recorder::StripRef, name: String) {
        match (s.special(), s.row()) {
            (Some(n), _) => {
                if let Some(sp) = self.specials.get_mut(n) {
                    sp.name = name;
                }
            }
            (None, Some(r)) => {
                if let Some(row) = self.rows.get_mut(r) {
                    row.name = name;
                }
            }
            _ => {}
        }
    }

    /// **The colour a strip is painted by hand**, as an index into
    /// `mixer_panel::STRIP_COLORS`; zero is unpainted, which the palette
    /// answers for (`TangentApp::strip_color`).
    pub fn strip_paint(&self, s: crate::recorder::StripRef) -> i64 {
        match (s.special(), s.row()) {
            (Some(n), _) => self.specials.get(n).map_or(0, |sp| sp.color),
            (None, Some(r)) => self.rows.get(r).map_or(0, |row| row.color),
            (None, None) => 0,
        }
    }

    /// Paint a strip by hand, or give it back to the palette with zero.
    pub fn set_strip_paint(&mut self, s: crate::recorder::StripRef, color: i64) {
        match (s.special(), s.row()) {
            (Some(n), _) => {
                if let Some(sp) = self.specials.get_mut(n) {
                    sp.color = color;
                }
            }
            (None, Some(r)) => {
                if let Some(row) = self.rows.get_mut(r) {
                    row.color = color;
                }
            }
            (None, None) => {}
        }
    }

    /// **How much of a strip goes to the effects return**, 0..=1: the send
    /// knob, the effects entry of the strip's own sends
    /// (`desk_model::fx_send_level`), a row's and a special's alike.
    pub fn strip_send(&self, s: crate::recorder::StripRef) -> f64 {
        match (s.special(), s.row()) {
            (Some(n), _) => self.specials.get(n).map_or(0.0, |sp| crate::desk_model::fx_send_level(&sp.sends)),
            (None, Some(r)) => self.rows.get(r).map_or(0.0, |row| crate::desk_model::fx_send_level(&row.sends)),
            (None, None) => 0.0,
        }
    }

    /// Turn a strip's send knob.
    pub fn set_strip_send(&mut self, s: crate::recorder::StripRef, level: f64) {
        match (s.special(), s.row()) {
            (Some(n), _) => {
                if let Some(sp) = self.specials.get_mut(n) {
                    crate::desk_model::set_fx_send_level(&mut sp.sends, level);
                }
            }
            (None, Some(r)) => {
                if let Some(row) = self.rows.get_mut(r) {
                    crate::desk_model::set_fx_send_level(&mut row.sends, level);
                }
            }
            (None, None) => {}
        }
    }

    /// **Whether one of a strip's signal switches is on**, as the strip
    /// itself holds it. A folder's mute or solo reaching its children is
    /// the app's to fold in (`TangentApp::strip_heard_muted`).
    pub fn strip_switch(&self, s: crate::recorder::StripRef, w: StripSwitch) -> bool {
        match (s.special(), s.row()) {
            (Some(n), _) => self.specials.get(n).is_some_and(|sp| match w {
                StripSwitch::Mute => sp.mute,
                StripSwitch::Solo => sp.solo,
                StripSwitch::Phase => sp.phase,
            }),
            (None, Some(r)) => self.rows.get(r).is_some_and(|row| match w {
                StripSwitch::Mute => row.mute,
                StripSwitch::Solo => row.solo,
                StripSwitch::Phase => row.phase,
            }),
            (None, None) => false,
        }
    }

    /// Throw one of a strip's signal switches.
    pub fn set_strip_switch(&mut self, s: crate::recorder::StripRef, w: StripSwitch, on: bool) {
        let flag = match (s.special(), s.row()) {
            (Some(n), _) => self.specials.get_mut(n).map(|sp| match w {
                StripSwitch::Mute => &mut sp.mute,
                StripSwitch::Solo => &mut sp.solo,
                StripSwitch::Phase => &mut sp.phase,
            }),
            (None, Some(r)) => self.rows.get_mut(r).map(|row| match w {
                StripSwitch::Mute => &mut row.mute,
                StripSwitch::Solo => &mut row.solo,
                StripSwitch::Phase => &mut row.phase,
            }),
            (None, None) => None,
        };
        if let Some(f) = flag {
            *f = on;
        }
    }

    /// **The desk's strip facts in the legacy STRIP SPACE**: the rows' fields
    /// and the specials' joined at their frozen strips
    /// (`desk_legacy::write_specials`, Appendix A), the legacy width of
    /// rows. What the legacy writer spells and the dense desk (`V22Desk`)
    /// holds; nothing live reads it, only the era tests.
    #[cfg(test)]
    pub(crate) fn strip_space(&self) -> StripSpace {
        DenseRows::of(&self.rows, None).strip_space(&self.specials)
    }

    /// **Every row's identity, in lane order.**
    pub fn desk_ids(&self) -> Vec<crate::desk_id::TrackId> {
        self.rows.iter().map(|r| r.id).collect()
    }

    /// **The lane a track sits in**, or `None` for a track this desk does
    /// not hold.
    pub fn row_of(&self, id: crate::desk_id::TrackId) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }

    /// **This settings desk as the format-2 model**: the rows as they are,
    /// `next_id` at least `next_track_id`, the routes and keys in the model's
    /// spelling. Nothing frozen, because a freeze is the document's and the
    /// settings file never carried one.
    pub fn desk_model(&self) -> crate::desk_format::DeskRead {
        let mut model = self.model_view();
        for row in &mut model.rows {
            row.frozen = None;
        }
        // **An arm the settings never said is written as the shipped rule
        // says it** (`arrangement::armed_by_default`), the rule the launch
        // resolves it by (`app::default_armed`): a format-2 desk says every
        // row's arm, and writing "nothing armed" for a file that never spoke
        // would leave the piano the rule arms dead on the next read.
        if self.arm_unsaid {
            let kinds: Vec<u8> = model.rows.iter().map(|r| crate::desk_model::RowKind::byte(r.kind)).collect();
            let armed = crate::arrangement::armed_by_default(&kinds, |n| {
                crate::dialogs::SHIPPED_PIANOS.iter().any(|p| self.row_holds(n, p))
            });
            for (n, row) in model.rows.iter_mut().enumerate() {
                row.arm = Some(n) == armed;
            }
        }
        let mut read = crate::desk_format::DeskRead { model, dropped: Vec::new() };
        read.dropped = read.model.prune();
        read
    }

    /// **The live desk as one [`crate::desk_model::DeskModel`]**, by value:
    /// the rows, the specials, the bays, the bypass and the wiring as the
    /// model spells them. What a structural edit runs on
    /// ([`Self::with_model`]) and the format-2 writer writes.
    pub fn model_view(&self) -> crate::desk_model::DeskModel {
        crate::desk_model::DeskModel {
            next_id: self
                .next_track_id
                .max(self.rows.iter().map(|r| u64::from(r.id.0) + 1).max().unwrap_or(0)),
            rows: self.rows.clone(),
            specials: self.specials.clone(),
            plugins: self.plugins.clone(),
            bypass: self.bypass.clone(),
            routes: crate::desk_model::route_edges(&self.routes),
            keys: crate::desk_model::side_keys(&self.insert_keys),
            legacy_states: None,
        }
    }

    /// **Run `f` on the live desk as one model** and keep what it leaves:
    /// the rows, the specials, the bays, the bypass, the wiring and the
    /// counter go in and come back out, moved rather than copied, so a
    /// structural edit is the model's own (`append`, `insert_rows`,
    /// `remove_rows`, `permute`) and nothing about the desk is edited twice
    /// in two shapes.
    pub fn with_model<R>(&mut self, f: impl FnOnce(&mut crate::desk_model::DeskModel) -> R) -> R {
        let mut model = crate::desk_model::DeskModel {
            next_id: self.next_track_id,
            rows: std::mem::take(&mut self.rows),
            specials: std::mem::take(&mut self.specials),
            plugins: std::mem::take(&mut self.plugins),
            bypass: std::mem::take(&mut self.bypass),
            routes: crate::desk_model::route_edges(&self.routes),
            keys: crate::desk_model::side_keys(&self.insert_keys),
            legacy_states: None,
        };
        let out = f(&mut model);
        let crate::desk_model::DeskModel { next_id, rows, specials, plugins, bypass, routes, keys, legacy_states: _ } =
            model;
        self.next_track_id = next_id;
        self.rows = rows;
        self.specials = specials;
        self.plugins = plugins;
        self.bypass = bypass;
        self.routes = crate::desk_model::routes_of(&routes);
        self.insert_keys = crate::desk_model::key_edges_of(&keys);
        out
    }

    /// **A format-2 `desk` object onto this settings' live desk**, under the
    /// error policy of design 6.3: dropped entries are listed in
    /// `desk_notice` and everything else reads; a refused desk leaves the
    /// default desk standing and is kept whole in `desk_refused` for the
    /// caller to put somewhere (`keep_refused_desk`, beside the settings
    /// file). Never `unreadable`: one bad desk costs the desk, not the
    /// colours, the devices and the window somebody also chose.
    ///
    /// **Every row the file holds, as long as the desk is**: nothing is
    /// padded to a width and nothing past one is refused or hidden. A
    /// settings file says its arms, so nothing is left for the shipped rule.
    fn adopt_format2_desk(&mut self, raw: Value) {
        let read = match crate::desk_format::read(&raw) {
            Ok(read) => read,
            Err(refused) => {
                self.desk_refused = Some(refused);
                return;
            }
        };
        let crate::desk_model::DeskModel { next_id, rows, specials, plugins, bypass, routes, keys, legacy_states: _ } =
            read.model;
        self.rows = rows;
        for row in &mut self.rows {
            row.frozen = None;
        }
        self.specials = specials;
        self.plugins = plugins;
        self.bypass = bypass;
        self.routes = crate::desk_model::routes_of(&routes);
        self.insert_keys = crate::desk_model::key_edges_of(&keys);
        self.next_track_id = next_id;
        self.arm_unsaid = false;
        self.desk_notice = dropped_notice("The desk in your settings", &read.dropped);
    }

    /// **A refused desk, kept beside the settings file** as
    /// `settings.desk-refused.json` (the first free `-N`), with a notice
    /// saying where. The file road's half of `adopt_format2_desk`; the next
    /// save then writes the default desk, and the refused one is still on
    /// disk for somebody to bring back by hand.
    fn keep_refused_desk(&mut self, path: &std::path::Path) {
        let Some(refused) = self.desk_refused.take() else {
            return;
        };
        let stem = DESK_REFUSED_NAME.trim_end_matches(".json");
        let kept = first_free_beside(path, stem, "json").filter(|side| {
            serde_json::to_string_pretty(&refused.raw)
                .is_ok_and(|text| write_atomic(side, text.as_bytes()))
        });
        log::warn!("settings: the desk could not be read ({})", refused.why);
        self.desk_notice = Some(match kept {
            Some(side) => format!(
                "The desk in your settings could not be read ({}). It was kept as {} \
                 and a fresh desk opened; every other setting is as you left it.",
                refused.why,
                side.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ),
            None => format!(
                "The desk in your settings could not be read ({}), and it could not be \
                 kept beside them either. A fresh desk opened; every other setting is \
                 as you left it.",
                refused.why
            ),
        });
    }

    /// **Which in-place global-shelf renames this load raised**, as the set
    /// [`crate::desk_lift::legacy_shelf_seat`] composes. A set and not the
    /// stamp: v13, v14 and v18 come from the version, v19, v20 and v24 from
    /// the desk's sends length, which no stamp records. The copy-only shelf
    /// conversion reads this (or the durable pending marker written from it)
    /// instead of renaming anything.
    pub fn shelf_shuffles(&self) -> crate::desk_lift::ShelfShuffles {
        use crate::desk_lift::ShelfShuffles as S;
        let mut set = S::NONE;
        for (on, s) in [
            (self.desk_state_shift_v13, S::V13),
            (self.desk_state_shift_v14, S::V14),
            (self.pad_state_shift_v18, S::V18),
            (self.desk_state_shift_v19, S::V19),
            (self.desk_state_shift_v20, S::V20),
            (self.desk_state_shift_v24, S::V24),
        ] {
            if on {
                set.insert(s);
            }
        }
        set
    }

    /// Move a file written before [`SETTINGS_VERSION`] onto the defaults it
    /// never got a chance to see.
    ///
    /// **Only values this app itself shipped as a default are touched**, and
    /// only once. A user who deliberately picked the old walnut, or who really
    /// does want the camera above the keyboard, loses that choice one time and
    /// makes it again — and it sticks for ever after, because the file is
    /// stamped on the next save. That is the cost, and it is worth paying: the
    /// alternative is what this app did until now, which is that a default,
    /// once shipped, could never be corrected for anybody who already had it.
    ///
    /// **Since 5.0 no file in `~/.config/tangent` can be older than v19**:
    /// 5.0 started that directory fresh, and no build since reads the 4.x
    /// one, so versions below 19 are reachable only through a hand-copied
    /// pre-5.0 file or `TANGENT_SETTINGS_PATH`. They are kept anyway, decided
    /// on audit: a settings file copied between machines is a supported flow
    /// (see the `config` module doc), and these migrations are the only code
    /// that makes an old one land right.
    fn migrate_from(
        &mut self,
        was: u64,
        legacy_theory: [bool; 3],
        legacy_staff: bool,
        saw_order: bool,
        // **The desk at the FILE's shape**, not this build's. Every renumbering
        // below works on this and the clamp happens after — see `LegacyDesk`.
        desk: &mut LegacyDesk,
    ) {
        if was < 11 {
            // **The one insert this app had becomes the first of the bus's
            // three.** A bus is a channel with a send instead of a fader; it
            // simply had the only rack there was.
            if let Some(path) = self.bus_effect.clone() {
                // Frozen — see `V10_SLOTS`. This computed the slot from
                // `Strip::Fx.index() * INSERTS`, so the next time `Strip` gains
                // or loses a variant every upgrade from version 10 would have
                // put the bus reverb on some other channel.
                //
                // On `desk`, not on `self`: this writes an index in the OLD
                // layout, and it has to resolve there before anything renumbers
                // it. See `LegacyDesk`.
                let at = V11_FX_INDEX * V11_INSERTS;
                let need = (V11_STRIPS + 1) * V11_INSERTS;
                if desk.inserts.len() < need {
                    desk.inserts.resize(need, String::new());
                }
                if let Some(slot) = desk.inserts.get_mut(at) {
                    if slot.is_empty() {
                        *slot = path;
                    }
                }
            }
        }
        if was < 10 {
            // **The desk grew four input columns where there had been one**,
            // and everything indexed by a channel moved with it. See
            // `desk_channel_moved`.
            migrate_desk_channels(desk);
        }
        if was < 12 {
            migrate_split_desk(self, desk);
        }
        if was < 13 {
            // After the split: `migrate_split_desk` produces the v12 shape
            // this one retires the track from, so an ancient file walks both
            // steps in order.
            migrate_retire_track(self, desk);
        }
        if was < 14 {
            // And after the retire: the v13 shape is what the drum bus
            // moves into.
            migrate_add_drums(self, desk);
        }
        if was < 15 {
            // **The low-pass dial turned round**, the limiter's story again:
            // it used to be off at zero and darker upward; it reads in hertz
            // ascending now, off at the top. The position flips so the sound
            // a file describes does not change.
            self.lpf_mix = (1.0 - self.lpf_mix).clamp(0.0, 1.0);
        }
        if was < 18 {
            // **The pads grew from sixteen to the whole keyboard.** The old
            // sixteen WERE keys 36..51, so their insert seats move from
            // 12..27 (STRIPS+1+pad at v17's shape, frozen as literals) to
            // 48..63 — key 36's seat onward. Highest first, or the move
            // eats itself; the vacated seats (new pads 0..15) are cleared.
            let per = 3usize;
            let new_len = (12 + 128) * per;
            if desk.standing.len() < new_len {
                desk.standing.resize(new_len, String::new());
            }
            for pad in (0..16usize).rev() {
                for bay in 0..per {
                    let from = (12 + pad) * per + bay;
                    let to = (12 + 36 + pad) * per + bay;
                    let v = std::mem::take(&mut desk.standing[from]);
                    desk.standing[to] = v;
                }
            }
            self.pad_state_shift_v18 = true;
        }
        if was < 17 {
            // **Track 8 becomes the drumpad's lane** — but only where track 8
            // is still empty ground. Anybody already using the channel keeps
            // exactly what they built.
            //
            // On `desk` when the file staged one — the v11 rule: `adopt_desk`
            // replaces the standing bays WHOLESALE with the staging, so a
            // seat written on `self` here was silently thrown away, and every
            // pre-v17 upgrader got a MIDI-all channel 8 with three empty
            // bays and nothing to play. Channel 7's seats keep their index
            // through adoption (the pad rescale and the v19 widening both
            // move seats ABOVE them), so the staged write lands.
            let (seats, bay0): (&mut Vec<String>, usize) = if desk.inserts.is_empty() {
                (&mut desk.standing, 7 * V11_INSERTS)
            } else {
                (&mut desk.inserts, 7 * V11_INSERTS)
            };
            let untouched = desk.rows.channel_kinds.get(7).copied() == Some(0)
                && seats
                    .get(bay0..bay0 + V11_INSERTS)
                    .is_none_or(|bays| bays.iter().all(String::is_empty))
                && (desk.rows.tracks_added >> 7) & 1 == 0;
            if untouched {
                desk.rows.channel_kinds[7] = 1;
                while seats.len() <= bay0 {
                    seats.push(String::new());
                }
                seats[bay0] = crate::dialogs::DRUMPAD_PATH.to_owned();
                // To the frozen V32 width, as this always grew it: the
                // channel arrays keep their indices through every lift.
                while desk.rows.channel_inputs.len() < crate::desk_lift::V32_CHANNELS {
                    desk.rows.channel_inputs.push(String::new());
                }
                if desk.rows.channel_inputs[7].is_empty() {
                    desk.rows.channel_inputs[7] = "midi:all".to_owned();
                }
            }
        }
        if was < 16 {
            // **The input IS the kind now** — the owner retired the
            // MIDI-or-AUDIO split; a track is what its input makes it, the
            // REAPER way. A MIDI channel with no named source was implicitly
            // "all ports", so that is what it says. An AUDIO channel with no
            // named input rode the ordinal walk, whose guess this migration
            // must not freeze into a binding — it keeps its kind and shows
            // NO INPUT until somebody names one in the menu.
            // The frozen V32 width, as at `was < 17`: never the live one.
            while desk.rows.channel_inputs.len() < crate::desk_lift::V32_CHANNELS {
                desk.rows.channel_inputs.push(String::new());
            }
            for ch in 0..crate::desk_lift::V32_CHANNELS {
                if desk.rows.channel_kinds.get(ch).copied() == Some(1)
                    && desk.rows.channel_inputs[ch].is_empty()
                {
                    desk.rows.channel_inputs[ch] = "midi:all".to_owned();
                }
            }
        }
        if was < 9 {
            // **The limiter's dial turned round.** It used to be off at zero
            // like everything else; it is a threshold now and off is fully
            // clockwise. A file written before this says `limiter_mix: 0.0`,
            // which under the new reading is a -48 dB threshold — every take
            // slammed flat, on a control the user never touched.
            //
            // Nobody loses a setting they chose here: the old dial only went
            // 12 dB and the new one means something different at every
            // position, so there is nothing to carry across.
            self.limiter_mix = 1.0;
        }
        if was < 8 {
            // **Video on, for people who have it off because it shipped off.**
            //
            // See `VideoMode::Composite`: the default was audio-and-MIDI, and
            // what that produced was takes with no `.mp4` and nobody knowing
            // why. Under this file's own rule — only values this app shipped as
            // a default are touched, and only once — that is exactly what a
            // migration is for. Somebody who deliberately turned video off
            // loses that once and turns it off again.
            self.record_export.video = crate::recorder::VideoMode::Composite;
        }
        if was < 4 && !saw_order {
            // **The three bools become an ordered list.** Whatever diagrams
            // somebody had chosen, they keep — in the numbered order, because
            // flags never said anything about arrangement and inventing one for
            // them would be inventing a preference they never expressed. The
            // sheet music is APPENDED, since it is new and nobody has an
            // opinion about it yet.
            //
            // Nothing at all selected becomes everything ONLY for a file with
            // no version stamp on it. The three bools have existed since
            // version 1, so a STAMPED file with all three false is somebody who
            // collapsed the band on purpose, and handing them 300 points of
            // diagrams on an update is the window-grows-on-its-own surprise
            // every other default in this file is written to avoid.
            use crate::theory_panel::{View, Views};
            let had: Vec<View> = View::ALL
                .into_iter()
                .take(3)
                .zip(legacy_theory)
                .filter_map(|(v, on)| on.then_some(v))
                .collect();
            let mut order = had;
            // And the sheet music comes along unless 4.0.0 was told to hide it
            // — or unless the band was deliberately EMPTY, in which case a new
            // panel would re-open a band somebody closed and grow the window on
            // its own. A new element is worth arriving beside the ones they
            // kept; it is not worth overruling them.
            if legacy_staff && !order.is_empty() {
                order.push(View::Staff);
            }
            self.theory_order = if order.is_empty() && was == 0 {
                Views::all().keys()
            } else {
                Views::of(order).keys()
            };
        }
        if was >= SETTINGS_VERSION {
            return;
        }
        if was < 5 {
            // Letter names inside the noteheads, on. The band is a teaching
            // surface before it is anything else, and the labels are the whole
            // reason a beginner can read it; `U` turns them off, and from a
            // stamped v5 file they stay off.
            self.staff_note_names = true;
        }
        if was < 6 {
            // **The strip stays exactly as visible as it was.** Until now it
            // suppressed itself whenever the staff was in the theory band, so
            // "was it on screen yesterday" is precisely "was the staff absent"
            // — and that is what gets written down, now that it is a setting
            // somebody can hold an opinion about. Nobody's window changes shape
            // on this update in either direction.
            self.show_chord_strip = !self
                .theory_views()
                .contains(crate::theory_panel::View::Staff);
        }
        if was < 7 {
            // **The camera pane beside the diagrams is retired.** The camera
            // has one home: the full-height preview at the recorder band's
            // top-left, which is the inset a recording carries. Nothing in the
            // UI reaches this any more, so a file that still says `true` would
            // hold a pane open that could never be closed.
            self.show_camera_pane = false;
        }
        if was < 1 {
            if V0_RECORDER_BG.contains(&self.recorder_bg_color.to_hex().as_str()) {
                self.recorder_bg_color = Self::default().recorder_bg_color;
            }
            // The camera was the subject of a recording and the app was a band
            // underneath it. Since 3.10.0 it is the other way round — the app
            // draws the thing worth watching and the camera is the context —
            // and nobody who had already run the app ever saw that change.
            if self.record_export.composite.layout == crate::recorder::Layout::CameraAbove {
                self.record_export.composite.layout = crate::recorder::Layout::default();
            }
        }
        if was < 2 {
            // The theory band used to sit still until you clicked something,
            // which meant the first thing a new user learned about it was that
            // it does not respond to the piano. See `theory_follow_midi`.
            self.theory_follow_midi = true;
        }
    }

    fn to_map(&self) -> Map<String, Value> {
        self.to_map_as(crate::desk_format::Format::current())
    }

    /// **The file's map in `format`.** Format 2 is today's map with every
    /// legacy desk key taken out and ONE `desk` object standing where the
    /// first of them stood, and the stamp that says so: the scalars, the
    /// strangers in `extra` and their order are the legacy writer's own, so
    /// the two shapes differ in the desk and nowhere else.
    pub(crate) fn to_map_as(&self, format: crate::desk_format::Format) -> Map<String, Value> {
        let legacy = self.to_map_legacy();
        if format == crate::desk_format::Format::Legacy {
            return legacy;
        }
        let mut desk = Some(crate::desk_format::write(&self.desk_model().model));
        let mut out = Map::new();
        for (k, v) in legacy {
            if LEGACY_DESK_KEYS.contains(&k.as_str()) {
                if let Some(d) = desk.take() {
                    out.insert("desk".into(), d);
                }
                continue;
            }
            match k.as_str() {
                // A stranger's key of the same name gives way: this file's
                // `desk` is the one format 2 means.
                "desk" => {}
                "settings_version" => {
                    out.insert(k, Value::from(format.settings_stamp()));
                }
                _ => {
                    out.insert(k, v);
                }
            }
        }
        if let Some(d) = desk {
            out.insert("desk".into(), d);
        }
        out
    }

    fn to_map_legacy(&self) -> Map<String, Value> {
        // **The rows in the legacy shape** (`DenseRows`): the legacy width of
        // them under the keys these files always spelt. A format-2 write
        // takes every one of these keys out again and writes the one `desk`
        // object where the first stood, so for it this is only the order.
        let d = DenseRows::of(&self.rows, (!self.arm_unsaid).then(|| arm_word(&self.rows)));
        // Python writes its dict in insertion order; replicate that key order,
        // then the additive key, then any preserved unknown keys.
        let mut map = Map::new();
        map.insert("dark_mode".into(), Value::Bool(self.dark_mode));
        // The dark overrides ride along as one object, so a settings file
        // gains one key rather than seventeen, and an unknown role written by
        // a newer build survives a round trip through an older one.
        map.insert(
            "white_key_idle_color".into(),
            Value::String(self.white_key_idle_color.to_hex()),
        );
        map.insert(
            "black_key_idle_color".into(),
            Value::String(self.black_key_idle_color.to_hex()),
        );
        map.insert(
            "white_key_active_color".into(),
            Value::String(self.white_key_active_color.to_hex()),
        );
        map.insert(
            "black_key_active_color".into(),
            Value::String(self.black_key_active_color.to_hex()),
        );
        map.insert(
            "sustain_color".into(),
            Value::String(self.sustain_color.to_hex()),
        );
        map.insert("prefer_flats".into(), Value::Bool(self.prefer_flats));
        map.insert(
            "chord_detection_enabled".into(),
            Value::Bool(self.chord_detection_enabled),
        );
        map.insert(
            "show_chord_strip".into(),
            Value::Bool(self.show_chord_strip),
        );
        map.insert(
            "show_piano_note_names".into(),
            Value::Bool(self.show_piano_note_names),
        );
        map.insert(
            "show_fret_note_names".into(),
            Value::Bool(self.show_fret_note_names),
        );
        map.insert(
            "window_size_percent".into(),
            Value::Number(self.window_size_percent.into()),
        );
        map.insert("borderless_mode".into(), Value::Bool(self.borderless_mode));
        map.insert(
            "keytoggle_enabled".into(),
            Value::Bool(self.keytoggle_enabled),
        );
        if let Some(ref p) = self.custom_font_path {
            map.insert("custom_font_path".into(), Value::String(p.clone()));
        }
        map.insert(
            "font_choice".into(),
            Value::String(self.font_choice.clone()),
        );
        map.insert(
            "chord_text_color".into(),
            Value::String(self.chord_text_color.to_hex()),
        );
        map.insert(
            "recorder_bg_color".into(),
            Value::String(self.recorder_bg_color.to_hex()),
        );
        map.insert("show_welcome".into(), Value::Bool(self.show_welcome));
        map.insert("welcome_seen".into(), Value::String(self.welcome_seen.clone()));
        map.insert(
            "reastream_enabled".into(),
            Value::Bool(self.reastream_enabled),
        );
        map.insert(
            "reastream_identifier".into(),
            Value::String(self.reastream_identifier.clone()),
        );
        map.insert(
            "reastream_host".into(),
            Value::String(self.reastream_host.clone()),
        );
        map.insert(
            "reastream_port".into(),
            Value::from(self.reastream_port),
        );
        map.insert(
            "show_take_summary".into(),
            Value::Bool(self.show_take_summary),
        );
        map.insert("show_heart".into(), Value::Bool(self.show_heart));
        map.insert("heart_color".into(), Value::Number(self.heart_color.into()));
        let mut put_opt = |key: &str, v: Option<i64>| {
            if let Some(n) = v {
                map.insert(key.into(), Value::Number(n.into()));
            }
        };
        put_opt("window_x", self.window_x);
        put_opt("window_y", self.window_y);
        map.insert(
            "teach_apply_all_keys".into(),
            Value::Bool(self.teach_apply_all_keys),
        );
        map.insert("show_fretboard".into(), Value::Bool(self.show_fretboard));
        map.insert(
            "theory_order".into(),
            Value::String(self.theory_order.clone()),
        );
        map.insert(
            "theory_follow_midi".into(),
            Value::Bool(self.theory_follow_midi),
        );
        // **Written only once it is off**, like `drumpad_window` only once it is
        // on: whoever has not touched it writes the file they always wrote,
        // byte for byte, and has the frames for having said nothing.
        if !self.theory_frames {
            map.insert("theory_frames".into(), Value::Bool(false));
        }
        if self.theory_brightness != 100 {
            map.insert("theory_brightness".into(), Value::from(self.theory_brightness));
        }
        map.insert("staff_set".into(), Value::String(self.staff_set.clone()));
        // Absent rather than null when there is none, the same rule the custom
        // tuning follows, so an older build never meets a key it cannot read.
        if let Some(custom) = &self.custom_staff_set {
            map.insert(
                "custom_staff_set".into(),
                Value::String(custom.clone()),
            );
        }
        map.insert(
            "staff_note_names".into(),
            Value::Bool(self.staff_note_names),
        );
        map.insert("staff_key".into(), Value::Number(self.staff_key.into()));
        map.insert(
            "plugin_paths".into(),
            Value::Array(
                self.plugin_paths
                    .iter()
                    .map(|p| Value::String(p.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "show_camera_pane".into(),
            Value::Bool(self.show_camera_pane),
        );
        map.insert("camera_pane_left".into(), Value::Bool(self.camera_pane_left));
        map.insert("capo_style".into(), Value::String(self.capo_style.clone()));
        map.insert(
            "fretboard_tuning".into(),
            Value::String(self.fretboard_tuning.clone()),
        );
        map.insert(
            "fretboard_capo".into(),
            Value::Number(self.fretboard_capo.into()),
        );
        // Additive and ABSENT when unset, like `custom_font_path`. A key that is
        // written as `null` is a key an older build has to know to ignore; a key
        // that is not there at all is one it never sees.
        if let Some(n) = &self.fretboard_custom_name {
            map.insert("fretboard_custom_name".into(), Value::String(n.clone()));
        }
        if let Some(o) = &self.fretboard_custom_open {
            map.insert("fretboard_custom_open".into(), Value::String(o.clone()));
        }
        map.insert(
            "fretboard_wood".into(),
            Value::String(self.fretboard_wood.clone()),
        );
        // ── the recorder ────────────────────────────────────────────────────
        map.insert("show_recorder".into(), Value::Bool(self.show_recorder));
        // Absent when unset, like `custom_font_path` — an absent output folder
        // means "the platform's default", which is a live decision made at the
        // point of use, not a string to be frozen into the file.
        for (key, value) in [
            ("record_dir", &self.record_dir),
            ("record_take_name", &self.record_take_name),
            ("record_camera_uid", &self.record_camera_uid),
            ("record_audio_device", &self.record_audio_device),
            ("audio_output_device", &self.audio_output_device),
            ("bus_effect", &self.bus_effect),
        ] {
            if let Some(v) = value {
                map.insert(key.into(), Value::String(v.clone()));
            }
        }
        map.insert("fx_return_gain".into(), Value::from(self.fx_return_gain));
        map.insert(
            "guitar_intervals".into(),
            Value::Bool(self.guitar_intervals),
        );
        // **The desk in strip space**, the shape these keys always had: the
        // rows' arrays with the specials joined at their frozen strips
        // (`strip_space`).
        let strips = d.strip_space(&self.specials);
        map.insert(
            "strip_sends".into(),
            Value::Array(strips.sends.iter().map(|v| Value::from(*v)).collect()),
        );
        map.insert("strip_muted".into(), Value::from(strips.muted));
        // **The head whole, the far seats sparse.** The insert space is one
        // seat per strip, per pad, per folder and per amp pedal — 13,167 of
        // them — and all but a handful are empty in every real session. The
        // old rule wrote the array up to its LAST occupied seat, which on the
        // owner's desk is seat 4149 (a folder-extra rack): 12,448 entries,
        // 100 KB of `""`, 72% of the file, pretty-printed on every one of the
        // ~170 synchronous settings writes.
        //
        // Now the array is exactly the first `HEAD_BAYS` seats — every strip
        // and the master, the seats every build has always read — and every
        // occupied seat past them goes in `strip_inserts_tail`, appended at
        // the end like every additive key. An OLDER build reading this file
        // keeps a valid desk (the head), carries the tail through its own
        // saves as a stranger's key, and loses at most the far seats it never
        // knew about; a bare object here would have read on that build as no
        // desk at all and put the shipped instruments back. The head is
        // written whole rather than trimmed so its length can never be one
        // of the era lengths `adopt_desk`'s lifts key on (84 is the
        // sixteen-pad era). See `crate::arrangement::V7_SPARSE_SEATS` for the
        // document's identical shape.
        //
        // Nothing reads this by length: `insert()` uses `get` and treats a
        // missing seat as empty, and `set_insert` resizes when it needs a
        // seat past the end.
        let ids = self.desk_ids();
        let dense = crate::desk_legacy::dense_bays(&self.plugins, &ids);
        map.insert(
            "strip_inserts".into(),
            Value::Array(
                (0..crate::arrangement::HEAD_BAYS)
                    .map(|i| Value::String(dense.get(i).cloned().unwrap_or_default()))
                    .collect(),
            ),
        );
        map.insert(
            "strip_names".into(),
            Value::Array(
                strips
                    .names
                    .iter()
                    .map(|n| Value::String(n.clone()))
                    .collect(),
            ),
        );
        map.insert("input_alias".into(), Value::String(self.input_alias.clone()));
        if let Some(d) = &self.input_alias_for {
            map.insert("input_alias_for".into(), Value::String(d.clone()));
        }
        map.insert(
            "strip_colors_v2".into(),
            Value::Array(strips.colors.iter().map(|c| Value::from(*c)).collect()),
        );
        map.insert("strip_soloed".into(), Value::from(strips.soloed));
        map.insert(
            "record_extra_inputs".into(),
            Value::Array(
                self.record_extra_inputs
                    .iter()
                    .map(|c| Value::String(c.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "record_input_channels".into(),
            Value::Array(
                self.record_input_channels
                    .iter()
                    .map(|u| Value::String(u.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "auto_exposed".into(),
            Value::Array(
                self.auto_exposed
                    .iter()
                    .map(|u| Value::String(u.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "record_open_when_done".into(),
            Value::Bool(self.record_open_when_done),
        );
        map.insert(
            "video_default_applied".into(),
            Value::Bool(self.video_default_applied),
        );
        map.insert(
            "shows_default_applied".into(),
            Value::Bool(self.shows_default_applied),
        );
        map.insert(
            "record_input_off".into(),
            Value::Bool(self.record_input_off),
        );
        map.insert(
            "record_count_in_beats".into(),
            // The DERIVED value, not the stored one. This key is legacy — bars
            // and the signature are the setting now — and writing it back
            // unchanged let the two disagree: the owner's file said 0 beats
            // beside 1 bar of 4/4, which is 4. A build old enough to read this
            // key would have counted them in for no bars at all.
            Value::Number(i64::from(self.count_in_beats()).into()),
        );
        map.insert(
            "record_count_in_bars".into(),
            Value::Number(self.record_count_in_bars.into()),
        );
        map.insert(
            "record_time_signature".into(),
            Value::String(self.record_time_signature.clone()),
        );
        map.insert(
            "record_count_in_in_take".into(),
            Value::Bool(self.record_count_in_in_take),
        );
        map.insert(
            "record_buffer_frames".into(),
            Value::Number(self.record_buffer_frames.into()),
        );
        map.insert(
            "record_sample_rate".into(),
            Value::Number(self.record_sample_rate.into()),
        );
        map.insert(
            "audio_system".into(),
            Value::String(self.audio_system.clone()),
        );
        map.insert(
            "video_defaults_lowered".into(),
            Value::Bool(self.video_defaults_lowered),
        );
        map.insert(
            "channel_gains".into(),
            Value::Array(
                d.channel_gains
                    .iter()
                    .filter_map(|g| serde_json::Number::from_f64(*g))
                    .map(Value::Number)
                    .collect(),
            ),
        );
        map.insert("auto_palette".into(), Value::Bool(self.auto_palette));
        map.insert("palette_choice".into(), Value::from(self.palette_choice));
        map.insert("render_ahead_ms".into(), Value::from(self.render_ahead_ms));
        map.insert("open_view".into(), Value::from(i64::from(self.open_view)));
        map.insert("drums_gain".into(), serde_json::json!(self.drums_gain));
        map.insert("drums_pan".into(), serde_json::json!(self.drums_pan));
        map.insert(
            "channel_inputs".into(),
            Value::Array(
                d.channel_inputs
                    .iter()
                    .map(|u| Value::String(u.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "channel_pans".into(),
            Value::Array(
                d.channel_pans
                    .iter()
                    .filter_map(|g| serde_json::Number::from_f64(*g))
                    .map(Value::Number)
                    .collect(),
            ),
        );
        map.insert(
            "channel_kinds".into(),
            Value::Array(
                d.channel_kinds
                    .iter()
                    .map(|k| Value::Number((*k as u64).into()))
                    .collect(),
            ),
        );
        map.insert(
            "channel_icons".into(),
            Value::Array(
                d.channel_icons
                    .iter()
                    .map(|k| Value::Number((*k as u64).into()))
                    .collect(),
            ),
        );
        map.insert(
            "effect_params".into(),
            Value::Object(self.effect_params.clone()),
        );
        for (key, v) in [
            ("reverb_mix", self.reverb_mix),
            ("delay_mix", self.delay_mix),
            ("chorus_mix", self.chorus_mix),
            ("hpf_mix", self.hpf_mix),
            ("lpf_mix", self.lpf_mix),
            ("limiter_mix", self.limiter_mix),
        ] {
            if let Some(n) = serde_json::Number::from_f64(v) {
                map.insert(key.into(), Value::Number(n));
            }
        }
        map.insert(
            "dx7_cartridge".into(),
            Value::String(self.dx7_cartridge.clone()),
        );
        map.insert("dx7_patch".into(), Value::Number(self.dx7_patch.into()));
        map.insert("track_path".into(), Value::String(self.track_path.clone()));
        map.insert(
            "project_path".into(),
            Value::String(self.project_path.clone()),
        );
        map.insert("arr_snap".into(), Value::Bool(self.arr_snap));
        map.insert("arr_grid_exp".into(), Value::from(self.arr_grid_exp));
        map.insert("arr_header_w".into(), Value::from(self.arr_header_w));
        map.insert("mixer_visible".into(), Value::from(self.mixer_visible));
        map.insert("arr_visible".into(), Value::from(self.arr_visible));
        map.insert("arr_visible_at".into(), Value::from(self.arr_visible_at));
        map.insert("mixer_visible_at".into(), Value::from(self.mixer_visible_at));
        map.insert("midi_keys_visible".into(), Value::from(self.midi_keys_visible));
        map.insert("tracks_added".into(), Value::from(d.tracks_added));
        map.insert(
            "midi_editor_floating".into(),
            Value::from(self.midi_editor_floating),
        );
        map.insert("midi_snap".into(), Value::Bool(self.midi_snap));
        map.insert("midi_grid_exp".into(), Value::from(self.midi_grid_exp));
        map.insert("midi_quantize_pct".into(), Value::from(self.midi_quantize_pct));
        map.insert("quantize_grid_exp".into(), Value::from(self.quantize_grid_exp));
        map.insert("quantize_triplet".into(), Value::from(self.quantize_triplet));
        map.insert("quantize_swing_pct".into(), Value::from(self.quantize_swing_pct));
        map.insert("quantize_window_ms".into(), Value::from(self.quantize_window_ms));
        map.insert("quantize_sensitivity".into(), Value::from(self.quantize_sensitivity));
        map.insert("quantize_fit".into(), Value::from(self.quantize_fit.clone()));
        map.insert("midi_swing".into(), Value::Bool(self.midi_swing));
        map.insert("arr_dark".into(), Value::Bool(self.arr_dark));
        map.insert(
            "media_default_dir".into(),
            Value::String(self.media_default_dir.clone()),
        );
        map.insert(
            "drumpad_page".into(),
            Value::Number(self.drumpad_page.into()),
        );
        // **Written only once it is on**, like the place below it only once
        // placed: a machine whose chip was never pressed (or was pressed and
        // pressed back) writes the file it always wrote, byte for byte.
        if self.drumpad_window {
            map.insert("drumpad_window".into(), Value::Bool(true));
        }
        if self.midi_editor_window {
            map.insert("midi_editor_window".into(), Value::Bool(true));
        }
        for (key, v) in [
            ("drumpad_window_x", self.drumpad_window_x),
            ("drumpad_window_y", self.drumpad_window_y),
            ("midi_editor_window_x", self.midi_editor_window_x),
            ("midi_editor_window_y", self.midi_editor_window_y),
            ("midi_editor_window_w", self.midi_editor_window_w),
            ("midi_editor_window_h", self.midi_editor_window_h),
            ("melody_window_x", self.melody_window_x),
            ("melody_window_y", self.melody_window_y),
            ("melody_window_w", self.melody_window_w),
            ("melody_window_h", self.melody_window_h),
        ] {
            if let Some(n) = v {
                map.insert(key.into(), Value::Number(n.into()));
            }
        }
        // How the Melody window was left, each written only where it is not
        // what a new machine starts with: a machine that never opened one
        // writes the file it always wrote.
        let fresh = Settings::default();
        for (key, now, was) in [
            ("melody_stacked", self.melody_stacked, fresh.melody_stacked),
            ("melody_snap", self.melody_snap, fresh.melody_snap),
            ("melody_triplet", self.melody_triplet, fresh.melody_triplet),
            ("melody_dark", self.melody_dark, fresh.melody_dark),
        ] {
            if now != was {
                map.insert(key.into(), Value::Bool(now));
            }
        }
        if self.melody_grid_exp != fresh.melody_grid_exp {
            map.insert("melody_grid_exp".into(), Value::from(self.melody_grid_exp));
        }
        for (key, now, places) in [
            ("melody_swing_pct", self.melody_swing_pct, 10.0),
            ("melody_across_s", self.melody_across_s, 1000.0),
        ] {
            if now > 0.0 {
                map.insert(key.into(), Value::from((now * places).round() / places));
            }
        }
        map.insert("me_dark".into(), Value::Bool(self.me_dark));
        map.insert(
            "midi_swing_pct".into(),
            serde_json::Number::from_f64((self.midi_swing_pct * 10.0).round() / 10.0)
                .map_or(Value::Null, Value::Number),
        );
        map.insert("midi_triplet".into(), Value::Bool(self.midi_triplet));
        map.insert(
            "midi_humanize_timing".into(),
            Value::Number(u64::from(self.midi_humanize_timing).into()),
        );
        map.insert(
            "midi_humanize_vel".into(),
            Value::Number(u64::from(self.midi_humanize_vel).into()),
        );
        for (key, gain) in [
            ("metronome_gain", self.metronome_gain),
            ("master_gain", self.master_gain),
            ("track_gain", self.track_gain),
        ] {
            if let Some(n) = serde_json::Number::from_f64(gain) {
                map.insert(key.into(), Value::Number(n));
            }
        }
        map.insert("transpose".into(), Value::Number(self.transpose.into()));
        map.insert("show_transpose".into(), Value::Bool(self.show_transpose));
        map.insert("metronome_on".into(), Value::Bool(self.metronome_on));
        map.insert(
            "metronome_in_take".into(),
            Value::Bool(self.metronome_in_take),
        );
        map.insert(
            "record_hide_elapsed".into(),
            Value::Bool(self.record_hide_elapsed),
        );
        map.insert("record_export".into(), self.record_export.to_value());
        // Last of the known keys, and written unconditionally: a file this
        // build saves has seen every migration up to here, so the next build's
        // migration must not run against it. See `SETTINGS_VERSION`.
        map.insert(
            "settings_version".into(),
            Value::Number(SETTINGS_VERSION.into()),
        );
        map.insert("theme_name".into(), Value::String(self.theme_name.clone()));
        map.insert("routes".into(), self.routes.to_lanes(&ids).to_json());
        map.insert("project_subdir".into(), Value::Bool(self.project_subdir));
        for (k, v) in [
            ("key_separator_color", self.key_separator_color),
            ("theory_line_color", self.theory_line_color),
            ("interval_text_color", self.interval_text_color),
            ("fx_knob_color", self.fx_knob_color),
            ("master_knob_color", self.master_knob_color),
            ("meter_bg_color", self.meter_bg_color),
            ("scope_draw_color", self.scope_draw_color),
            ("fx_strip_color", self.fx_strip_color),
            ("input_chip_color", self.input_chip_color),
            ("fretboard_color", self.fretboard_color),
            ("string_color", self.string_color),
        ] {
            map.insert(k.into(), Value::String(v.to_hex()));
        }
        // **Additive keys go at the END**, ahead only of the preserved
        // unknown ones. Inserting mid-map shifts every key after it, which is
        // what `unknown_keys_preserved_and_key_order_stable` is for: the
        // point is that a saved file does not churn its key order, not that
        // any one index is sacred.
        map.insert(
            "background_color".into(),
            Value::String(self.background_color.to_hex()),
        );
        map.insert("palette_auto".into(), Value::Bool(self.palette_auto));
        // One object rather than seventeen keys, and only when there is
        // something to say.
        if !self.dark_roles.is_empty() {
            let mut d = Map::new();
            for (role, c) in &self.dark_roles {
                d.insert(role.clone(), Value::String(c.to_hex()));
            }
            map.insert("dark_roles".into(), Value::Object(d));
        }
        // **Additive keys go HERE, at the end, ahead only of the preserved
        // extras.** Written only when there is something to say, so a file
        // from a build that never resized keeps its byte-for-byte shape and
        // `unknown_keys_preserved_and_key_order_stable` stays honest.
        if self.screen_reader_mode {
            map.insert("screen_reader_mode".into(), Value::Bool(true));
        }
        if let Some(w) = self.window_w {
            map.insert("window_w".into(), Value::Number(w.into()));
        }
        if let Some(h) = self.window_h {
            map.insert("window_h".into(), Value::Number(h.into()));
        }
        // **The two knobs the 5.0 band gained, written HERE and not up with
        // the other six.** Their natural home is that loop, and putting them
        // in it would shift every key after them in every saved file — which
        // is the churn `unknown_keys_preserved_and_key_order_stable` exists
        // to catch. Additive keys go at the end; the order in the file is not
        // the order on the panel and never was.
        for (key, v) in [("phaser_mix", self.phaser_mix), ("gain_mix", self.gain_mix)] {
            if v != 0.0 {
                if let Some(n) = serde_json::Number::from_f64(v) {
                    map.insert(key.into(), Value::Number(n));
                }
            }
        }
        if self.arr_tempo_lane {
            map.insert("arr_tempo_lane".into(), Value::Bool(true));
        }
        // Written only when it differs from the shipped set, so an untouched
        // file keeps its shape.
        {
            // **Read off the default rather than spelled again here.** This
            // was a second copy of `Settings::default`'s own vector, and the
            // day the shipped desk changed — the kit taking the first row and
            // the piano the second — the copy still said channel 0 and a fresh
            // file started writing a key it had never written before.
            let fresh = DenseRows::default().strip_to_theory;
            if d.strip_to_theory != fresh {
                map.insert(
                    "strip_to_theory".into(),
                    Value::Array(
                        d.strip_to_theory.iter().map(|b| Value::Bool(*b)).collect(),
                    ),
                );
            }
        }
        if self.lufs_window != crate::recorder::LoudnessWindow::default() {
            map.insert(
                "lufs_window".into(),
                Value::Number(self.lufs_window.index().into()),
            );
        }
        // Written only when there is something to say, so a file from a
        // build that never touched the dial keeps its shape.
        if self.varispeed != crate::varispeed::Varispeed::default() {
            if let Some(n) = serde_json::Number::from_f64(f64::from(self.varispeed.pos())) {
                map.insert("varispeed_pos".into(), Value::Number(n));
            }
            map.insert(
                "varispeed_min".into(),
                Value::Number(self.varispeed.min().into()),
            );
            map.insert(
                "varispeed_max".into(),
                Value::Number(self.varispeed.max().into()),
            );
        }
        // The two folders that joined `record_dir`, and the marker that says
        // this file has been through the move to `Documents/Tangent Media`.
        // Additive, so they go here rather than up in the loop `record_dir`
        // lives in.
        for (key, value) in [
            ("project_dir", &self.project_dir),
            ("export_dir", &self.export_dir),
        ] {
            if let Some(v) = value.as_ref().filter(|v| !v.is_empty()) {
                map.insert(key.into(), Value::String(v.clone()));
            }
        }
        if self.media_root_v20 {
            map.insert("media_root_v20".into(), Value::Bool(true));
        }
        if self.reader_mode_v20 {
            map.insert("reader_mode_v20".into(), Value::Bool(true));
        }
        if self.master_mono {
            map.insert("master_mono".into(), Value::Bool(true));
        }
        if self.midi_draw_mode {
            map.insert("midi_draw_mode".into(), Value::Bool(true));
        }
        // Written only when HIDDEN, since shown is how it ships.
        if !self.arr_master_row {
            map.insert("arr_master_row".into(), Value::Bool(false));
        }
        // **Additive keys go at the END.** See the note on `to_map`: a key
        // inserted in the middle reorders everybody's file on the next save.
        //
        // Written only when OFF, since the drift is how it ships.
        if !self.heart_animate {
            map.insert("heart_animate".into(), Value::Bool(false));
        }
        if self.heart_slot != 0 {
            map.insert("heart_slot".into(), Value::Number(self.heart_slot.into()));
        }
        // Written only when somebody has actually made a folder, so a
        // settings file from an install that never used them stays
        // byte-identical — the rule every optional key here follows.
        for (key, v) in [
            ("strip_is_folder", &d.strip_is_folder),
            ("strip_in_folder", &d.strip_in_folder),
            ("strip_folder_shut", &d.strip_folder_shut),
        ] {
            if v.iter().any(|b| *b) {
                map.insert(
                    key.into(),
                    Value::Array(v.iter().map(|b| Value::Bool(*b)).collect()),
                );
            }
        }
        if self.monitor_usable_h > 0 {
            map.insert(
                "monitor_usable_h".into(),
                Value::from(self.monitor_usable_h),
            );
        }
        if self.monitor_width > 0 {
            map.insert("monitor_width".into(), Value::from(self.monitor_width));
        }
        // Additive, so they go HERE — last of our own keys, ahead only of
        // the preserved extras. See the note above `settings_version`.
        map.insert(
            "velocity_loud_color".into(),
            Value::String(self.velocity_loud_color.to_hex()),
        );
        map.insert(
            "velocity_quiet_color".into(),
            Value::String(self.velocity_quiet_color.to_hex()),
        );
        map.insert("metronome_div".into(), Value::from(self.metronome_div));
        map.insert("strip_phase".into(), Value::from(strips.phase));
        map.insert("click_sample".into(), Value::String(self.click_sample.clone()));
        // **New keys go HERE, at the end, and never in the middle.** The map
        // preserves insertion order and that order is the file's order; a key
        // added anywhere else rewrites every line below it the first time an
        // older settings file is loaded and saved, which turns a one-line
        // addition into a diff nobody can read and an upgrade nobody can undo.
        map.insert("keys_patch".into(), Value::from(self.keys_patch));
        map.insert(
            "strip_dx7_cartridge".into(),
            Value::Array(
                d.strip_dx7_cartridge
                    .iter()
                    .map(|p| Value::String(p.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "strip_dx7_patch".into(),
            Value::Array(d.strip_dx7_patch.iter().map(|&p| Value::from(p)).collect()),
        );
        map.insert(
            "strip_keys_patch".into(),
            Value::Array(d.strip_keys_patch.iter().map(|&p| Value::from(p)).collect()),
        );
        map.insert(
            "strip_keys_params".into(),
            // The two sounds this key has ALWAYS meant, at its original
            // stride: a build from before the keyboard grew reads its own
            // file shape and nothing shears. The full rack is the last
            // known key below.
            Value::Array({
                let mut old = Vec::with_capacity(crate::desk_lift::V32_CHANNELS * 16);
                for ch in 0..crate::desk_lift::V32_CHANNELS {
                    for patch in 0..2 {
                        for knob in 0..crate::dialogs::KEYS_PARAMS {
                            let at =
                                crate::dialogs::keys_param_index_v32(ch, patch, knob);
                            old.push(Value::from(
                                d.strip_keys_params
                                    .get(at)
                                    .copied()
                                    .unwrap_or(0.5),
                            ));
                        }
                    }
                }
                old
            }),
        );
        map.insert(
            "strip_keys_params8".into(),
            Value::Array(d.strip_keys_params.iter().map(|&p| Value::from(p)).collect()),
        );
        // The preset folder override, written only when somebody chose one —
        // the same only-when-chosen rule `project_dir` follows, and at the
        // END because it is additive.
        if let Some(v) = self.preset_dir.as_ref().filter(|v| !v.is_empty()) {
            map.insert("preset_dir".into(), Value::String(v.clone()));
        }
        // The sidechain key edges, at the END like every additive key, and
        // only when somebody has made one — so a desk that never keyed
        // anything keeps its byte-for-byte shape.
        let keys = self.insert_keys.to_lanes(&ids);
        if !keys.0.is_empty() {
            map.insert("insert_keys".into(), keys.to_json());
        }
        // The IR folder override, at the END like every additive key, and
        // only when somebody chose one — the `preset_dir` rule exactly.
        if let Some(v) = self.irs_dir.as_ref().filter(|v| !v.is_empty()) {
            map.insert("irs_dir".into(), Value::String(v.clone()));
        }
        // The analyzer, at the END like every additive key, and only when
        // somebody has opened its menu — the shipped analyzer is the empty
        // string and is not written.
        if !self.analyzer.is_empty() {
            map.insert("analyzer".into(), Value::String(self.analyzer.clone()));
        }
        // The bypassed bays, at the END like every additive key, and only
        // when somebody has taken something out of circuit — so a desk that
        // has never used the gesture keeps its byte-for-byte shape, the same
        // bargain `insert_keys` and the folder overrides above make.
        let bypass = BypassBays(
            self.bypass.iter().filter_map(|sb| crate::desk_legacy::seat_of(&ids, *sb)).collect(),
        );
        if !bypass.0.is_empty() {
            map.insert("insert_bypass".into(), bypass.to_json());
        }
        // Which lane the MIDI editor's bottom strip holds, at the END like
        // every additive key, and only when it is the pedal — velocity is
        // how it ships, so an editor nobody has swapped keeps its
        // byte-for-byte shape.
        if self.midi_pedal_lane {
            map.insert("midi_pedal_lane".into(), Value::Bool(true));
        }
        // **The arm mask, at the END like every additive key**, and written
        // the moment it is RESOLVED rather than only when it is non-zero:
        // `Some(0)` is a desk somebody disarmed and it has to survive a
        // relaunch, which is the whole point of writing it down. `None` is a
        // file from before this key and is left unwritten, so an upgrade
        // adds one line rather than rewriting the desk. See the field.
        if let Some(mask) = d.channel_armed {
            map.insert("channel_armed".into(), Value::from(u64::from(mask)));
        }
        // The far seats — see `strip_inserts` above. At the END like every
        // additive key, only when one is occupied, in ascending order.
        let tail: Map<String, Value> = dense
            .iter()
            .enumerate()
            .skip(crate::arrangement::HEAD_BAYS)
            .filter(|(_, p)| !p.is_empty())
            .map(|(n, p)| (n.to_string(), Value::String(p.clone())))
            .collect();
        if !tail.is_empty() {
            map.insert("strip_inserts_tail".into(), Value::Object(tail));
        }
        // **The per-track MIDI device sets** — at the END like every additive
        // key, sparse like the far seats above, and absent entirely until
        // somebody narrows a track. A desk that listens to everything on
        // every channel is every desk before this feature existed, so those
        // files keep their byte-for-byte shape.
        if let Some(v) = crate::recorder::write_midi_inputs(&d.channel_midi_inputs) {
            map.insert("channel_midi_inputs".into(), v);
        }
        // **The device send**, at the END like every additive key, and only
        // when it says something — on, or a device chosen — so a machine
        // that never used it keeps its byte-for-byte file.
        if self.device_send_enabled {
            map.insert("device_send_enabled".into(), Value::Bool(true));
        }
        if !self.device_send_name.is_empty() {
            map.insert(
                "device_send_name".into(),
                Value::String(self.device_send_name.clone()),
            );
        }
        // **The tape's start and stop**, at the END like every additive key,
        // and only once it is moved off the shipped setting, so a machine
        // that never touched it keeps its byte-for-byte file.
        if self.start_stop != crate::motor::StartStop::default() {
            map.insert("start_stop".into(), self.start_stop.to_json());
        }
        // **The background switch**, at the END like every additive key, and
        // written only when OFF, since on is how it ships: a machine that
        // never touched it keeps its byte-for-byte file, and a file from
        // before the key reads as on.
        if !self.background_meters {
            map.insert("background_meters".into(), Value::Bool(false));
        }
        // **The pitch dial's colour**, at the END like every additive key. It
        // was read from the day it existed and never written, so a skin lost
        // its dial at every launch. Written only when it is not the theme's
        // own, which is what a file without it is read as: the files those
        // builds left behind come right by themselves, and every file nobody
        // has recoloured keeps its exact bytes.
        if self.varispeed_color != theme_dial(&self.theme_name) {
            map.insert("varispeed_color".into(), Value::String(self.varispeed_color.to_hex()));
        }
        // **What a controller is assigned to**, at the END like every
        // additive key, and only when there is something, so a machine
        // without a controller keeps its byte-for-byte file.
        for (key, list) in [("midi_controls", &self.midi_controls), ("desk_midi_controls", &self.desk_midi_controls)] {
            if !list.is_empty() {
                map.insert(key.into(), list.to_value());
            }
        }
        for (k, v) in &self.extra {
            map.insert(k.clone(), v.clone());
        }
        map
    }

    /// Saved after every mutation. Write errors are silently ignored (parity).
    pub fn save(&self) {
        self.save_to(&Self::path());
    }

    fn save_to(&self, path: &std::path::Path) {
        self.save_to_as(path, crate::desk_format::Format::current());
    }

    /// `save_to` in `format`: the road a test takes to a format-2 file
    /// without flipping [`crate::desk_format::WRITE_V8`].
    pub(crate) fn save_to_as(&self, path: &std::path::Path, format: crate::desk_format::Format) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if format == crate::desk_format::Format::V2 {
            self.before_first_format2(path);
        }
        // serde_json pretty-printing indents with 2 spaces, like Python's indent=2.
        if let Ok(text) = serde_json::to_string_pretty(&Value::Object(self.to_map_as(format))) {
            // Write-then-rename, the same shape `OverrideStore::save` already
            // uses. A bare `fs::write` truncates first, so a crash or a full
            // disk mid-write leaves a half-written file — and `load_from`
            // answers a parse error with ALL DEFAULTS, which it then saves over
            // the wreckage. One torn write costs every colour, size and
            // remembered position the user ever chose.
            //
            // Rare with one writer, and what the rare case costs is every
            // setting at once.
            //
            // The temp file sits beside the target so the rename stays within
            // one filesystem, which is what makes it atomic. Errors remain
            // silent (parity), but a failure can no longer destroy the previous
            // good file, and it must not leave debris behind either.
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                if std::fs::rename(&tmp, path).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    /// **What has to be on disk before the first format-2 write over
    /// `path`** (design 6.6 and 6.7), each written once and before the
    /// settings file changes, so a crash at any point leaves both behind:
    ///
    /// * `settings.pre-v23.json`, the legacy file byte for byte;
    /// * `.shelf-v23.pending`, naming the shuffle set the legacy global
    ///   shelf needs, unless the conversion already ran (`.shelf-v23`) or a
    ///   marker already stands (the first one wrote the true set: a later
    ///   load of the format-2 file raises none).
    ///
    /// A format-2 file on disk owes neither: its first write was earlier.
    /// The Minimal build, which never converts a shelf, still writes the
    /// marker, so the next full build converts with the right set.
    fn before_first_format2(&self, path: &std::path::Path) {
        let on_disk = std::fs::read(path).ok();
        let parsed = on_disk
            .as_deref()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        if parsed
            .as_ref()
            .and_then(|v| v.get("desk"))
            .is_some_and(crate::desk_format::is_format2)
        {
            return;
        }
        if let Some(bytes) = on_disk.as_deref() {
            let backup = path.with_file_name(SETTINGS_BACKUP_NAME);
            if !backup.exists() {
                write_atomic(&backup, bytes);
            }
        }
        let dir = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        if dir.join(SHELF_DONE_NAME).exists() || dir.join(SHELF_PENDING_NAME).exists() {
            return;
        }
        let was = parsed
            .as_ref()
            .and_then(|v| v.get("settings_version"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut marker = Map::new();
        marker.insert("settings_version".into(), Value::from(was));
        marker.insert(
            "shuffles".into(),
            Value::Array(
                self.shelf_shuffles()
                    .names()
                    .into_iter()
                    .map(|n| Value::String(n.to_owned()))
                    .collect(),
            ),
        );
        if let Ok(text) = serde_json::to_string_pretty(&Value::Object(marker)) {
            write_atomic(&dir.join(SHELF_PENDING_NAME), text.as_bytes());
        }
    }

    /// Where the copy taken before a destructive action lives.
    ///
    /// Beside `settings.json`, and named so a person poking at the folder can
    /// tell what it is without being told.
    pub fn backup_path() -> PathBuf {
        Self::path().with_file_name("settings.backup.json")
    }

    /// Put the CURRENT settings aside, so the next thing has a way back.
    ///
    /// **Deliberately not a `.bak` written on every save.** This app saves on
    /// every change — a fader, a colour, a window drag — so a backup that
    /// tracked every write would be a copy of the state you are trying to
    /// escape by the time you wanted it. It is taken at the one moment a
    /// backup means something: immediately before something irreversible.
    ///
    /// Written from memory rather than copied from disk, because memory is
    /// the truth: a setting changed this frame may not have reached the file
    /// yet, and a file copy would quietly restore a slightly older desk.
    pub fn write_backup(&self) -> bool {
        self.write_backup_to(&Self::backup_path())
    }

    /// The same, to a named path — the half a test can drive.
    ///
    /// `Settings::path` reads a process-global environment variable, so a
    /// test that pointed it somewhere safe would be changing it for every
    /// other test running beside it. `save_to`/`load_from` already split this
    /// way for the same reason.
    pub fn write_backup_to(&self, path: &std::path::Path) -> bool {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(text) = serde_json::to_string_pretty(&Value::Object(self.to_map())) else {
            return false;
        };
        // Write-then-rename, like every other file this app owns: a torn
        // backup is worse than none, because it looks like a way back.
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return false;
        }
        true
    }

    /// The copy, if there is a readable one. `None` covers both "never taken"
    /// and "will not parse", which are the same thing to a caller offering an
    /// Undo: there is nothing to go back to.
    pub fn load_backup() -> Option<Self> {
        Self::try_load_from(&Self::backup_path())
    }

    /// The same, from a named path.
    pub fn load_backup_from(path: &std::path::Path) -> Option<Self> {
        Self::try_load_from(path)
    }

    /// Whether an Undo has anything to offer.
    pub fn has_backup() -> bool {
        Self::backup_path().exists()
    }

    /// Put one part of the settings back to what a fresh install has.
    ///
    /// See [`ResetScope`] for why this is five narrow answers and one wide
    /// one rather than the single wide one it used to be.
    ///
    /// **Back to what a FRESH INSTALL gets, not to `Settings::default()`.**
    /// Inherited whole from `reset_to_defaults`, which this replaces, and the
    /// distinction is a trap somebody already fell into: a new install opens
    /// with every band showing and the old reset took you to
    /// keyboard-and-chord, so the app's own reset produced a state the app
    /// never starts in — and somebody pressing it to get back to how it came
    /// got LESS, three launches running, and reasonably concluded their
    /// settings were not being saved. `Settings::default()` remains the
    /// mechanical meaning: every field's zero value, and what a corrupt file
    /// falls back to, where rearranging somebody's window on top of a parse
    /// failure would be the wrong kindness.
    ///
    /// `extra` is not mentioned by any scope and so is never touched — the
    /// old function had to save and restore it by hand.
    pub fn reset(&mut self, scope: ResetScope) {
        let fresh = Self::first_launch();
        let all = scope == ResetScope::Everything;
        if all || scope == ResetScope::Colours {
            self.take_colours(&fresh);
        }
        if all || scope == ResetScope::Layout {
            self.take_layout(&fresh);
        }
        if all || scope == ResetScope::Playing {
            self.take_playing(&fresh);
        }
        if all || scope == ResetScope::Desk {
            self.take_desk(&fresh);
        }
        if all || scope == ResetScope::Devices {
            self.take_devices(&fresh);
        }
        // A reset is not a first launch: the migrations have already run, and
        // re-running them would put video back on for somebody who has just
        // asked for something to go back to how it was. The same two lines
        // `reset_to_defaults` has always carried, and for its reason.
        self.video_default_applied = true;
        self.shows_default_applied = true;
    }

    /// Every colour role, the theme that names them, the font, and the
    /// auto-palette the desk follows.
    ///
    /// `strip_colors` is here AND in [`Settings::take_desk`] — the one field two
    /// scopes own. It is a colour and it is a property of the desk, and somebody
    /// asking for either of those back means it either way.
    fn take_colours(&mut self, fresh: &Self) {
        self.dark_mode = fresh.dark_mode;
        self.dark_roles = fresh.dark_roles.clone();
        self.background_color = fresh.background_color;
        self.white_key_idle_color = fresh.white_key_idle_color;
        self.black_key_idle_color = fresh.black_key_idle_color;
        self.white_key_active_color = fresh.white_key_active_color;
        self.black_key_active_color = fresh.black_key_active_color;
        self.sustain_color = fresh.sustain_color;
        self.key_separator_color = fresh.key_separator_color;
        self.theory_line_color = fresh.theory_line_color;
        self.interval_text_color = fresh.interval_text_color;
        self.fx_knob_color = fresh.fx_knob_color;
        self.master_knob_color = fresh.master_knob_color;
        self.meter_bg_color = fresh.meter_bg_color;
        self.scope_draw_color = fresh.scope_draw_color;
        self.fx_strip_color = fresh.fx_strip_color;
        self.input_chip_color = fresh.input_chip_color;
        self.fretboard_color = fresh.fretboard_color;
        self.string_color = fresh.string_color;
        self.theme_name = fresh.theme_name.clone();
        self.chord_text_color = fresh.chord_text_color;
        self.recorder_bg_color = fresh.recorder_bg_color;
        self.heart_color = fresh.heart_color;
        self.show_heart = fresh.show_heart;
        self.auto_palette = fresh.auto_palette;
        self.palette_choice = fresh.palette_choice;
        self.palette_auto = fresh.palette_auto;
        self.arr_dark = fresh.arr_dark;
        self.me_dark = fresh.me_dark;
        self.melody_dark = fresh.melody_dark;
        self.fretboard_wood = fresh.fretboard_wood.clone();
        // Each row's paint, as the fresh desk paints the row in its place.
        for (n, row) in self.rows.iter_mut().enumerate() {
            row.color = fresh.rows.get(n).map_or(0, |r| r.color);
        }
        // The specials' paint too: a colour, and the desk's, like the rows'.
        for sr in crate::recorder::StripRef::SPECIALS {
            self.set_strip_paint(sr, fresh.strip_paint(sr));
        }
        self.custom_font_path = fresh.custom_font_path.clone();
        self.font_choice = fresh.font_choice.clone();
        self.varispeed_color = fresh.varispeed_color;
        // **Two roles no scope could put back.** A theme names them and the
        // reset never copied them, so "Reset everything" left whatever the
        // last theme had written. Invisible while the shipped settings and
        // the shipped theme agreed on their values; the moment a theme was
        // applied at first launch, `the_scopes_together_are_everything` said
        // so — which is exactly what that test is for.
        self.velocity_loud_color = fresh.velocity_loud_color;
        self.velocity_quiet_color = fresh.velocity_quiet_color;
    }

    /// Which bands are showing, where the window is, and how big it is.
    fn take_layout(&mut self, fresh: &Self) {
        self.window_size_percent = fresh.window_size_percent;
        self.borderless_mode = fresh.borderless_mode;
        // How the window paces itself in the background is a question about
        // the window, asked in the same View > Window hover as the border.
        self.background_meters = fresh.background_meters;
        self.window_x = fresh.window_x;
        self.window_y = fresh.window_y;
        // The SIZE as well as the position, or "puts the window back to its
        // opening size" is a sentence the dialog says and the reset does not
        // keep (the app asks the window for that size on the spot). Missed
        // when the pair was added because the partition test could only see
        // fields the WRITER emits, and an optional one that is `None` at
        // first launch is never written; it compares the structs as well
        // now, which is what catches this. The position is forgotten here
        // too, but the window does not move, and the geometry write-back
        // records where it stands again once the resize lands.
        self.window_w = fresh.window_w;
        self.window_h = fresh.window_h;
        self.show_chord_strip = fresh.show_chord_strip;
        self.show_piano = fresh.show_piano;
        self.show_fretboard = fresh.show_fretboard;
        self.show_recorder = fresh.show_recorder;
        self.theory_order = fresh.theory_order.clone();
        self.show_camera_pane = fresh.show_camera_pane;
        self.camera_pane_left = fresh.camera_pane_left;
        self.mixer_visible = fresh.mixer_visible;
        self.arr_visible = fresh.arr_visible;
        // Which view is showing belongs with how many lanes it shows.
        self.open_view = fresh.open_view;
        self.mixer_visible_at = fresh.mixer_visible_at;
        self.arr_visible_at = fresh.arr_visible_at;
        self.midi_keys_visible = fresh.midi_keys_visible;
        self.midi_editor_floating = fresh.midi_editor_floating;
        self.arr_header_w = fresh.arr_header_w;
        self.show_welcome = fresh.show_welcome;
        self.welcome_seen = fresh.welcome_seen.clone();
        self.show_take_summary = fresh.show_take_summary;
        self.drumpad_page = fresh.drumpad_page;
        // Where the pads open is a question about windows, asked with the
        // main window's own place above.
        self.drumpad_window = fresh.drumpad_window;
        self.drumpad_window_x = fresh.drumpad_window_x;
        self.drumpad_window_y = fresh.drumpad_window_y;
        // And the MIDI editor's, the same question.
        self.midi_editor_window = fresh.midi_editor_window;
        self.midi_editor_window_x = fresh.midi_editor_window_x;
        self.midi_editor_window_y = fresh.midi_editor_window_y;
        self.midi_editor_window_w = fresh.midi_editor_window_w;
        self.midi_editor_window_h = fresh.midi_editor_window_h;
        // And Melody's, with what it was left showing.
        self.melody_window_x = fresh.melody_window_x;
        self.melody_window_y = fresh.melody_window_y;
        self.melody_window_w = fresh.melody_window_w;
        self.melody_window_h = fresh.melody_window_h;
        self.melody_stacked = fresh.melody_stacked;
        self.melody_across_s = fresh.melody_across_s;
    }

    /// How the teaching surfaces and the editors are SET UP — the tuning, the
    /// capo, the key, the note names, the grids and the swing.
    ///
    /// Its own scope because none of the other four is where anybody would go
    /// looking for it: a capo is not a colour, not a window, not a channel and
    /// not a device, and folding it into one of them would make that scope's
    /// own sentence a lie.
    fn take_playing(&mut self, fresh: &Self) {
        self.prefer_flats = fresh.prefer_flats;
        self.chord_detection_enabled = fresh.chord_detection_enabled;
        self.show_piano_note_names = fresh.show_piano_note_names;
        self.show_fret_note_names = fresh.show_fret_note_names;
        self.keytoggle_enabled = fresh.keytoggle_enabled;
        self.teach_apply_all_keys = fresh.teach_apply_all_keys;
        self.fretboard_tuning = fresh.fretboard_tuning.clone();
        self.fretboard_custom_name = fresh.fretboard_custom_name.clone();
        self.fretboard_custom_open = fresh.fretboard_custom_open.clone();
        self.fretboard_capo = fresh.fretboard_capo;
        self.capo_style = fresh.capo_style.clone();
        self.theory_follow_midi = fresh.theory_follow_midi;
        self.theory_frames = fresh.theory_frames;
        self.theory_brightness = fresh.theory_brightness;
        self.staff_set = fresh.staff_set.clone();
        self.staff_note_names = fresh.staff_note_names;
        self.staff_key = fresh.staff_key;
        self.custom_staff_set = fresh.custom_staff_set.clone();
        self.guitar_intervals = fresh.guitar_intervals;
        self.arr_snap = fresh.arr_snap;
        self.arr_tempo_lane = fresh.arr_tempo_lane;
        // Each row's T switch, as the fresh desk sets the row in its place.
        for (n, row) in self.rows.iter_mut().enumerate() {
            row.theory = fresh.rows.get(n).is_some_and(|r| r.theory);
        }
        self.arr_grid_exp = fresh.arr_grid_exp;
        self.midi_snap = fresh.midi_snap;
        self.midi_grid_exp = fresh.midi_grid_exp;
        self.midi_swing = fresh.midi_swing;
        self.midi_swing_pct = fresh.midi_swing_pct;
        self.midi_triplet = fresh.midi_triplet;
        self.melody_snap = fresh.melody_snap;
        self.melody_grid_exp = fresh.melody_grid_exp;
        self.melody_triplet = fresh.melody_triplet;
        self.melody_swing_pct = fresh.melody_swing_pct;
        // The quantize window's own knobs, here beside the grids they are
        // the other road to. `midi_quantize_pct` is the strength for both.
        self.midi_quantize_pct = fresh.midi_quantize_pct;
        self.quantize_grid_exp = fresh.quantize_grid_exp;
        self.quantize_triplet = fresh.quantize_triplet;
        self.quantize_swing_pct = fresh.quantize_swing_pct;
        self.quantize_window_ms = fresh.quantize_window_ms;
        self.quantize_sensitivity = fresh.quantize_sensitivity;
        self.quantize_fit = fresh.quantize_fit.clone();
        self.transpose = fresh.transpose;
        self.show_transpose = fresh.show_transpose;
    }

    /// The sixteen channels and everything standing on them: gains, pans,
    /// names, colours, inputs, inserts, sends, mutes, solos, the routes, the
    /// buses, the effects, and the built-in instrument's patch.
    fn take_desk(&mut self, fresh: &Self) {
        // And the specials' names, paint, sends, mutes and solos. Not their
        // polarity: the rows' polarity is no part of this scope, and the
        // specials' was one mask with the rows'.
        let phase = crate::recorder::StripRef::SPECIALS.map(|sr| self.strip_switch(sr, StripSwitch::Phase));
        self.specials = fresh.specials.clone();
        for (sr, on) in crate::recorder::StripRef::SPECIALS.into_iter().zip(phase) {
            self.set_strip_switch(sr, StripSwitch::Phase, on);
        }
        // **The fresh desk's rows, and they are new tracks, so they wear new
        // ids** (design 3: "a cleared slot that is reused gets a fresh id").
        // Taking the fresh desk's identity ids 0..31 while the counter kept
        // rising would let an id this session had already handed out, and a
        // reorder may have put on another row, name a different row again:
        // anything still keyed by it (a sidecar written earlier this session,
        // a plugin's state name) would attach to the wrong track. Minted from
        // the counter, which only rises, and as many as the fresh desk has.
        // A spent counter (a hand-made file) fills as `pad_ids` does: the
        // lowest ids no reset row holds. Every row comes back whole: which
        // rows EXIST (a stale row on 8 was the owner's "Reset Everything"
        // complaint), their kinds, inputs, names, colours, faders, sends,
        // switches, T, folders and instruments.
        let mut next = self.next_track_id.max(fresh.next_track_id);
        let mut ids = Vec::with_capacity(fresh.rows.len());
        crate::desk_model::DeskModel::pad_ids(&mut ids, &mut next, fresh.rows.len());
        // **The fresh desk's bays and wiring, on those new ids**: each is
        // keyed by the fresh desk's own row ids, and a row's things stay on
        // the row (`rekey_rows`). The key edges among them: desk topology
        // like the routes, and a wiped desk keeping them would key tracks
        // that no longer exist. The bypassed bays for the plainer reason:
        // the reset empties every rack, so a flag kept from the wiped desk
        // would be waiting to switch off the first plugin somebody loads.
        (self.plugins, self.bypass, self.routes, self.insert_keys) =
            rekey_rows(&fresh.desk_ids(), &ids).tables(fresh);
        // The live rows' polarity and arms stay on their lanes: neither is
        // this scope's (it never took the polarity mask or the arm word).
        let kept: Vec<(bool, bool)> = self.rows.iter().map(|r| (r.phase, r.arm)).collect();
        self.rows = fresh
            .rows
            .iter()
            .zip(&ids)
            .enumerate()
            .map(|(n, (r, id))| {
                let (phase, arm) = kept.get(n).copied().unwrap_or((false, false));
                crate::desk_model::TrackRow { id: *id, phase, arm, ..r.clone() }
            })
            .collect();
        self.next_track_id = next;
        self.master_mono = fresh.master_mono;
        self.input_alias = fresh.input_alias.clone();
        self.input_alias_for = fresh.input_alias_for.clone();
        self.master_gain = fresh.master_gain;
        self.varispeed = fresh.varispeed;
        self.start_stop = fresh.start_stop;
        // The project's assignments name tracks and bays this has just taken
        // away. The app's are the hardware's (`take_devices`).
        self.desk_midi_controls = fresh.desk_midi_controls.clone();
        self.lufs_window = fresh.lufs_window;
        self.track_gain = fresh.track_gain;
        self.drums_gain = fresh.drums_gain;
        self.drums_pan = fresh.drums_pan;
        self.metronome_gain = fresh.metronome_gain;
        self.fx_return_gain = fresh.fx_return_gain;
        self.reverb_mix = fresh.reverb_mix;
        self.delay_mix = fresh.delay_mix;
        self.chorus_mix = fresh.chorus_mix;
        self.hpf_mix = fresh.hpf_mix;
        self.lpf_mix = fresh.lpf_mix;
        self.phaser_mix = fresh.phaser_mix;
        self.gain_mix = fresh.gain_mix;
        self.limiter_mix = fresh.limiter_mix;
        self.effect_params = fresh.effect_params.clone();
        self.bus_effect = fresh.bus_effect.clone();
        self.dx7_cartridge = fresh.dx7_cartridge.clone();
        self.dx7_patch = fresh.dx7_patch;
        self.keys_patch = fresh.keys_patch;
        self.metronome_on = fresh.metronome_on;
        self.metronome_in_take = fresh.metronome_in_take;
        // The click's SOUND goes back with the click's other switches. A
        // chosen file that no reset could clear would be a sound somebody is
        // stuck with — see `the_scopes_together_are_everything`, which is the
        // test that says so by name.
        self.click_sample = fresh.click_sample.clone();
        self.plugin_paths = fresh.plugin_paths.clone();
    }

    /// The hardware and the folders — the interface, the camera, the inputs,
    /// the buffer and the rate, where takes are written, and which project is
    /// open.
    ///
    /// **Deliberately its own scope, and deliberately part of no other.** Nobody
    /// presses “put the colours back” meaning “forget my audio interface”, and
    /// re-picking a device is the most tedious part of any recovery.
    /// `project_path` is here too: it defaults to empty, so a reset that took it
    /// silently orphaned the open session at the next launch.
    fn take_devices(&mut self, fresh: &Self) {
        self.record_dir = fresh.record_dir.clone();
        self.record_camera_uid = fresh.record_camera_uid.clone();
        self.record_audio_device = fresh.record_audio_device.clone();
        // Which box the sound comes out of is the same kind of fact as which
        // one it goes in through, and re-picking it is the same tedium.
        self.audio_output_device = fresh.audio_output_device.clone();
        self.record_input_channels = fresh.record_input_channels.clone();
        self.record_extra_inputs = fresh.record_extra_inputs.clone();
        self.record_input_off = fresh.record_input_off;
        self.record_buffer_frames = fresh.record_buffer_frames;
        self.record_sample_rate = fresh.record_sample_rate;
        // Beside the buffer size, because it is the same kind of decision:
        // what this MACHINE can carry, traded against how quickly the desk
        // answers. See `Settings::render_ahead_ms`.
        self.render_ahead_ms = fresh.render_ahead_ms;
        self.audio_system = fresh.audio_system.clone();
        self.media_default_dir = fresh.media_default_dir.clone();
        self.track_path = fresh.track_path.clone();
        self.project_path = fresh.project_path.clone();
        self.project_subdir = fresh.project_subdir;
        self.record_take_name = fresh.record_take_name.clone();
        self.record_open_when_done = fresh.record_open_when_done;
        self.record_hide_elapsed = fresh.record_hide_elapsed;
        self.record_export = fresh.record_export;
        self.record_count_in_beats = fresh.record_count_in_beats;
        self.record_count_in_bars = fresh.record_count_in_bars;
        self.record_time_signature = fresh.record_time_signature.clone();
        self.record_count_in_in_take = fresh.record_count_in_in_take;
        self.reastream_enabled = fresh.reastream_enabled;
        self.reastream_identifier = fresh.reastream_identifier.clone();
        self.reastream_host = fresh.reastream_host.clone();
        self.reastream_port = fresh.reastream_port;
        // The device send is the same kind of fact: which cable this
        // machine streams through.
        self.device_send_enabled = fresh.device_send_enabled;
        self.device_send_name = fresh.device_send_name.clone();
        // And which knob of which controller does what.
        self.midi_controls = fresh.midi_controls.clone();
    }

    /// The size the main window should open at, if the user has chosen one.
    ///
    /// **Refuses anything below the floor rather than clamping to it.** A
    /// hand-edited or corrupt pair could name a window three pixels tall, and
    /// an app that opens invisibly is indistinguishable from one that failed
    /// to start. `None` here means "the size your bands come to", which is
    /// always a window somebody can see.
    pub fn window_size_for_use(&self) -> Option<egui::Vec2> {
        let (w, h) = (self.window_w?, self.window_h?);
        let size = egui::Vec2::new(w as f32, h as f32);
        (size.x >= MIN_WINDOW.x && size.y >= MIN_WINDOW.y && size.x.is_finite()
            && size.y.is_finite())
        .then_some(size)
    }

    /// Where the drumpad's window stood last, if both coordinates are
    /// stored. Unclamped: the window is clamped onto a screen at its birth
    /// (`detached::birth_place`).
    pub fn drumpad_window_pos(&self) -> Option<egui::Pos2> {
        match (self.drumpad_window_x, self.drumpad_window_y) {
            (Some(x), Some(y)) => Some(egui::Pos2::new(x as f32, y as f32)),
            _ => None,
        }
    }

    /// Where the MIDI editor's window stood last, on the drumpad's terms.
    pub fn midi_editor_window_pos(&self) -> Option<egui::Pos2> {
        match (self.midi_editor_window_x, self.midi_editor_window_y) {
            (Some(x), Some(y)) => Some(egui::Pos2::new(x as f32, y as f32)),
            _ => None,
        }
    }

    /// The size the hand last gave that window, if both halves are stored.
    /// Unclamped, like the place: `detached::birth_size` holds it between
    /// what the editor can be drawn in and what the display can show.
    pub fn midi_editor_window_size(&self) -> Option<egui::Vec2> {
        match (self.midi_editor_window_w, self.midi_editor_window_h) {
            (Some(w), Some(h)) => Some(egui::Vec2::new(w as f32, h as f32)),
            _ => None,
        }
    }

    /// Where the Melody window stood last, on the same terms.
    pub fn melody_window_pos(&self) -> Option<egui::Pos2> {
        match (self.melody_window_x, self.melody_window_y) {
            (Some(x), Some(y)) => Some(egui::Pos2::new(x as f32, y as f32)),
            _ => None,
        }
    }

    /// The size the hand last gave that window, if both halves are stored.
    pub fn melody_window_size(&self) -> Option<egui::Vec2> {
        match (self.melody_window_w, self.melody_window_h) {
            (Some(w), Some(h)) => Some(egui::Vec2::new(w as f32, h as f32)),
            _ => None,
        }
    }

    /// Remembered main-window position, if both coordinates are stored.
    pub fn window_pos_for_use(&self) -> Option<egui::Pos2> {
        match (self.window_x, self.window_y) {
            (Some(x), Some(y)) => Some(egui::Pos2::new(x as f32, y as f32)),
            _ => None,
        }
    }

    /// The fingerboard wood, falling back rather than rewriting the file.
    pub fn fretboard_wood(&self) -> crate::fretboard_panel::Wood {
        crate::fretboard_panel::Wood::from_key(&self.fretboard_wood)
    }

    /// Where takes go.
    ///
    /// Resolved here rather than stored, so an absent `record_dir` follows the
    /// machine rather than whatever the machine looked like when the file was
    /// written. `dirs::video_dir()` is the right call on all three platforms —
    /// it reads `FOLDERID_Videos` on Windows and `$XDG_VIDEOS_DIR` on Linux
    /// rather than assuming an English folder name, which is the bug in every
    /// hardcoded `~/Videos`.
    ///
    /// **Never the Desktop and never the bundle directory.** The fallback when
    /// the platform has no videos folder at all is the home directory, because
    /// a take written next to the executable is one nobody finds again and one
    /// that fails outright inside a signed `.app`.
    pub fn record_root(&self) -> PathBuf {
        Self::chosen(&self.record_dir).unwrap_or_else(|| self.media_root().join("Takes"))
    }

    /// Where PROJECTS are written.
    pub fn project_root(&self) -> PathBuf {
        Self::chosen(&self.project_dir).unwrap_or_else(|| self.media_root().join("Projects"))
    }

    /// Where an EXPORT lands when the dialog does not name a folder.
    pub fn export_root(&self) -> PathBuf {
        Self::chosen(&self.export_dir).unwrap_or_else(|| self.media_root().join("Exports"))
    }

    /// Where saved PRESETS live: built-in effect settings, Keys patches,
    /// drum kits. One home with a subfolder per unit — the subfolders are
    /// made lazily on the first save, not here and not at launch, so an
    /// install that never saved a preset carries an empty `Presets` and
    /// nothing else.
    pub fn preset_root(&self) -> PathBuf {
        Self::chosen(&self.preset_dir).unwrap_or_else(|| self.media_root().join("Presets"))
    }

    /// Where captured IMPULSE RESPONSES live: what the IR wizard saves and
    /// what the convolver's shelf scans. Beside `Presets` for the same
    /// reason presets sit beside projects — a small library of files people
    /// keep, share, and point other software at.
    pub fn irs_root(&self) -> PathBuf {
        Self::chosen(&self.irs_dir).unwrap_or_else(|| self.media_root().join("IRs"))
    }

    /// Where DX7 BANKS are kept: what the picker's Save bank writes, where
    /// its Load bank opens when a strip names no bank of its own, and where
    /// `default.syx` — the bank the instrument opens on in that case — is
    /// looked for. The owner's words: "Default save area AND where the
    /// default bank is stored and loaded from now". No override key, unlike
    /// its five siblings: the owner named the folder, and a second place for
    /// the default bank to be is a second place for it not to be found.
    ///
    /// Upper case because that is how the owner spelled it, and a folder's
    /// name is the one thing about it a person types. The host spells the
    /// same word in `dx7::staging::SYSEX_FOLDER`, and a test there holds the
    /// two together.
    ///
    /// **Not one of [`Self::media_roots`], and not made at launch.** Both
    /// panels that open on it go through the host's `panel_start` as one of
    /// OUR folders, which makes it on the way in — the same lazy moment the
    /// per-unit preset drawers have. It sits under `media_root` like the five,
    /// so `TANGENT_MEDIA_ROOT` and this crate's per-thread test root cover it
    /// too; it is left off the list only so that launch does not make it.
    pub fn sysex_root(&self) -> PathBuf {
        self.media_root().join("SYSEX")
    }

    /// **The five folders Tangent keeps things in**, in the order the cog
    /// card lists them: takes, projects, exports, presets, IRs. (The SYSEX
    /// shelf is not among them — see [`Self::sysex_root`].)
    ///
    /// Named in one place because the host creates them at launch and the
    /// SHOW buttons open them, and a caller that forgot one of them is
    /// exactly how the buttons came to open onto nothing.
    pub fn media_roots(&self) -> [PathBuf; 5] {
        [
            self.record_root(),
            self.project_root(),
            self.export_root(),
            self.preset_root(),
            self.irs_root(),
        ]
    }

    /// Everything Tangent writes for a person, under one roof.
    ///
    /// **`Documents/Tangent Media`, with `Takes`, `Projects` and `Exports`
    /// inside it.** It used to be the platform's VIDEO folder with a
    /// `Tangent` subfolder, projects nested inside that, and exports beside
    /// whichever project made them — three kinds of thing in two places,
    /// with the documents filed under video because the takes happened to be
    /// mp4s.
    ///
    /// `tangent_core::config::documents` is the right call on all three
    /// platforms: it reads `FOLDERID_Documents` on Windows and
    /// `$XDG_DOCUMENTS_DIR` on Linux rather than assuming an English folder
    /// name, which is the bug in every hardcoded `~/Documents`. It is the one
    /// road to a person's home (`tangent_core::config::home`), so a test
    /// build of any crate gets its scratch folder's `Documents` instead.
    ///
    /// **Never the Desktop and never the bundle directory.** The fallback
    /// when the platform has no documents folder at all is the home
    /// directory, because a take written next to the executable is one
    /// nobody finds again and one that fails outright inside a signed
    /// `.app`.
    ///
    /// **`TANGENT_MEDIA_ROOT` points a build at any folder**, a developer's
    /// switch beside `TANGENT_CONFIG_DIR`. The unlimited-tracks branch kept
    /// its internal builds in `Documents/Tangent Media Staging` until its
    /// last wave, so nothing it wrote landed among the release's projects;
    /// the first build after it opens the real folder, and a legacy document
    /// is kept as `<doc>.pre-v8` beside itself before its first format-2 save.
    pub fn media_root(&self) -> PathBuf {
        // **Never the owner's own folder under test**, for the reason
        // `Settings::path` gives: a test that built an app on
        // `Settings::default()` and pressed New wrote a blank document over
        // the real `Projects/Untitled` - the live session's own folder - on
        // every `cargo test`. An override honoured in every build, as that
        // one is, and this crate's own tests on a per-thread temp root.
        if let Some(p) = std::env::var_os("TANGENT_MEDIA_ROOT") {
            return PathBuf::from(p);
        }
        #[cfg(test)]
        {
            return test_path().with_file_name("Tangent Media");
        }
        #[cfg(not(test))]
        {
            Self::default_media_root()
        }
    }

    /// `Documents/Tangent Media`. Apart from [`Self::media_root`] so that
    /// the choice is testable without the environment and without the
    /// per-thread test root in the way; it only names a path and creates
    /// nothing.
    fn default_media_root() -> PathBuf {
        tangent_core::config::documents()
            .or_else(tangent_core::config::home)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Tangent Media")
    }

    /// A folder the user actually chose, or nothing. An empty string is not
    /// a choice.
    fn chosen(d: &Option<String>) -> Option<PathBuf> {
        d.as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
    }

    /// Where takes went before the move to `Documents/Tangent Media`.
    ///
    /// Kept so [`Self::pin_legacy_media_root`] can find an install that
    /// already has work in it.
    fn legacy_record_root() -> PathBuf {
        // **Never the owner's own take folder under test**, for the reason
        // `media_root` gives: `Settings::load` runs the pin, so a test that
        // loads settings would look in the real `Movies/Tangent` and, finding
        // work there, aim that test's takes at it. The unlimited-tracks
        // branch's internal builds kept the pin inert (`STAGING`), which hid
        // this from every test; the pin runs again since its last wave, so a
        // test looks in a per-thread folder that holds nothing. The rule
        // itself is pinned on a temp folder through `pin_legacy_media_root_at`.
        #[cfg(test)]
        {
            return test_path().with_file_name("Legacy Takes");
        }
        #[cfg(not(test))]
        {
            Self::default_legacy_record_root()
        }
    }

    /// `Movies/Tangent` (the platform's video folder), through the one road
    /// to a person's home. Apart from [`Self::legacy_record_root`] for the
    /// reason [`Self::default_media_root`] is: this crate's per-thread test
    /// folder stands in front of it there, and the road itself is what a
    /// test has to see.
    fn default_legacy_record_root() -> PathBuf {
        tangent_core::config::videos()
            .or_else(tangent_core::config::home)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Tangent")
    }

    /// **Throw away a `screen_reader_mode` that the app guessed at.**
    ///
    /// The detection asked egui whether it was building an accesskit tree,
    /// which is true whenever the feature is compiled in — so on macOS it
    /// said "a reader is attached" on every launch, with VoiceOver off, and
    /// the answer was WRITTEN TO THIS FILE. A saved value outlives the fix:
    /// the probe is honest now, but every file it already poisoned still
    /// says yes, and the visible symptom is that Tab walks a hidden
    /// accessibility overlay instead of switching views.
    ///
    /// Clearing it by hand was tried and is not enough — a running instance
    /// held the old value in memory and saved it straight back over the
    /// edit. It has to be the file's own business, once, on load.
    ///
    /// **Once**, so somebody who turns it on from the menu afterwards keeps
    /// it. `reader_mode_v20` is the marker.
    ///
    /// `reader_attached_now` is the OS's launch-time answer — see
    /// `desktop::os_reader_attached`, crossing as a plain bool because this
    /// crate may not name a platform. It exists because the wipe cannot
    /// otherwise tell the poison apart from a choice: a pre-v20 file saying
    /// `true` on a machine where a reader is PROVABLY running right now is a
    /// setting somebody relies on, not a guess to clear, and wiping it would
    /// silently hand a VoiceOver user detached windows on their first 5.x
    /// launch. The marker still lands either way, so the question is asked
    /// exactly once.
    pub fn clear_guessed_reader_mode(&mut self, reader_attached_now: bool) -> bool {
        if self.reader_mode_v20 {
            return false;
        }
        self.reader_mode_v20 = true;
        if !reader_attached_now {
            self.screen_reader_mode = false;
        }
        true
    }

    /// **An install with takes already in the old place keeps them.**
    ///
    /// Changing a default silently relocates everybody who never chose: the
    /// next launch would open on an empty Takes folder and a project list
    /// with nothing in it, with the old work still on disk and no sign of
    /// where. So the move applies to people who have nothing to move, and
    /// anybody else is PINNED to where their work already is — which they
    /// can then change from the Project section of the settings panel, on
    /// purpose, knowing what is where.
    ///
    /// Runs once; `media_root_v20` is the marker.
    pub fn pin_legacy_media_root(&mut self) -> bool {
        self.pin_legacy_media_root_at(&Self::legacy_record_root())
    }

    /// [`Self::pin_legacy_media_root`]'s rule against a given old take
    /// folder: the test's road, on a temp folder rather than the real
    /// `Movies/Tangent`.
    fn pin_legacy_media_root_at(&mut self, old: &std::path::Path) -> bool {
        if self.media_root_v20 {
            return false;
        }
        self.media_root_v20 = true;
        let old = old.to_path_buf();
        let has_work = std::fs::read_dir(&old).is_ok_and(|mut d| d.next().is_some());
        if !has_work {
            return true;
        }
        if self.record_dir.is_none() {
            self.record_dir = Some(old.to_string_lossy().into_owned());
        }
        // Projects lived INSIDE the take folder, so they are pinned to that
        // same nested place rather than to the new one.
        if self.project_dir.is_none() {
            let nested = old.join("Projects");
            if nested.is_dir() {
                self.project_dir = Some(nested.to_string_lossy().into_owned());
            }
        }
        true
    }

    /// Count-in length in BEATS: [`Settings::count_in_bars`] at the take's
    /// time signature, so the clamp is on the bars, not on this.
    ///
    /// Sanitised at the point of use, like the tuning and the capo: a file
    /// from a later build with a 12-bar count-in keeps its 12 in the file and
    /// counts in for 8, the longest this build offers. The legacy
    /// `record_count_in_beats` key is not read here at all, and is written
    /// back as this number (see its own doc).
    pub fn count_in_beats(&self) -> u32 {
        self.time_signature().beats_in(self.count_in_bars())
    }

    /// Count-in length in BARS.
    pub fn count_in_bars(&self) -> u32 {
        self.record_count_in_bars.clamp(0, 8) as u32
    }

    /// Frames per callback, or `None` for the device's own default.
    ///
    /// Sanitised at the point of use like every other stored choice: a file
    /// with 999 in it keeps its 999 and runs at the nearest size that exists.
    pub fn buffer_frames(&self) -> Option<u32> {
        let want = self.record_buffer_frames;
        if want <= 0 {
            return None;
        }
        let want = want.clamp(0, i64::from(u32::MAX)) as u32;
        crate::recorder::BUFFER_CHOICES
            .into_iter()
            .min_by_key(|c| c.abs_diff(want))
    }

    /// Sample rate for both streams, or `None` for the device's own.
    ///
    /// Sanitised at the point of use like the buffer size, and by the same
    /// rule: a file naming a rate this build does not offer keeps it in the
    /// file and runs at the device's own, rather than being silently rewritten
    /// to something the user did not choose.
    pub fn sample_rate(&self) -> Option<u32> {
        let want = self.record_sample_rate;
        if want <= 0 {
            return None;
        }
        let want = want.clamp(0, i64::from(u32::MAX)) as u32;
        crate::recorder::SAMPLE_RATE_CHOICES
            .into_iter()
            .find(|c| *c == want)
    }

    /// **The one rule for what a render-ahead figure may be**, because it
    /// was written twice and the two copies disagreed.
    ///
    /// A NEGATIVE is AUTO and must survive: the engine reads it as "work the
    /// grain out from the buffer" (`GRAIN_AUTO`). Any negative folds onto -1
    /// so no file can invent a second spelling of the same mode (`-0.0` is not
    /// negative and reads as OFF), and anything else is clamped to the range
    /// the panel offers.
    ///
    /// The loader had this right from the day Auto shipped. The DIALOG did
    /// not: it clamped to `0.0..=50.0`, which turned the Auto the panel had
    /// just sent into OFF, so the mode could be chosen and never stuck -
    /// reported as "render ahead is a setting that does not stick on". One
    /// function now, called from both, because a rule spelled in two places
    /// is a rule that drifts.
    #[must_use]
    pub fn sane_render_ahead(ms: f64) -> f64 {
        if !ms.is_finite() {
            return 0.0;
        }
        if ms < 0.0 { -1.0 } else { ms.clamp(0.0, 50.0) }
    }

    /// The audio system, or `None` for the platform's own.
    pub fn audio_system(&self) -> Option<&str> {
        let name = self.audio_system.trim();
        (!name.is_empty()).then_some(name)
    }

    /// The take's time signature, sanitised at the point of use.
    ///
    /// Like the tuning and the capo: a file from a later build with `13/16` in
    /// it keeps its 13/16 in the file and plays in the nearest thing this build
    /// understands — which, since anything valid is understood, is itself.
    pub fn time_signature(&self) -> crate::recorder::TimeSignature {
        crate::recorder::TimeSignature::parse(&self.record_time_signature).unwrap_or_default()
    }

    /// Convert a pre-bars count-in once.
    ///
    /// The old key was BEATS and the offered values were 0, 4 and 8 — which in
    /// 4/4, the only signature that existed, are 0, 1 and 2 bars. Anything else
    /// divides and rounds, and a count-in somebody had set to a non-zero number
    /// of beats never becomes zero bars: silently removing somebody's count-in
    /// is worse than rounding it up.
    fn convert_count_in_to_bars(&mut self) {
        let beats = self.record_count_in_beats.max(0);
        let per_bar = i64::from(self.time_signature().beats.max(1));
        self.record_count_in_bars = if beats == 0 {
            0
        } else {
            (beats / per_bar).max(1)
        };
    }

    /// Everything the band renders but does not own, in one value.
    pub fn knobs(&self) -> crate::recorder::Knobs {
        crate::recorder::Knobs {
            gains: crate::recorder::Gains {
                metronome: self.metronome_gain as f32,
                master: self.master_gain as f32,
                track: self.track_gain as f32,
                fx_return: self.fx_return_gain as f32,
            },
            metronome_on: self.metronome_on,
            metronome_in_take: self.metronome_in_take,
            // ONE tempo, shared with the SMF's tempo mark. A click at 90
            // against a file that says 120 is a take nobody can edit later.
            tempo_bpm: self.record_export.tempo_bpm,
            count_in_beats: self.count_in_beats(),
            count_in_bars: self.count_in_bars(),
            time_signature: self.time_signature(),
            fx: crate::recorder::FxSends {
                reverb: self.reverb_mix as f32,
                delay: self.delay_mix as f32,
                chorus: self.chorus_mix as f32,
                phaser: self.phaser_mix as f32,
                hpf: self.hpf_mix as f32,
                lpf: self.lpf_mix as f32,
                gain: self.gain_mix as f32,
                limiter: self.limiter_mix as f32,
            },
        }
    }

    /// The board the fretboard view draws, from whatever is in the file.
    ///
    /// Every value is sanitised HERE rather than on load, so a settings file
    /// written by a later build (a tuning this one has never heard of, a capo
    /// of 40) still opens, still draws something sensible, and still keeps its
    /// own values when it goes back to the build that understands them.
    /// What the capo is made of. Unknown values fall back to wood here rather
    /// than on load, so a file from a later build keeps its own value.
    pub fn capo_style(&self) -> crate::fretboard_panel::CapoStyle {
        crate::fretboard_panel::CapoStyle::from_key(&self.capo_style)
    }

    /// D-UI-17: the theory band's elements, in the order they are drawn.
    pub fn theory_views(&self) -> crate::theory_panel::Views {
        crate::theory_panel::Views::from_keys(&self.theory_order)
    }

    /// Toggle one element: off if it is on, on at the RIGHT-HAND END if it is
    /// not. Keeping this in one place means the number keys and the menu cannot
    /// disagree about what a toggle does — and what it does is the whole of the
    /// band's reordering vocabulary. See `Views::toggled`.
    pub fn toggle_theory_view(&mut self, v: crate::theory_panel::View) {
        self.theory_order = self.theory_views().toggled(v).keys();
    }

    pub fn set_theory_views(&mut self, views: &crate::theory_panel::Views) {
        self.theory_order = views.keys();
    }

    /// The value `fretboard_tuning` holds when the custom tuning is selected.
    ///
    /// A sentinel rather than a separate boolean, so there is exactly one field
    /// answering "which tuning is in use" and no way for two of them to
    /// disagree. It cannot collide with a preset: `Tuning::by_name` is checked
    /// first and no preset is called this.
    pub const CUSTOM_TUNING: &str = "Custom";

    /// The user's custom tuning, if one has been built and is still valid.
    ///
    /// Re-validated on every read rather than trusted. The file is editable by
    /// hand and is shared with older and newer builds, and an invalid tuning —
    /// one whose strings do not ascend — would break the voicing solver's
    /// monotone search invariant rather than merely looking wrong.
    pub fn custom_tuning(&self) -> Option<tangent_core::fretboard::Tuning> {
        use tangent_core::fretboard::Tuning;
        let name = self.fretboard_custom_name.as_ref()?;
        let open = self.fretboard_custom_open.as_ref()?;
        let pitches: Option<Vec<u8>> = open
            .split(',')
            .map(|p| p.trim().parse::<u8>().ok())
            .collect();
        Tuning::custom(name.clone(), pitches?).ok()
    }

    pub fn fretboard_spec(&self) -> tangent_core::fretboard::FretboardSpec {
        use tangent_core::fretboard::{FretboardSpec, Tuning};
        // A preset wins on name; then the custom tuning; then Standard. The
        // fallback is deliberate and silent: a settings file naming a tuning
        // this build does not have (an older build, or a hand edit) opens on
        // Standard rather than refusing to start, and the stored name is left
        // alone so a newer build still finds it.
        let tuning = Tuning::by_name(&self.fretboard_tuning)
            .cloned()
            .or_else(|| {
                (self.fretboard_tuning == Self::CUSTOM_TUNING)
                    .then(|| self.custom_tuning())
                    .flatten()
            })
            .unwrap_or_else(Tuning::standard);
        let frets = FretboardSpec::default().frets;
        FretboardSpec {
            tuning,
            frets,
            // A capo at or past the last fret is a board with nothing on it.
            // The solver handles that honestly, but nobody means it, so the
            // stored value is clamped to something playable instead.
            capo: self.fretboard_capo.clamp(0, frets as i64 - 1) as u8,
        }
    }
}

/// The smallest the main window may be dragged to.
///
/// **Measured, not chosen.** It used to be moot: the window was pinned
/// un-resizable by setting its minimum and maximum to the same size, so
/// "how small can this get" had no answer. Now that it can be dragged, a
/// floor is the difference between a small window and a window whose panels
/// are drawing titles over empty rectangles — which looks like a rendering
/// fault rather than like "too small", and is the exact failure the popped-out
/// theory window's floor was measured to prevent (the window is gone; the
/// measurement stands).
///
/// The width comes from there: the diagrams are the first thing to give up,
/// and they give up at 540. The height is what the shipped band stack comes
/// to at that width plus the recorder band. `the_floor_is_where_a_band_gives_up`
/// asserts both halves — that everything still draws AT the floor, and that
/// something stops below it, so the number is not merely a number nobody
/// checked.
pub const MIN_WINDOW: egui::Vec2 = egui::Vec2::new(560.0, 320.0);

/// **Can the window's edges be dragged?**
///
/// **Back on, and the reason it was off has gone.** It was retired at the
/// owner's word because the layout is aspect-locked by construction — every
/// band's height is a fixed fraction of the window's width — so a window at
/// any other aspect got bands of the theme's ground above and below the
/// picture. Correct letterboxing, and it still looked wrong: a 553-point
/// layout centred in a 1377-point window.
///
/// That is fixed rather than worked around. `fill_bands` no longer scales
/// every band by one factor: the piano and the neck keep the height a window
/// gives them, because their heights are what make the keys the shape of keys
/// and put the frets where a guitarist expects them, and the THEORY band
/// absorbs the difference in both directions. So a window at any aspect is
/// the instruments at their own shape with more or fewer diagrams above them,
/// which is not a letterbox at all.
///
/// **And this is what makes MAXIMISE work.** macOS has tiled windows by
/// dragging them to an edge since Sequoia, and it will not tile a window
/// whose resizable style mask is clear — so `false` here did not merely
/// remove an edge to drag, it made the OS's own maximise gesture silently do
/// nothing. This comment used to claim "the presets, fullscreen and maximise
/// cover the sizes anybody needs", and two of those three were true.
///
/// The 5.0 audit called the fixed-size window out under accessibility. It
/// was right to, and this is the answer.
pub const RESIZABLE: bool = true;

/// **Snap a dragged window back onto the layout's own aspect?**
///
/// The layout is aspect-locked by construction — every band's height is a
/// fixed fraction of the width — so there is one height per width and every
/// other height is empty ground. Snapping keeps the window on that curve and
/// keeps the picture edge to edge.
///
/// `false` lets a window be dragged to ANY shape, which is what the owner
/// asked for to test the letterboxing: the bands are fitted and centred and
/// the surplus is the theme's own ground, so a window off the curve is
/// legible rather than broken. Off while that is being looked at; the snap
/// is what makes the window feel machined when it is on.
pub const ASPECT_SNAP: bool = false;

/// Keep a window fully on the monitor it is being placed on. A remembered
/// position is worthless if the monitor it referred to is gone, which is the
/// normal state of affairs for anyone who ever undocks a laptop.
/// **A window no bigger than the screen it opens on.**
///
/// The sibling of [`clamp_to_monitor`], which places a window and assumes its
/// size is sane. A remembered size is not: size a dialog on a desktop, carry
/// the laptop to a meeting, and the window that reopens is the one the desktop
/// could hold. The position clamp then pins its top-left on screen and the
/// rest of it hangs off the bottom, which is the same failure the main
/// window had.
///
/// A small reserve comes off both edges so the window lands INSIDE the screen
/// rather than exactly filling it — a window flush to every edge has no
/// title bar left to grab.
pub fn clamp_size_to_monitor(size: egui::Vec2, monitor: Option<egui::Vec2>) -> egui::Vec2 {
    let Some(m) = monitor else { return size };
    if m.x <= 0.0 || m.y <= 0.0 {
        return size;
    }
    const RESERVE: f32 = 48.0;
    egui::Vec2::new(
        size.x.min((m.x - RESERVE).max(240.0)),
        size.y.min((m.y - RESERVE).max(160.0)),
    )
}

pub fn clamp_to_monitor(
    pos: egui::Pos2,
    size: egui::Vec2,
    monitor: Option<egui::Vec2>,
) -> egui::Pos2 {
    let Some(m) = monitor else { return pos };
    if m.x <= 0.0 || m.y <= 0.0 {
        return pos;
    }
    egui::Pos2::new(
        pos.x.clamp(0.0, (m.x - size.x).max(0.0)).round(),
        pos.y.clamp(0.0, (m.y - size.y).max(0.0)).round(),
    )
}

/// **A row flag as the mask the tests written before the desk was rows
/// pinned it**, bit r for row r (rows past 63 have no bit), and the way
/// back. Test-only: the live desk keeps each flag in its row.
#[cfg(test)]
impl Settings {
    pub(crate) fn word(&self, f: fn(&crate::desk_model::TrackRow) -> bool) -> u64 {
        self.rows.iter().take(64).enumerate().filter(|(_, r)| f(r)).fold(0, |w, (n, _)| w | 1 << n)
    }

    pub(crate) fn set_word(&mut self, f: fn(&mut crate::desk_model::TrackRow) -> &mut bool, word: u64) {
        for (n, r) in self.rows.iter_mut().enumerate() {
            *f(r) = n < 64 && (word >> n) & 1 == 1;
        }
    }
}

#[cfg(test)]
mod tests {

    /// **Four kinds of thing, four folders, one roof.**
    ///
    /// Takes used to go to the platform's VIDEO folder, projects to a
    /// subfolder of that, and exports beside whichever project made them —
    /// so choosing where takes went silently moved the documents too, and
    /// there was no answer at all to "where are my exports". Presets joined
    /// as the fourth: the recipes people keep, beside the work they made.
    fn roots_contain(roots: &[PathBuf], p: &PathBuf) -> bool {
        roots.iter().any(|r| r == p)
    }

    #[test]
    fn the_four_media_folders_are_separate_and_default_under_documents() {
        let s = Settings::default();
        let root = s.media_root();
        assert!(
            root.ends_with("Tangent Media"),
            "the media root is {}",
            root.display()
        );
        assert_eq!(s.record_root(), root.join("Takes"));
        assert_eq!(s.project_root(), root.join("Projects"));
        assert_eq!(s.export_root(), root.join("Exports"));
        assert_eq!(s.preset_root(), root.join("Presets"));
        // The IRs joined as the fifth: captured hardware, kept beside the
        // presets it behaves like.
        assert_eq!(s.irs_root(), root.join("IRs"));
        // And the SYSEX shelf beside them: DX7 banks, spelled the way the
        // owner spelled it, with the default bank in it. Never overridable,
        // and not a root — it is made by the panels that open on it.
        assert_eq!(s.sysex_root(), root.join("SYSEX"));
        assert!(!roots_contain(&s.media_roots(), &s.sysex_root()));
        // All five are DIFFERENT places, which is the whole point.
        let roots = s.media_roots();
        for (i, a) in roots.iter().enumerate() {
            for b in &roots[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// The preset folder override is its own key, survives a round trip, and
    /// sits at the END of the file's own keys — new keys never land in the
    /// middle, where they would reorder everybody's file on the next save.
    #[test]
    fn the_preset_folder_override_round_trips_at_the_end_of_the_map() {
        let mut s = Settings::default();
        // Absent until chosen, so an untouched file keeps its shape.
        assert!(!s.to_map().contains_key("preset_dir"));
        s.preset_dir = Some("/tmp/my-presets".to_owned());
        let map = s.to_map();
        assert_eq!(
            map.keys().last().map(String::as_str),
            Some("preset_dir"),
            "preset_dir is not the last of our own keys"
        );
        let back = Settings::from_map(map);
        assert_eq!(back.preset_dir.as_deref(), Some("/tmp/my-presets"));
        assert_eq!(
            back.preset_root(),
            PathBuf::from("/tmp/my-presets")
        );
        // And an empty string is not a choice, exactly as for the other
        // three folders.
        let mut blank = Settings::default();
        blank.preset_dir = Some("   ".to_owned());
        assert_eq!(
            blank.preset_root(),
            blank.media_root().join("Presets")
        );
    }

    /// The IR folder override is its own key, survives a round trip, and is
    /// written at the END of the map with the other additive keys — after
    /// `preset_dir`, which it joined after.
    #[test]
    fn the_ir_folder_override_round_trips_at_the_end_of_the_map() {
        let mut s = Settings::default();
        // Absent until chosen, so an untouched file keeps its shape.
        assert!(!s.to_map().contains_key("irs_dir"));
        s.irs_dir = Some("/tmp/my-irs".to_owned());
        let map = s.to_map();
        assert_eq!(
            map.keys().last().map(String::as_str),
            Some("irs_dir"),
            "irs_dir is not the last of our own keys"
        );
        let back = Settings::from_map(map);
        assert_eq!(back.irs_dir.as_deref(), Some("/tmp/my-irs"));
        assert_eq!(back.irs_root(), PathBuf::from("/tmp/my-irs"));
        // An empty string is not a choice, exactly as for the other four.
        let mut blank = Settings::default();
        blank.irs_dir = Some("   ".to_owned());
        assert_eq!(blank.irs_root(), blank.media_root().join("IRs"));
    }

    /// Each folder is chosen on its own, and choosing one moves nothing else.
    #[test]
    fn choosing_one_folder_leaves_the_other_two_alone() {
        let mut s = Settings::default();
        let projects = s.project_root();
        let exports = s.export_root();
        s.record_dir = Some("/tmp/somewhere-else".to_owned());
        assert_eq!(s.record_root(), PathBuf::from("/tmp/somewhere-else"));
        assert_eq!(s.project_root(), projects, "the projects followed the takes");
        assert_eq!(s.export_root(), exports, "the exports followed the takes");
        // An empty string is not a choice: it falls back rather than
        // resolving to the current directory.
        s.project_dir = Some("   ".to_owned());
        assert_eq!(s.project_root(), projects);
    }

    /// **Resetting the desk leaves NO channel standing.**
    ///
    /// It left one: every other thing a channel is was put back — name,
    /// colour, input, inserts, send, fader — but `tracks_added`, the mask
    /// that says a channel EXISTS, was not in the list. So the row came back
    /// blank and stayed on the desk. The owner found it as "a stale channel
    /// on 8", which is exactly what a bit nobody cleared looks like.
    ///
    /// Written against the WHOLE struct rather than against a list of
    /// fields, so the next thing somebody adds to a channel is caught here
    /// if they forget the reset — which is how this one got through.
    #[test]
    fn resetting_the_desk_leaves_no_channel_behind() {
        use super::ResetScope;
        let mut s = Settings::first_launch();
        // A track on slot 8, the way `add_bare_track` makes one, plus the
        // other per-channel marks.
        s.set_word(|r| &mut r.added, s.word(|r| r.added) | (1 << 8));
        s.rows.iter_mut().for_each(|r| r.theory = true);
        s.master_mono = true;
        s.rows[8].name = "GHOST".to_owned();

        s.reset(ResetScope::Desk);

        let fresh = Settings::first_launch();
        assert_eq!(
            s.word(|r| r.added), fresh.word(|r| r.added),
            "a channel survived the reset: mask {:b}",
            s.word(|r| r.added)
        );
        assert_eq!(s.word(|r| r.theory), fresh.word(|r| r.theory));
        assert_eq!(s.master_mono, fresh.master_mono);
        assert_eq!(
            s.rows.get(8).map_or("", |r| r.name.as_str()),
            fresh.rows.get(8).map_or("", |r| r.name.as_str()),
            "a channel kept its name through the reset"
        );

        // And "Everything" is at least as thorough as "The Desk".
        let mut all = Settings::first_launch();
        all.set_word(|r| &mut r.added, all.word(|r| r.added) | (1 << 8));
        all.reset(ResetScope::Everything);
        assert_eq!(all.word(|r| r.added), fresh.word(|r| r.added));
    }

    /// **A `screen_reader_mode` the app guessed at is thrown away once.**
    ///
    /// The detection was wrong and the wrong answer was SAVED, so fixing the
    /// probe fixes nothing for a file that already says yes. The visible
    /// symptom was Tab walking a hidden accessibility overlay instead of
    /// switching views.
    #[test]
    fn a_guessed_reader_mode_is_cleared_once_and_then_left_alone() {
        let mut s = Settings::default();
        s.screen_reader_mode = true;
        assert!(s.clear_guessed_reader_mode(false), "the one-shot did not run");
        assert!(!s.screen_reader_mode, "the guess survived");
        assert!(s.reader_mode_v20);

        // **And then never again.** Somebody who turns it on from the menu
        // afterwards keeps it — that is a choice, not a guess.
        s.screen_reader_mode = true;
        assert!(!s.clear_guessed_reader_mode(false), "the one-shot ran twice");
        assert!(s.screen_reader_mode, "a real choice was thrown away");
    }

    /// **A file saying `true` while a reader is provably attached is a
    /// setting, not a guess.** The one-shot exists to throw away a value the
    /// old probe invented; a VoiceOver user who turned reader mode on by
    /// hand before v20 wrote the same bit for the opposite reason, and the
    /// only fact that tells the two apart is whether a reader is running at
    /// the moment of the wipe. It is asked, and the setting is kept.
    #[test]
    fn a_reader_mode_saved_while_a_reader_is_attached_survives_the_one_shot() {
        let mut s = Settings::default();
        s.screen_reader_mode = true;
        assert!(s.clear_guessed_reader_mode(true), "the one-shot did not run");
        assert!(s.screen_reader_mode, "a reader user's own setting was wiped");
        assert!(s.reader_mode_v20, "the marker did not land");
        // The marker sticks whatever the answer was: a later launch with the
        // reader off must not get a second chance at the wipe.
        assert!(!s.clear_guessed_reader_mode(false), "the one-shot ran twice");
        assert!(s.screen_reader_mode, "the kept setting was lost on a re-ask");
    }

    /// **An install with work in the old place keeps it.**
    ///
    /// Changing a default silently relocates everybody who never chose. The
    /// migration pins them instead, once.
    ///
    /// Through the rule itself (`pin_legacy_media_root_at`) on a temp take
    /// folder: the public road is inert in an internal build (see
    /// `an_internal_build_pins_nothing_and_keeps_its_own_media`), and the
    /// real `Movies/Tangent` is no test's to read. The temp folder holding a
    /// take also exercises the pin itself, which the real road could only do
    /// on a machine that happened to have old work.
    #[test]
    fn an_existing_install_is_pinned_to_where_its_takes_already_are() {
        let old = std::env::temp_dir().join(format!(
            "tangent-legacy-takes-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&old);
        std::fs::create_dir_all(old.join("Projects")).expect("old takes");
        std::fs::write(old.join("take.mp4"), b"x").expect("a take");
        let mut s = Settings::default();
        assert!(!s.media_root_v20);
        // Runs once and says so.
        assert!(s.pin_legacy_media_root_at(&old));
        assert!(s.media_root_v20);
        assert_eq!(s.record_dir.as_deref(), Some(old.to_string_lossy().as_ref()));
        assert_eq!(
            s.project_dir.as_deref(),
            Some(old.join("Projects").to_string_lossy().as_ref()),
            "the nested projects were not pinned with the takes"
        );
        assert!(!s.pin_legacy_media_root_at(&old), "the migration ran twice");
        // A file that has already been through it is left alone, whatever
        // is on disk: re-pinning would undo a folder the user had since
        // moved.
        let mut chosen = Settings::default();
        chosen.media_root_v20 = true;
        chosen.record_dir = Some("/tmp/mine".to_owned());
        assert!(!chosen.pin_legacy_media_root_at(&old));
        assert_eq!(chosen.record_dir.as_deref(), Some("/tmp/mine"));
        // An empty old folder pins nothing and still marks the one-shot.
        let mut fresh = Settings::default();
        let empty = old.join("Projects");
        assert!(fresh.pin_legacy_media_root_at(&empty));
        assert!(fresh.media_root_v20 && fresh.record_dir.is_none());
        let _ = std::fs::remove_dir_all(&old);
    }

    /// **With no override the media root is `Documents/Tangent Media`**,
    /// the release's, in every build: the unlimited-tracks branch's staging
    /// twin (`Tangent Media Staging`) went with its last wave. Through the
    /// chooser, which names a path and touches nothing; the legacy pin's
    /// rule is pinned above on a temp folder, never on the real
    /// `Movies/Tangent`.
    #[test]
    fn the_media_root_is_documents_tangent_media() {
        let root = Settings::default_media_root();
        assert!(root.ends_with("Tangent Media"), "{}", root.display());
        assert!(!root.to_string_lossy().contains("Staging"), "{}", root.display());
    }

    /// **The media root and the old take folder are built on the one road
    /// to a person's home**, and in this crate's test build that road ends in
    /// a scratch folder: `tangent-core`'s `test-home`, which this crate's
    /// `[dev-dependencies]` turn on, because `cfg(test)` here does not reach
    /// the tangent-core these tests link. So the choosers' own answers (the
    /// ones every other crate's tests and every shipped build get, with no
    /// per-thread test folder in front of them) are in it too. The paths are
    /// only named, nothing is created. Revert checks: either chooser back on
    /// `dirs`, or the dev-dependency without the feature (seen alone through
    /// `cargo test -p tangent-ui`, since a workspace run unifies the binary's
    /// line in), fails it.
    #[test]
    fn the_media_choosers_build_on_the_one_road_to_a_home() {
        assert!(tangent_core::config::TEST_HOME, "this crate's tests link a tangent-core without test-home");
        let home = tangent_core::config::home().expect("a test build always has a home");
        assert!(
            home.starts_with(std::env::temp_dir()),
            "this crate's tests resolve a real home: {}",
            home.display()
        );
        let media = Settings::default_media_root();
        assert_eq!(media, home.join("Documents").join("Tangent Media"));
        let takes = Settings::default_legacy_record_root();
        assert_eq!(takes, home.join("Movies").join("Tangent"));
    }

    /// A first launch shows the whole app; a corrupt file does not get
    /// rearranged behind the user's back. Both matter, and they are one line
    /// apart in `load()`.
    /// **A default that has never reached anybody is not a default.**
    ///
    /// The file is written whole, so the first save any user makes pins the
    /// day's default for every key they never touched. Three shipped changes
    /// fell into that hole — two corrections to the recorder's brown and the
    /// one that made the app rather than the camera the subject of a recording,
    /// which the owner asked for four times and never once received. A file
    /// written before the stamp gets those defaults; a stamped file is left
    /// alone for ever after.
    #[test]
    fn the_reastream_send_settings_survive_a_save_and_load() {
        let mut s = Settings::default();
        // The defaults: off, the standard identifier, localhost, the ReaStream
        // port. An OBS-on-this-machine setup needs no edit but the enable.
        assert!(!s.reastream_enabled);
        assert_eq!(s.reastream_identifier, "default");
        assert_eq!(s.reastream_host, "127.0.0.1");
        assert_eq!(s.reastream_port, 58710);

        s.reastream_enabled = true;
        s.reastream_identifier = "stage-left".to_owned();
        s.reastream_host = "192.168.0.42".to_owned();
        s.reastream_port = 60000;
        let back = Settings::from_json(&s.to_json());
        assert!(back.reastream_enabled);
        assert_eq!(back.reastream_identifier, "stage-left");
        assert_eq!(back.reastream_host, "192.168.0.42");
        assert_eq!(back.reastream_port, 60000);

        // A file that predates the feature comes up not streaming, not on.
        assert!(!Settings::from_json("{}").reastream_enabled);
    }

    #[test]
    fn the_device_send_settings_survive_a_save_and_load() {
        let mut s = Settings::default();
        assert!(!s.device_send_enabled);
        assert!(s.device_send_name.is_empty());
        // Unused, it is not in the file at all: an untouched settings file
        // keeps its exact bytes.
        let map = s.to_map();
        assert!(!map.contains_key("device_send_enabled"));
        assert!(!map.contains_key("device_send_name"));

        s.device_send_enabled = true;
        s.device_send_name = "CABLE Input (VB-Audio Virtual Cable)".to_owned();
        let back = Settings::from_json(&s.to_json());
        assert!(back.device_send_enabled);
        assert_eq!(back.device_send_name, "CABLE Input (VB-Audio Virtual Cable)");
        assert_eq!(back, as_format2_says(s));

        // A file from before the feature: not sending, nothing chosen, and
        // everything else it says still read.
        let old = Settings::from_json(r#"{"reastream_enabled": true}"#);
        assert!(old.reastream_enabled);
        assert!(!old.device_send_enabled);
        assert!(old.device_send_name.is_empty());
        assert!(!Settings::from_json("{}").device_send_enabled);
        // A wrong-typed key falls back for that key alone.
        let odd = Settings::from_json(r#"{"device_send_enabled": "yes", "device_send_name": 7}"#);
        assert!(!odd.device_send_enabled);
        assert!(odd.device_send_name.is_empty());
    }

    /// **Tape start and stop is written only once it is moved, and LAST**:
    /// after every key an earlier build wrote, ahead only of a newer build's
    /// strangers, in both shapes of the file.
    ///
    /// The additive-key law, whole. A machine that never touched the switch
    /// keeps its byte-for-byte file, and one that did gains one line at the
    /// end instead of a diff down the middle. It reads back as it was; a file
    /// from before it reads as off at the shipped times; a member of the
    /// wrong type falls back alone, the others standing. And it is the
    /// DESK's: a reset of the desk puts it back, a reset of anything else
    /// leaves it.
    ///
    /// Revert-checks, all performed: write the key before `device_send_name`
    /// and it is not the last key; drop the reader and it comes back off;
    /// drop it from `take_desk` and the desk reset leaves it on (and
    /// `the_scopes_together_are_everything` names a field no scope resets).
    #[test]
    fn tape_start_and_stop_is_written_only_when_moved_and_last() {
        use crate::motor::StartStop;
        let mut s = Settings::default();
        assert_eq!(s.start_stop, StartStop::default(), "it does not ship at the shipped setting");
        for format in [crate::desk_format::Format::Legacy, crate::desk_format::Format::V2] {
            assert!(!s.to_map_as(format).contains_key("start_stop"), "an untouched desk wrote the key");
        }

        // Moved, it is written after the late key it joined behind.
        s.start_stop = StartStop::new(true, 1.5, 3.0);
        s.device_send_enabled = true;
        s.device_send_name = "a cable".to_owned();
        for format in [crate::desk_format::Format::Legacy, crate::desk_format::Format::V2] {
            let map = s.to_map_as(format);
            let keys: Vec<&str> = map.keys().map(String::as_str).collect();
            assert_eq!(keys.last(), Some(&"start_stop"), "{format:?}: not the last key");
            assert_eq!(&keys[keys.len() - 3..], ["device_send_enabled", "device_send_name", "start_stop"]);
            assert_eq!(map["start_stop"], serde_json::json!({"on": true, "start_s": 1.5, "stop_s": 3.0}));
            assert_eq!(Settings::from_map(map).start_stop, s.start_stop, "{format:?}: it did not read back");
        }
        // Ahead only of a newer build's keys, which keep the file's end.
        s.extra.insert("from_a_newer_build".into(), Value::from(1));
        let map = s.to_map();
        let keys: Vec<&str> = map.keys().map(String::as_str).collect();
        assert_eq!(&keys[keys.len() - 2..], ["start_stop", "from_a_newer_build"]);
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.start_stop, s.start_stop);
        assert!(!back.extra.contains_key("start_stop"), "the key was carried as a stranger's");

        // A file from before it: off, at the shipped times.
        assert_eq!(Settings::from_json("{}").start_stop, StartStop::default());
        assert_eq!(Settings::from_json(r#"{"reastream_enabled": true}"#).start_stop, StartStop::default());
        // A member of the wrong type falls back for that member alone.
        let odd = Settings::from_json(r#"{"start_stop": {"on": true, "start_s": "slow", "stop_s": 2.5}}"#);
        assert_eq!(odd.start_stop, StartStop::new(true, crate::motor::START_DEFAULT_S, 2.5));

        // The desk's: the desk reset puts it back, the others leave it.
        for scope in [ResetScope::Colours, ResetScope::Layout, ResetScope::Playing, ResetScope::Devices] {
            let mut moved = Settings::default();
            moved.start_stop = StartStop::new(true, 1.5, 3.0);
            moved.reset(scope);
            assert_eq!(moved.start_stop, StartStop::new(true, 1.5, 3.0), "{scope:?} reset it");
        }
        let mut moved = Settings::default();
        moved.start_stop = StartStop::new(true, 1.5, 3.0);
        moved.reset(ResetScope::Desk);
        assert_eq!(moved.start_stop, StartStop::default(), "the desk reset left it");
    }

    #[test]
    fn an_unstamped_file_gets_the_defaults_it_never_had_a_chance_to_see() {
        let now = Settings::default();
        for fossil in V0_RECORDER_BG {
            let json = format!("{{\"recorder_bg_color\": \"{fossil}\"}}");
            assert_eq!(
                Settings::from_json(&json).recorder_bg_color,
                now.recorder_bg_color,
                "{fossil} is a superseded default and should have moved"
            );
        }
        // The one the owner has been recording with since 3.10.0 said it had
        // changed: camera on top, the app in a band underneath.
        let json = r#"{"record_export": {"layout": "camera_above"}}"#;
        assert_eq!(
            Settings::from_json(json).record_export.composite.layout,
            crate::recorder::Layout::default(),
            "the pre-3.10 export layout survived the migration"
        );

        // And the theory band now answers the piano, which is the whole thing
        // it claims to do. A pre-v2 file cannot distinguish "off because that
        // was the default" from "off because I turned it off" — they are the
        // same bool — so every pre-v2 file gets it, once.
        assert!(
            Settings::from_json(r#"{"theory_follow_midi": false}"#).theory_follow_midi,
            "a pre-v2 file did not get the new theory default"
        );

        // A colour nobody ever shipped is somebody's own, and survives.
        let mine = "#1b3a62";
        assert!(!V0_RECORDER_BG.contains(&mine), "pick an unshipped colour");
        let json = format!("{{\"recorder_bg_color\": \"{mine}\"}}");
        assert_eq!(
            Settings::from_json(&json).recorder_bg_color.to_hex(),
            mine,
            "a chosen colour was overwritten by the migration"
        );
        // And the current defaults are not themselves fossils, or the next
        // change would migrate to itself and silently do nothing.
        assert!(!V0_RECORDER_BG.contains(&now.recorder_bg_color.to_hex().as_str()));
        assert_ne!(now.record_export.composite.layout, crate::recorder::Layout::CameraAbove);
    }

    /// **A migration must not overturn a choice somebody made.**
    ///
    /// Three ways it did, all found by an audit rather than by use:
    /// a collapsed theory band came back with everything in it, because "no
    /// diagrams" was read as "never chose"; a sheet music band hidden in 4.0.0
    /// came back, because the key that recorded it was read by nothing; and a
    /// band with one diagram in it kept the diagram but gained the staff
    /// whether or not it was wanted.
    /// **A file from before 4.12 gets video, once.**
    ///
    /// The tester who found this recorded a whole session, had no webcam, and
    /// got a `.wav` and a `.mid` and nothing else — because video was off by
    /// default and the only thing that had ever turned it on was choosing a
    /// camera. New installs get it from the default; existing files need the
    /// migration, and only the one time.
     /// **A name the user gave a channel outlives the app's own.**
    #[test]
    fn a_renamed_channel_and_a_renamed_interface_survive_a_save() {
        let mut s = Settings::default();
        s.set_strip_name(StripRef::Row(0), "Rhodes".to_owned());
        s.set_strip_name(StripRef::Master, "OUT".to_owned());
        s.input_alias = "x".to_owned();
        s.input_alias_for = Some("Scarlett 18i20 USB".to_owned());
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.rows[0].name, "Rhodes");
        assert_eq!(back.strip_name(StripRef::Master), "OUT");
        assert_eq!(back.input_alias, "x", "the interface's short name was lost");
        assert_eq!(
            back.input_alias_for.as_deref(),
            Some("Scarlett 18i20 USB"),
            "the interface the short name was given to was lost"
        );
        // A file that has never named anything comes back with nothing to
        // say, rather than with a row of empty strings pretending to be names.
        let fresh = Settings::from_json("{}");
        assert!(fresh.rows.iter().all(|r| r.name.is_empty()));
        assert!(fresh.input_alias.is_empty());
        assert_eq!(fresh.input_alias_for, None);
    }

    /// **The desk grew four input columns where there had been one.**
    ///
    /// Every array indexed by a channel moved with it. Without the shift a
    /// violet backing track comes back on input 2 and a muted click mutes an
    /// input nobody has filled — on a file the user was happily using a minute
    /// earlier.
    #[test]
    fn a_desk_saved_before_the_input_strips_still_lines_up() {
        use crate::recorder::{Strip, SLOTS};
        // The old layout: five slots, ONE input, track, click, bus, master.
        // Violet on the backing track, the click muted, half a send on the bus.
        let old_track = SLOTS + 1;
        let old_click = SLOTS + 2;
        let mut colors = vec![0i64; SLOTS + 5];
        colors[SLOTS] = 4; // the one input: teal, in the old numbering
        colors[old_track] = 6; // violet
        colors[SLOTS + 4] = 1; // the master: red
        let mut sends = vec![0.0f64; SLOTS + 4];
        sends[SLOTS + 3] = 0.5; // the bus
        let json = format!(
            r#"{{"strip_colors": {colors:?}, "strip_sends": {sends:?},
                 "strip_muted": {}, "strip_soloed": 0}}"#,
            1u32 << old_click
        );
        let s = Settings::from_json(&json);

        // The backing track's violet is DROPPED with its strip — v13 retired
        // BACKING — and must not land on anybody else's column.
        assert!(
            !s.rows
                .iter()
                .any(|r| r.color as usize == crate::mixer_panel::PALETTE_V1_TO_V2[6]),
            "the retired backing track's colour leaked onto another strip"
        );
        // The one input there was is OCCUPIED by definition, so the v12
        // occupancy pass gives it the first channel.
        assert_eq!(
            s.rows[0].color as usize,
            crate::mixer_panel::PALETTE_V1_TO_V2[4],
            "the one input there was is not the first channel"
        );
        assert_eq!(
            s.rows[0].kind_byte(),
            2,
            "the input's channel does not know it is audio"
        );
        // The master lands in the LAST slot — which is what this is really
        // checking. Its colour comes back auto rather than the old red: it
        // was holding that red because it SHIPPED holding it, never because
        // anybody chose it, so it rejoins the palette on load.
        assert_eq!(
            s.strip_paint(StripRef::Master), 0,
            "the master did not rejoin the palette"
        );
        assert!(
            (s.strip_send(StripRef::Fx) - 0.5).abs() < 1.0e-9,
            "the bus's send moved to {}",
            Strip::Fx.index()
        );
        assert_eq!(on(&s, StripSwitch::Mute), vec![StripRef::Click],
            "the muted click now mutes something else"
        );
        // The channels the empty old slots became come up unmuted and
        // uncoloured, because nobody ever said anything about them.
        for ch in 2..crate::desk_lift::V32_CHANNELS {
            assert_eq!(s.rows[ch].color, 0, "channel {ch}");
            assert_eq!(s.word(|r| r.mute) & (1 << Strip::Channel(ch).index()), 0);
        }
        // And a desk with no instrument anywhere gets the DX7 seeded into its
        // first unused channel, so the upgrade does not go silent.
        assert_eq!(s.rows[1].kind_byte(), 1, "no channel took the built-in");
        assert_eq!(
            s.legacy_inserts()[Strip::Channel(1).index() * crate::recorder::INSERTS].as_str(),
            crate::dialogs::BUILTIN_PATH,
            "the seeded channel has no instrument in bay 1"
        );
    }

    /// **A v12 desk comes back aligned after BACKING retires.**
    ///
    /// This is the file every real user has: eight channels, the track at
    /// row 8, the click at 9, the bus at 10, the master at 11. v13 removes
    /// row 8 and everything above steps down — colours, names, sends, bays,
    /// and the mute/solo BITS, which are the ones that go quietly wrong.
    #[test]
    fn a_v12_desk_survives_the_backing_strips_retirement() {
        use crate::recorder::Strip;
        let mut colors = vec![0i64; 12];
        colors[3] = 14; // a painted channel
        colors[8] = 23; // BACKING's violet, retired with it
        colors[9] = 8; // the click's amber
        colors[11] = 5; // the master's red
        let mut sends = vec![0.0f64; 11];
        sends[0] = 1.0;
        sends[8] = 0.3; // BACKING's send, dropped
        let mut inserts = vec![String::new(); 36];
        inserts[0] = "@tangent-dx7".to_owned();
        inserts[8 * 3] = "/x/Pro-G.vst3".to_owned(); // BACKING's gate, dropped
        inserts[9 * 3] = "/x/Click-EQ.vst3".to_owned(); // the click's, to row 8
        inserts[11 * 3] = "/x/Pro-L 2.vst3".to_owned(); // the master's, to row 10
        let mut names = vec![String::new(); 12];
        names[9] = "TICK".to_owned();
        names[11] = "OUT".to_owned();
        let json = format!(
            r#"{{"settings_version": 12, "strip_colors_v2": {colors:?},
                 "strip_sends": {sends:?}, "strip_inserts": {inserts:?},
                 "strip_names": {names:?},
                 "strip_muted": {}, "strip_soloed": {}}}"#,
            1u32 << 9,
            1u32 << 3
        );
        let s = Settings::from_json(&json);
        assert_eq!(s.rows[3].color, 14, "a channel's paint moved");
        // Both of these SHIPPED painted, so both rejoin the palette — see
        // the click/master normalisation in `adopt_desk`. The channel check
        // above is what holds the retirement shuffle honest.
        assert_eq!(
            s.strip_paint(StripRef::Click),
            0,
            "the click did not rejoin the palette"
        );
        assert_eq!(
            s.strip_paint(StripRef::Master),
            0,
            "the master did not rejoin the palette"
        );
        assert!(!s.rows.iter().any(|r| r.color == 23), "BACKING's violet leaked");
        assert!((s.strip_send(StripRef::Row(0)) - 1.0).abs() < 1e-9);
        assert!(
            !(0..s.rows.len()).any(|n| (s.strip_send(StripRef::Row(n)) - 0.3).abs() < 1e-9),
            "BACKING's send leaked"
        );
        assert_eq!(s.strip_name(StripRef::Click), "TICK");
        assert_eq!(s.strip_name(StripRef::Master), "OUT");
        assert_eq!(on(&s, StripSwitch::Mute), vec![StripRef::Click],
            "the muted click drifted"
        );
        assert_eq!(s.word(|r| r.solo), 1 << 3, "a solo below the track moved");
        let dense = s.legacy_inserts();
        let bay = |strip: usize| dense[strip * crate::recorder::INSERTS].as_str();
        assert_eq!(bay(0), crate::dialogs::BUILTIN_PATH);
        assert_eq!(bay(Strip::Click.index()), "/x/Click-EQ.vst3");
        assert_eq!(bay(crate::desk_legacy::V32_STRIPS), "/x/Pro-L 2.vst3");
        assert!(
            !s.legacy_inserts().iter().any(|p| p == "/x/Pro-G.vst3"),
            "BACKING's gate leaked into another bay"
        );
        // The one-launch flag that asks the host to shuffle the insert-state
        // sidecar files — and only a crossing raises it.
        assert!(s.desk_state_shift_v13, "the host was not told to shuffle");
        let v13 = Settings::from_json(r#"{"settings_version": 13}"#);
        assert!(!v13.desk_state_shift_v13);
    }

    /// **An eight-channel v18 desk grows to sixteen with everything intact.**
    ///
    /// The widening inserts eight channels at index 8, so the drum bus, the
    /// click, the fx return, the master and every pad-insert seat step up by
    /// eight. A file the owner was using at eight channels a minute earlier
    /// must come back with its master still the master, its click's FX still
    /// on the click, and a pad's insert still on that pad — not scattered
    /// onto the new empty channels.
    #[test]
    fn an_eight_channel_desk_grows_to_sixteen() {
        use crate::recorder::{Strip, INSERTS};
        use crate::desk_legacy::pad_insert_index;
        use crate::desk_legacy::{V32_CHANNELS as CHANNELS, V32_STRIPS as STRIPS};
        assert!(CHANNELS >= 16, "this test is about the 8 -> 16 widening");
        // v18 8-channel shape: STRIPS = 11 (0..7 channels, 8 drums, 9 click,
        // 10 fx), master at 11. Pad insert base 12.
        let mut colors = vec![0i64; 12];
        colors[2] = 14; // a painted channel, stays put
        colors[8] = 9; // the drum bus
        colors[9] = 8; // the click's amber
        colors[10] = 3; // the fx return
        colors[11] = 5; // the master's red
        let mut sends = vec![0.0f64; 11];
        sends[2] = 0.4;
        sends[10] = 0.9; // the fx return's own send
        let mut names = vec![String::new(); 12];
        names[8] = "DRUMS".to_owned();
        names[11] = "OUT".to_owned();
        // 128-pad insert space at base 12; put an effect on pad 40's bay 0.
        let old_pad_base = 12;
        let mut inserts = vec![String::new(); (old_pad_base + 128) * 3];
        inserts[0] = "@tangent-dx7".to_owned();
        inserts[8 * 3] = "/x/Bus-Comp.vst3".to_owned(); // the drum bus's FX
        inserts[11 * 3] = "/x/Pro-L 2.vst3".to_owned(); // the master's
        inserts[(old_pad_base + 40) * 3] = "/x/Pad-Verb.vst3".to_owned(); // pad 40
        let json = format!(
            r#"{{"settings_version": 18, "strip_colors_v2": {colors:?},
                 "strip_sends": {sends:?}, "strip_inserts": {inserts:?},
                 "strip_names": {names:?},
                 "strip_muted": {}, "strip_soloed": {}}}"#,
            1u32 << 9, // the click muted
            1u32 << 2  // channel 2 soloed
        );
        let s = Settings::from_json(&json);

        // Channel 2 (below the insert point) is untouched.
        assert_eq!(s.rows[2].color, 14, "a kept channel's paint moved");
        assert_eq!(s.word(|r| r.solo), 1 << 2, "a solo below the widening moved");
        // The specials rode up to the 16-channel positions.
        assert_eq!(s.strip_paint(StripRef::Drums), 9, "the drum bus");
        assert_eq!(s.strip_paint(StripRef::Fx), 3, "the fx return");
        // The click and the master ride up to their new positions like every
        // other strip, then rejoin the palette because the colours they were
        // carrying were defaults rather than choices.
        assert_eq!(s.strip_paint(StripRef::Click), 0, "the click");
        assert_eq!(s.strip_paint(StripRef::Master), 0, "the master");
        assert_eq!(on(&s, StripSwitch::Mute), vec![StripRef::Click], "the muted click drifted");
        assert!((s.strip_send(StripRef::Fx) - 0.9).abs() < 1e-9, "the fx send");
        assert_eq!(s.strip_name(StripRef::Drums), "DRUMS");
        assert_eq!(s.strip_name(StripRef::Master), "OUT");
        // The new channels 8..15 are empty ground.
        for ch in 8..CHANNELS {
            assert_eq!(s.rows[ch].color, 0, "new channel {ch} came up painted");
        }
        // The bays followed their strips, pad 40 included.
        let dense = s.legacy_inserts();
        let bay = |strip: usize| dense[strip * INSERTS].as_str();
        assert_eq!(bay(Strip::Drums.index()), "/x/Bus-Comp.vst3");
        assert_eq!(bay(STRIPS), "/x/Pro-L 2.vst3");
        assert_eq!(bay(pad_insert_index(40)), "/x/Pad-Verb.vst3", "pad 40's FX moved");
        // And the host is asked to shuffle the sidecars, once.
        assert!(s.desk_state_shift_v19, "the host was not told to shuffle v19");
        let v19 = Settings::from_json(r#"{"settings_version": 19}"#);
        assert!(!v19.desk_state_shift_v19, "a v19 file must not re-trigger the shift");
    }

    /// **A sixteen-channel desk file grows to twenty-four whole.** The
    /// 4.82-through-5.0 era: nineteen sends, buses at 16..18, master at 19,
    /// pad block base 20. Its master must still be the master and a pad's
    /// insert still that pad's after the widening - the same promise the
    /// eight-to-sixteen test above extracts from its own era.
    #[test]
    fn a_sixteen_channel_desk_grows_to_twenty_four() {
        use crate::recorder::{Strip, INSERTS};
        use crate::desk_legacy::pad_insert_index;
        use crate::desk_legacy::{V32_CHANNELS as CHANNELS, V32_STRIPS as STRIPS};
        assert!(CHANNELS >= 24, "this test is about the 16 -> 24 widening");
        // 16-era shape: STRIPS = 19 (0..15 channels, 16 drums, 17 click,
        // 18 fx), master at 19, pad-insert base 20.
        let mut colors = vec![0i64; 20];
        colors[5] = 14; // a painted channel, stays put
        colors[16] = 9; // the drum bus
        colors[18] = 3; // the fx return
        let mut sends = vec![0.0f64; 19];
        sends[5] = 0.4;
        sends[18] = 0.9;
        let mut names = vec![String::new(); 20];
        names[16] = "DRUMS".to_owned();
        names[19] = "OUT".to_owned();
        let old_pad_base = 20;
        let mut inserts = vec![String::new(); (old_pad_base + 128 + 1 + 15 * 128) * 3];
        inserts[0] = "@tangent-dx7".to_owned();
        inserts[16 * 3] = "/x/Bus-Comp.vst3".to_owned();
        inserts[19 * 3] = "/x/Pro-L 2.vst3".to_owned();
        inserts[(old_pad_base + 40) * 3] = "/x/Pad-Verb.vst3".to_owned();
        let json = format!(
            r#"{{"settings_version": 19, "strip_colors_v2": {colors:?},
                 "strip_sends": {sends:?}, "strip_inserts": {inserts:?},
                 "strip_names": {names:?},
                 "strip_muted": {}, "strip_soloed": {}}}"#,
            1u32 << 17, // the click muted
            1u32 << 5   // channel 5 soloed
        );
        let s = Settings::from_json(&json);

        assert_eq!(s.rows[5].color, 14, "a kept channel's paint moved");
        assert_eq!(s.word(|r| r.solo), 1 << 5, "a solo below the widening moved");
        assert_eq!(s.strip_paint(StripRef::Drums), 9, "the drum bus");
        assert_eq!(s.strip_paint(StripRef::Fx), 3, "the fx return");
        assert_eq!(on(&s, StripSwitch::Mute), vec![StripRef::Click], "the muted click drifted");
        assert!((s.strip_send(StripRef::Fx) - 0.9).abs() < 1e-9, "the fx send");
        assert_eq!(s.strip_name(StripRef::Drums), "DRUMS");
        assert_eq!(s.strip_name(StripRef::Master), "OUT");
        for ch in 16..CHANNELS {
            assert_eq!(s.rows[ch].color, 0, "new channel {ch} came up painted");
        }
        let dense = s.legacy_inserts();
        let bay = |strip: usize| dense[strip * INSERTS].as_str();
        assert_eq!(bay(Strip::Drums.index()), "/x/Bus-Comp.vst3");
        assert_eq!(bay(STRIPS), "/x/Pro-L 2.vst3");
        assert_eq!(bay(pad_insert_index(40)), "/x/Pad-Verb.vst3", "pad 40's FX moved");
        assert!(s.desk_state_shift_v20, "the host was not told to shuffle v20");
        assert!(!s.desk_state_shift_v19, "the sixteen-era file tripped the v19 shift");
        let v20 = Settings::from_json(r#"{"settings_version": 20}"#);
        assert!(!v20.desk_state_shift_v20, "a v20 file must not re-trigger the shift");
    }

    /// **A default is not a choice, but a choice is.**
    ///
    /// The click and the master shipped hand-painted — amber and red — and
    /// `strip_color` cannot tell a shipped colour from a chosen one, so those
    /// two strips sat out every palette and every theme while the sixteen
    /// channels moved around them. They are released on load. What must NOT
    /// happen is releasing a colour somebody really did pick, so the release
    /// is keyed to the exact legacy value and nothing else.
    #[test]
    fn the_click_and_master_rejoin_the_palette_unless_they_were_really_painted() {
        use crate::mixer_panel::{LEGACY_CLICK_COLOR, LEGACY_MASTER_COLOR};
        use crate::recorder::Strip;
        use crate::desk_legacy::V32_STRIPS as STRIPS;

        let mut colors = vec![0i64; STRIPS + 1];
        colors[Strip::Click.index()] = LEGACY_CLICK_COLOR;
        colors[STRIPS] = LEGACY_MASTER_COLOR;
        let shipped = Settings::from_json(&format!(
            r#"{{"settings_version": 19, "strip_colors_v2": {colors:?}}}"#
        ));
        assert_eq!(shipped.strip_paint(StripRef::Click), 0, "the click held on");
        assert_eq!(shipped.strip_paint(StripRef::Master), 0, "the master held on");

        // A desk where somebody went and painted them something else keeps
        // exactly what they painted.
        let mut colors = vec![0i64; STRIPS + 1];
        colors[Strip::Click.index()] = 17; // a teal click, chosen
        colors[STRIPS] = 23; // a violet master, chosen
        let painted = Settings::from_json(&format!(
            r#"{{"settings_version": 19, "strip_colors_v2": {colors:?}}}"#
        ));
        assert_eq!(
            painted.strip_paint(StripRef::Click),
            17,
            "a click somebody painted teal was taken away from them"
        );
        assert_eq!(
            painted.strip_paint(StripRef::Master),
            23,
            "a master somebody painted violet was taken away from them"
        );
    }

    /// **A palette is a set of indices somebody has already saved.**
    ///
    /// Growing the table from eight colours to twenty-seven renumbered every
    /// one of them. Without the map, a desk with a teal microphone and a
    /// violet backing track comes back dark red and brown — colours the user
    /// never chose, on a build where the old ones were on screen a minute
    /// earlier.
    #[test]
    fn the_old_palette_numbers_still_mean_their_own_colours() {
        use crate::mixer_panel::{PALETTE_V1_TO_V2, STRIP_COLORS};
        use crate::recorder::Strip;
        // The old defaults: 4 was teal and 6 was violet.
        let old = Settings::from_json(r#"{"strip_colors": [0, 0, 0, 0, 0, 4, 6, 0, 0, 1]}"#);
        let teal = old.rows[0].color as usize;
        assert_eq!(teal, PALETTE_V1_TO_V2[4], "the microphone changed colour");
        // And it is still a teal, not merely a different number. (The violet
        // at old index 6 was the BACKING track's, whose strip v13 retired —
        // its colour goes with it.)
        let (r, g, b) = STRIP_COLORS[teal];
        assert!(b > r && g > r, "index {teal} is not a teal: {r:02X}{g:02X}{b:02X}");
        // The MASTER is the one exception to "a saved index keeps its
        // colour", and deliberately: old index 1 was the master's own
        // shipped default, so every desk ever saved carries it whether or not
        // anybody chose it. It comes back auto and the palette dresses it —
        // still a red, which is the part that actually mattered.
        assert_eq!(
            old.strip_paint(StripRef::Master), 0,
            "the master did not rejoin the palette"
        );
        let (r, g, b) = STRIP_COLORS[crate::mixer_panel::MASTER_COLOR];
        assert!(r > g && r > b, "the master is not a red: {r:02X}{g:02X}{b:02X}");

        // A file already written by this build is taken at face value.
        let new = Settings::from_json(r#"{"strip_colors_v2": [0, 0, 0, 0, 0, 26, 0, 0, 0, 5]}"#);
        assert_eq!(new.rows[0].color, 26);

        // And what is written back reads back as ITSELF, or the next launch
        // would migrate the already-migrated numbers a second time: a format-2
        // desk says each row's colour outright, and the legacy writer says the
        // new key.
        let text = new.to_json();
        assert_eq!(
            Settings::from_json(&text).rows[Strip::Channel(0).index()].color,
            26,
            "a saved colour was remapped again on the way back in"
        );
        assert!(
            !text.contains(r#""strip_colors":"#),
            "the old key is still written, so every launch would remap again"
        );
        let legacy = serde_json::to_string(&Value::Object(new.to_map_as(crate::desk_format::Format::Legacy)))
            .expect("json");
        assert!(legacy.contains("strip_colors_v2"), "the legacy writer does not write the new key");
        assert!(!legacy.contains(r#""strip_colors":"#), "the legacy writer still writes the old key");
        // Every index the map produces has to exist in the table it indexes.
        for (i, to) in PALETTE_V1_TO_V2.iter().enumerate() {
            assert!(*to < STRIP_COLORS.len(), "old colour {i} maps off the end");
        }
    }

   #[test]
    fn an_older_file_is_moved_onto_video() {
        use crate::recorder::VideoMode;
        let older = r#"{"settings_version": 7, "record_export": {"video": "none"}}"#;
        assert_eq!(
            Settings::from_json(older).record_export.video,
            VideoMode::Composite,
            "an older file was left with no video"
        );

        // A file already at this version is somebody who has seen the default
        // and turned it off. That choice is theirs and it stands.
        let current = format!(
            r#"{{"settings_version": {SETTINGS_VERSION}, "record_export": {{"video": "none"}}}}"#
        );
        assert_eq!(
            Settings::from_json(&current).record_export.video,
            VideoMode::None,
            "a deliberate choice was overwritten"
        );

        // And a fresh file has it without any migration at all.
        assert_eq!(Settings::default().record_export.video, VideoMode::Composite);
    }

    #[test]
    fn the_theory_migration_keeps_what_the_user_actually_chose() {
        use crate::theory_panel::{View, Views};
        // A stamped file with everything off is somebody who collapsed the
        // band. It stays collapsed.
        let json = r#"{"settings_version": 2, "theory_circle": false,
            "theory_tonnetz": false, "theory_triangles": false}"#;
        assert_eq!(
            Settings::from_json(json).theory_views(),
            Views::default(),
            "a deliberately empty band was filled back up"
        );
        // A file with NO stamp at all predates the version and predates the
        // band; that one becomes everything.
        let json = r#"{"theory_circle": false}"#;
        assert_eq!(Settings::from_json(json).theory_views(), Views::all());

        // One diagram is kept, and the sheet music joins it — it is new.
        let json = r#"{"settings_version": 2, "theory_tonnetz": true}"#;
        assert_eq!(
            Settings::from_json(json).theory_views(),
            Views::of(vec![View::Tonnetz, View::Staff])
        );
        // Unless 4.0.0 was told to hide it, in which case it stays hidden.
        let json = r#"{"settings_version": 3, "theory_tonnetz": true, "show_staff": false}"#;
        assert_eq!(
            Settings::from_json(json).theory_views(),
            Views::of(vec![View::Tonnetz]),
            "a sheet music band the user hid was turned back on"
        );

        // And an explicit order is never migrated at all, whatever the stamp
        // says: the file already speaks the current language.
        let json = r#"{"theory_order": "staff+circle", "theory_circle": false}"#;
        assert_eq!(
            Settings::from_json(json).theory_views(),
            Views::of(vec![View::Staff, View::Circle])
        );
    }

    /// Unknown keys keep the order the FILE had them in.
    ///
    /// With `preserve_order`, `Map::remove` is `swap_remove` — it fills the
    /// hole with the last entry — so the known-key removals in `from_map` would
    /// shuffle a later build's keys every time this build opened the file.
    #[test]
    fn keys_this_build_does_not_know_keep_their_place() {
        let json = r#"{"aaa": 1, "dark_mode": true, "bbb": 2, "transpose": 0, "ccc": 3}"#;
        let back = Settings::from_json(json).to_json();
        let order: Vec<usize> = ["\"aaa\"", "\"bbb\"", "\"ccc\""]
            .iter()
            .map(|k| back.find(k).unwrap_or(usize::MAX))
            .collect();
        assert!(
            order[0] < order[1] && order[1] < order[2],
            "unknown keys were shuffled: {back}"
        );
    }

    /// **It runs ONCE.** Somebody who really does want the camera above the
    /// keyboard, or the old walnut, chooses it again and keeps it — because the
    /// file they save is stamped, and a stamped file is not migrated. Without
    /// this the migration is not a migration, it is a setting the user is not
    /// allowed to have.
    #[test]
    fn a_stamped_file_keeps_a_choice_that_matches_an_old_default() {
        let mut s = Settings::default();
        s.recorder_bg_color = Rgb::parse(V0_RECORDER_BG[0]).expect("hex");
        s.record_export.composite.layout = crate::recorder::Layout::CameraAbove;
        s.theory_follow_midi = false;

        let json = s.to_json();
        assert!(json.contains("settings_version"), "the save is not stamped");
        let back = Settings::from_json(&json);
        assert_eq!(
            back.recorder_bg_color.to_hex(),
            V0_RECORDER_BG[0],
            "a deliberate re-pick was migrated away again"
        );
        assert_eq!(
            back.record_export.composite.layout,
            crate::recorder::Layout::CameraAbove
        );
        assert!(
            !back.theory_follow_midi,
            "a band deliberately told to hold still was set moving again"
        );
        // And the stamp does not leak into `extra`, which would write it twice.
        assert_eq!(json.matches("settings_version").count(), 1, "{json}");
    }

    /// **The theory band's frames are on for everybody and off for whoever
    /// turned them off.** A file from before there were any has them, saying
    /// nothing about them writes nothing, and off survives the file and is
    /// undone by the reset its neighbours are undone by.
    ///
    /// Proof it bites: default it to false and the first line fails, leave the
    /// read out and "off" comes back on, leave it out of the reset and the last
    /// line fails.
    #[test]
    fn the_theory_frames_are_on_unless_somebody_turned_them_off() {
        assert!(Settings::default().theory_frames && Settings::first_launch().theory_frames);
        assert!(Settings::from_json(r#"{"theory_follow_midi": true}"#).theory_frames);
        assert!(!Settings::default().to_json().contains("theory_frames"), "the default writes itself down");

        let off = Settings { theory_frames: false, ..Settings::default() };
        let mut back = Settings::from_json(&off.to_json());
        assert!(!back.theory_frames, "the open view did not survive the file");
        assert!(!back.extra.contains_key("theory_frames"), "the key was read and not claimed");
        back.reset(ResetScope::Playing);
        assert!(back.theory_frames, "a reset left the frames off");
    }

    /// **The band's brightness is kept, held to what the menu offers, and says
    /// nothing until somebody moves it.** A number from outside comes in at the
    /// nearer end, and something that is not a number is the theme's own page.
    ///
    /// Proof it bites: leave the read out and 80 comes back as 100; take the
    /// clamp off and 5 is a page nothing can be read on.
    #[test]
    fn the_theory_bands_brightness_is_kept_and_held_in_range() {
        assert_eq!(Settings::default().theory_brightness, 100);
        assert!(!Settings::default().to_json().contains("theory_brightness"), "the default writes itself down");
        let dim = Settings { theory_brightness: 80, ..Settings::default() };
        let mut back = Settings::from_json(&dim.to_json());
        assert_eq!(back.theory_brightness, 80, "it did not survive the file");
        assert!(!back.extra.contains_key("theory_brightness"), "the key was read and not claimed");
        back.reset(ResetScope::Playing);
        assert_eq!(back.theory_brightness, 100, "a reset left the band dimmed");
        for (said, want) in [("5", 80), ("-3", 80), ("4000", 110), ("93", 93), ("\"dark\"", 100), ("null", 100)] {
            let s = Settings::from_json(&format!("{{\"theory_brightness\": {said}}}"));
            assert_eq!(s.theory_brightness, want, "{said}");
        }
    }

    /// **A theme is still the theme after a restart**, in every one of its
    /// colours. The pitch dial's was read from the file and never written to it,
    /// so a skin was right on the day it was picked and had the stock cream
    /// dial from the next launch on.
    ///
    /// A file those builds left behind says which theme it wore and nothing of
    /// the dial, and gets that theme's own; a dial somebody coloured by hand is
    /// kept, the stock cream on another theme included.
    ///
    /// The themes that used to ship are asked too, being still worn.
    ///
    /// Proof it bites, counted over the thirty-two that shipped when it was
    /// written: leave the write out and 63 of the 96 files come back in another
    /// dial, read an absent one as the stock cream and 31 do.
    #[test]
    fn a_theme_comes_back_from_the_file_in_all_its_colours() {
        let mut bad = Vec::new();
        for theme in crate::theme::factory().into_iter().chain(crate::theme::retired()) {
            let mut s = Settings::default();
            theme.apply(&mut s);
            let colours = |s: &Settings| crate::theme::Theme::capture(&theme.name, s);
            for dial in [s.varispeed_color, Rgb::new(1, 2, 3), Settings::default().varispeed_color] {
                s.varispeed_color = dial;
                let back = Settings::from_json(&s.to_json());
                if colours(&back) != colours(&s) {
                    bad.push(format!("{}: {:?} came back as {:?}", theme.name, colours(&s), colours(&back)));
                }
                assert!(!back.extra.contains_key("varispeed_color"), "the key was read and not claimed");
            }
        }
        assert!(bad.is_empty(), "{} files\n{}", bad.len(), bad[0]);
        // The default says nothing about it, so a file nobody has recoloured
        // keeps its exact bytes.
        assert!(!Settings::default().to_json().contains("varispeed_color"));
    }

    /// **`TANGENT_SETTINGS_PATH` is process-global, and tests are not.**
    ///
    /// Two tests below point it at their own directory and take it away
    /// again. Cargo runs them on parallel threads in ONE process, so without
    /// this they interleave: one sets the path, the other removes it, and the
    /// first then loads from the real settings file and preserves somebody
    /// else's content. It failed exactly once in a full-workspace run and
    /// passed every time it was run alone, which is the shape of a race and
    /// the reason a suite stops being believed.
    ///
    /// The `SAFETY: single-threaded` notes on those `set_var` calls were
    /// simply wrong. They are true now.
    static SETTINGS_PATH_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// **A byte-order mark is not corruption.** PowerShell's `Set-Content
    /// -Encoding utf8` writes one; a Windows tester's hand edit came back as
    /// a first launch because of three bytes serde will not look past.
    ///
    /// Revert-check performed: drop the `strip_prefix` from `parse_object`
    /// and the first assert fails with serde's "expected value at line 1
    /// column 1".
    #[test]
    fn a_byte_order_mark_in_front_of_the_settings_is_read_past() {
        let map = parse_object("\u{feff}{ \"transpose\": 3 }")
            .expect("a file with a byte-order mark was refused");
        assert_eq!(map.get("transpose").and_then(|v| v.as_i64()), Some(3));
        // And through the file loader, which is the road that mattered: the
        // file is read, nothing is set aside, nothing is reported.
        let dir = std::env::temp_dir().join(format!("tangent-bom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "\u{feff}{ \"transpose\": -28, \"audio_system\": \"ASIO\" }").unwrap();
        let _env = SETTINGS_PATH_ENV.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the lock above is what makes this single-threaded.
        unsafe { std::env::set_var("TANGENT_SETTINGS_PATH", &path) };
        let s = Settings::load();
        unsafe { std::env::remove_var("TANGENT_SETTINGS_PATH") };
        assert_eq!(s.transpose, -28, "the marked file was not read");
        assert_eq!(s.audio_system(), Some("ASIO"));
        assert!(s.unreadable.is_none(), "a readable file was reported as unreadable");
        assert!(!dir.join("settings.json.unreadable").exists(), "a readable file was set aside");
        // Not an object at all: named as such rather than as a parse error.
        let why = parse_object("[1, 2]").expect_err("an array was accepted as settings");
        assert!(why.contains("an array"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A settings file that will not parse is preserved, not overwritten.**
    ///
    /// The failure this prevents: `load_from` answers an unreadable file with
    /// plain defaults, the app saves those the first time anything changes, and
    /// every setting somebody ever chose is gone with no message. The write
    /// side has been atomic for releases; this is the read side.
    #[test]
    fn an_unreadable_settings_file_is_moved_aside_rather_than_lost() {
        let dir = std::env::temp_dir().join(format!("tangent-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let aside = dir.join("settings.json.unreadable");

        // Something a person would mind losing, in a file nothing can parse.
        std::fs::write(&path, b"{ \"dark_mode\": true, and then the disk died").unwrap();
        let _env = SETTINGS_PATH_ENV.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the lock above is what makes this single-threaded.
        unsafe { std::env::set_var("TANGENT_SETTINGS_PATH", &path) };
        let s = Settings::load();
        unsafe { std::env::remove_var("TANGENT_SETTINGS_PATH") };

        assert!(
            aside.exists(),
            "the unreadable file was not preserved: {}",
            aside.display()
        );
        assert!(
            !path.exists(),
            "the unreadable file is still where a save would land on it"
        );
        assert!(
            std::fs::read_to_string(&aside).unwrap().contains("the disk died"),
            "what was preserved is not what was there"
        );
        // **And it SAYS so**, naming serde's reason and the file it made,
        // for the first frame to show. A Windows tester lost a desk to a
        // byte-order mark and had no line anywhere to tell him why.
        let why = s.unreadable.as_deref().expect("the unreadable file was not reported");
        assert!(why.contains("settings.json.unreadable"), "the note does not name the aside: {why}");
        assert!(why.contains("line 1"), "the note does not carry serde's position: {why}");
        // And what came up is usable rather than a half-empty window.
        assert!(s.show_recorder && s.show_fretboard);
        // The default desk: the kit in channel 0's first bay, the Keys in
        // channel 1's. See `Settings::default`.
        assert_eq!(
            s.legacy_inserts().first().map(String::as_str),
            Some(crate::dialogs::DRUMPAD_PATH)
        );
        assert_eq!(
            s.legacy_inserts().get(crate::recorder::INSERTS).map(String::as_str),
            Some(crate::dialogs::KEYS_PATH)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Settings with EVERY persisted value moved off its default.
    ///
    /// Built through the JSON rather than by hand, so it cannot fall behind
    /// the struct: a field added tomorrow is perturbed tomorrow, with no edit
    /// here. Numbers move, bools flip, strings gain a suffix, arrays perturb
    /// element-wise, objects recurse.
    /// Settings with every persisted value moved off its default.
    ///
    /// **Optional fields need a hand.** The perturbation walks the emitted
    /// JSON, and `to_map` writes an `Option` only when it is `Some` — so a
    /// pair that is `None` at first launch is invisible to it. They are set
    /// here explicitly, and the struct comparison in
    /// `the_scopes_together_are_everything` is the backstop for the next one
    /// somebody adds without reading this.
    fn every_value_moved() -> Settings {
        fn bump(v: &Value) -> Value {
            match v {
                Value::Bool(b) => Value::Bool(!b),
                Value::Number(n) => n
                    .as_f64()
                    .and_then(|f| serde_json::Number::from_f64(f + 1.0))
                    .map_or_else(|| v.clone(), Value::Number),
                Value::String(t) => Value::String(format!("{t}-moved")),
                Value::Array(a) => Value::Array(a.iter().map(bump).collect()),
                Value::Object(o) => {
                    Value::Object(o.iter().map(|(k, x)| (k.clone(), bump(x))).collect())
                }
                Value::Null => Value::Null,
            }
        }
        // **The LEGACY shape, which spells the desk one key per field.**
        // Format 2 writes the desk as one object whose structure (its
        // `format`, its row ids, its kinds by name) a blind bump would turn
        // into a desk nobody can read, and then nothing on it would have
        // moved at all; the legacy keys move one value each and read back
        // through the legacy chain, which every old file still takes.
        let mut map = Settings::first_launch().to_map_as(crate::desk_format::Format::Legacy);
        for (k, v) in &mut map {
            if BOOKKEEPING.contains(&k.as_str()) {
                continue;
            }
            *v = bump(v);
        }
        let mut out = Settings::from_map(map);
        out.window_w = Some(1234);
        out.window_h = Some(567);
        // **The device sets, by hand for the same reason.** `to_map` writes
        // them only when a track has been narrowed, so a first launch is
        // invisible to the perturbation — and a field the walk cannot see is
        // a field `the_scopes_together_are_everything` cannot judge.
        out.rows[0].midi = crate::recorder::MidiInputSel {
            devices: vec!["a keyboard".to_owned()],
            channel: Some(3),
        };
        // The device send, by hand for the same reason: written only once
        // it says something, so a first launch's map never shows it.
        out.device_send_enabled = true;
        out.device_send_name = "CABLE Input (VB-Audio Virtual Cable)".to_owned();
        // The tape's start and stop, by hand for the same reason: written
        // only once it is moved off the shipped setting.
        out.start_stop = crate::motor::StartStop::new(true, 1.5, 3.0);
        // What a controller is assigned to, by hand for the same reason:
        // written only when there is something.
        out.midi_controls = one_control("band:tempo");
        out.desk_midi_controls = one_control("t1:gain");
        // The background switch, by hand for the same reason: written only
        // when OFF, so a first launch's map never shows it.
        out.background_meters = false;
        out
    }

    /// A list with one knob in it, on `target`.
    fn one_control(target: &str) -> crate::control_map::ControlList {
        use crate::control_name::{Assignment, Source, Way};
        let mut list = crate::control_map::ControlList::default();
        list.add(Assignment::new("Knobs", 0, Source::Cc(21), target.parse().expect("a control"), Way::Pickup));
        list
    }

    /// **Assignments are written only when there are any**, at the end of the
    /// file and ahead only of a newer build's keys, and read back whole with
    /// what this build cannot read; a file from before them has none. The
    /// project's go with the desk and the app's with the devices.
    ///
    /// Bites, each undone alone: with the writer's `is_empty` test gone an
    /// untouched machine's file held both keys; with the reader gone both
    /// came back empty; with what is no list dropped, its key was gone from
    /// the file; with the line in `take_desk` gone the desk's reset
    /// left "t1:gain", and with the one in `take_devices` gone the devices'
    /// left "band:tempo".
    #[test]
    fn assignments_are_in_the_file_only_when_there_are_any() {
        use crate::control_map::ControlList;
        const KEYS: [&str; 2] = ["midi_controls", "desk_midi_controls"];
        let formats = [crate::desk_format::Format::Legacy, crate::desk_format::Format::V2];
        let mut s = Settings::default();
        for format in formats {
            let map = s.to_map_as(format);
            assert!(KEYS.iter().all(|k| !map.contains_key(*k)), "{format:?}: an untouched machine wrote a key");
        }
        s.start_stop = crate::motor::StartStop::new(true, 1.5, 3.0);
        s.midi_controls = one_control("band:tempo");
        // One entry of a later build among them.
        let later = serde_json::json!({ "device": "Knobs", "target": "t1:warmth", "curve": [0, 0.5, 1] });
        let mut file = one_control("t1:gain").to_value();
        file.as_array_mut().expect("a list").insert(0, later);
        s.desk_midi_controls = ControlList::read(Some(&file), crate::control_name::Home::Project);
        s.extra.insert("from_a_newer_build".into(), Value::from(1));
        for format in formats {
            let map = s.to_map_as(format);
            let keys: Vec<&str> = map.keys().map(String::as_str).collect();
            assert_eq!(&keys[keys.len() - 4..], ["start_stop", KEYS[0], KEYS[1], "from_a_newer_build"], "{format:?}");
            assert_eq!(map[KEYS[1]].to_string(), file.to_string(), "{format:?}: the entry it cannot read was changed");
            let back = Settings::from_map(map);
            assert_eq!(back.midi_controls, s.midi_controls, "{format:?}");
            assert_eq!(back.desk_midi_controls, s.desk_midi_controls, "{format:?}");
            assert!(KEYS.iter().all(|k| !back.extra.contains_key(*k)), "{format:?}: carried as a stranger's");
        }

        // From before them, and a value that is no list.
        let old = Settings::from_json("{}");
        assert!(old.midi_controls.is_empty() && old.desk_midi_controls.is_empty());
        let odd = Settings::from_json(r#"{"midi_controls": {"version": 2}, "desk_midi_controls": null}"#);
        assert!(odd.midi_controls.iter().next().is_none() && odd.desk_midi_controls.is_empty());
        let kept = &odd.to_map_as(crate::desk_format::Format::V2)[KEYS[0]];
        assert_eq!(kept.to_string(), r#"[{"version":2}]"#, "what is no list was thrown away");

        for scope in ResetScope::PARTS {
            let mut r = s.clone();
            r.reset(scope);
            assert_eq!(r.midi_controls.is_empty(), scope == ResetScope::Devices, "the app's list after {scope:?}");
            assert_eq!(r.desk_midi_controls.is_empty(), scope == ResetScope::Desk, "the project's list after {scope:?}");
        }
    }

    /// The keys that are NOT settings: the version stamp and the flags
    /// recording which migrations have run.
    ///
    /// Excluded from the perturbation because moving them sends the loader
    /// down a migration ladder instead of loading, and excluded from the
    /// comparison in `the_scopes_together_are_everything` because a reset is
    /// deliberately NOT a first launch — `video_default_applied` and
    /// `shows_default_applied` come out TRUE where a fresh install has them
    /// false, so that a reset does not put video back on for somebody who
    /// just asked for things to go back to how they were.
    ///
    /// `a_reset_does_not_touch_the_bookkeeping` is where these are checked
    /// instead, one at a time and against what they are each supposed to be.
    const BOOKKEEPING: [&str; 11] = [
        "settings_version",
        "video_default_applied",
        "shows_default_applied",
        "video_defaults_lowered",
        "auto_exposed",
        "tracks_added",
        "desk_state_shift_v13",
        "desk_state_shift_v14",
        "desk_state_shift_v19",
        "desk_state_shift_v20",
        "pad_state_shift_v18",
    ];

    /// `s` with `fresh`'s row ids, and everything keyed by its rows' ids
    /// taken across with them (`Rekey::tables`): the reset desk as the key
    /// walk compares it, since the ids are the one desk field a reset mints
    /// anew, and a bay or a route on a row is the row's whatever it wears.
    fn with_fresh_ids(s: &Settings, fresh: &Settings) -> Settings {
        let mut out = s.clone();
        (out.plugins, out.bypass, out.routes, out.insert_keys) =
            rekey_rows(&s.desk_ids(), &fresh.desk_ids()).tables(s);
        for (row, id) in out.rows.iter_mut().zip(fresh.desk_ids()) {
            row.id = id;
        }
        out.next_track_id = fresh.next_track_id;
        out
    }

    /// **The five scopes partition the settings.** Apply all of them and you
    /// are where a fresh install is.
    ///
    /// This is the test that makes scoped resets safe to keep adding fields
    /// to. A field added to `Settings` and to none of the five `take_*`
    /// methods survives every reset the app offers, including "Everything" —
    /// which is a reset that does not reset, and the kind of thing nobody
    /// notices until somebody cannot get rid of a value. It fails here, by
    /// name, the moment the field exists.
    #[test]
    fn the_scopes_together_are_everything() {
        let mut s = every_value_moved();
        let fresh = Settings::first_launch();
        assert_ne!(s.to_map(), fresh.to_map(), "nothing was actually moved");
        for scope in ResetScope::PARTS {
            s.reset(scope);
        }
        // **The rows' ids are the one desk field a reset does NOT put back**
        // (below), and the format-2 `desk` key spells them, so the walk reads
        // the reset desk under the fresh desk's ids: anything else left on it
        // is still named, by the one key the whole desk now is.
        let (got, want) = (with_fresh_ids(&s, &fresh).to_map(), fresh.to_map());
        let stragglers: Vec<&String> = want
            .keys()
            .filter(|k| !BOOKKEEPING.contains(&k.as_str()))
            .filter(|k| got.get(*k) != want.get(*k))
            .collect();
        assert!(
            stragglers.is_empty(),
            "these keys survived every scope, so no reset can put them back: {stragglers:?}"
        );

        // **And the STRUCT, which is what actually has to be reset.**
        //
        // The key walk above names the offender, which is why it comes first,
        // but it can only see fields the writer EMITS — and an optional field
        // is written only when it is `Some`, so a pair that is `None` at
        // first launch never appears in either map and the comparison passes
        // straight over it. `window_w`/`window_h` were added that way and no
        // scope reset them: the reset promised to put the window back to its
        // opening size and left the dragged one on disk.
        //
        // Comparing the structs closes the class rather than the instance.
        // The bookkeeping is levelled first, for the reason `BOOKKEEPING`
        // gives — a reset is deliberately not a first launch.
        // **The rows' ids are the one desk field a reset does NOT put back**:
        // the emptied rows are new tracks and wear ids minted past every id
        // the session held (design 3), so they are checked for that here and
        // then levelled with the bookkeeping.
        assert_eq!(s.rows.len(), fresh.rows.len());
        assert!(
            s.rows.iter().all(|r| u64::from(r.id.0) >= fresh.next_track_id),
            "a reset row took back an id the session had already handed out"
        );
        assert!(s.next_track_id > fresh.next_track_id, "the counter went back");
        // Under the fresh desk's ids, as the key walk read it: the bays and
        // the wiring stand on the reset rows' new ids.
        let mut levelled = with_fresh_ids(&s, &fresh);
        let mut baseline = fresh.clone();
        for side in [&mut levelled, &mut baseline] {
            side.next_track_id = 0;
            side.video_default_applied = true;
            side.shows_default_applied = true;
            side.video_defaults_lowered = false;
            side.auto_exposed = Vec::new();
            side.set_word(|r| &mut r.added, 0);
            side.desk_state_shift_v13 = false;
            side.desk_state_shift_v14 = false;
            side.desk_state_shift_v19 = false;
            side.desk_state_shift_v20 = false;
            side.pad_state_shift_v18 = false;
            side.extra = Map::new();
        }
        assert!(
            levelled == baseline,
            "a field survived every scope that `to_map` does not emit, so the \
             key walk above could not name it; compare the two Settings by hand"
        );
    }

    /// "Everything" is exactly the five parts, and lands where a fresh
    /// install lands.
    ///
    /// The old `reset_to_defaults` promise, kept — see
    /// `resetting_lands_where_a_fresh_install_lands` in `app.rs`, which pins
    /// the same thing from the outside.
    #[test]
    fn everything_is_the_five_parts_at_once() {
        let mut wide = every_value_moved();
        wide.reset(ResetScope::Everything);
        let mut narrow = every_value_moved();
        for scope in ResetScope::PARTS {
            narrow.reset(scope);
        }
        assert_eq!(wide.to_map(), narrow.to_map(), "Everything is not the parts");
        // Under the fresh desk's ids, which a reset mints anew by design
        // (see `the_scopes_together_are_everything`).
        let fresh = Settings::first_launch();
        let (got, want) = (with_fresh_ids(&wide, &fresh).to_map(), fresh.to_map());
        for (k, v) in &want {
            if BOOKKEEPING.contains(&k.as_str()) {
                continue;
            }
            assert_eq!(
                got.get(k),
                Some(v),
                "`{k}` did not land where a fresh install has it"
            );
        }
    }

    /// A NARROW scope leaves the other four alone.
    ///
    /// The whole point of the split. Resetting the colours must not cost
    /// somebody their audio interface, which is what the single wide row did
    /// every time anybody used it for what they actually wanted.
    #[test]
    fn a_narrow_reset_keeps_its_hands_off_everything_else() {
        // The device cluster and the open project: the fields whose loss was
        // the most expensive part of the old reset.
        for scope in [ResetScope::Colours, ResetScope::Layout, ResetScope::Playing] {
            let mut s = every_value_moved();
            let before = s.clone();
            s.reset(scope);
            assert_eq!(s.record_audio_device, before.record_audio_device, "{scope:?}");
            assert_eq!(s.record_camera_uid, before.record_camera_uid, "{scope:?}");
            assert_eq!(s.record_dir, before.record_dir, "{scope:?}");
            assert_eq!(s.project_path, before.project_path, "{scope:?}");
            assert_eq!(s.audio_system, before.audio_system, "{scope:?}");
            assert!(s.rows.iter().map(|r| r.gain).eq(before.rows.iter().map(|r| r.gain)), "{scope:?}");
            assert_eq!(s.legacy_inserts(), before.legacy_inserts(), "{scope:?}");
            assert_eq!(s.device_send_enabled, before.device_send_enabled, "{scope:?}");
            assert_eq!(s.device_send_name, before.device_send_name, "{scope:?}");
            assert_eq!(s.start_stop, before.start_stop, "{scope:?}");
        }
        // And the colours scope really does move the colours.
        let mut s = every_value_moved();
        s.reset(ResetScope::Colours);
        assert_eq!(s.theme_name, Settings::first_launch().theme_name);
        assert_eq!(s.background_color, Settings::first_launch().background_color);
        // ...while the desk's faders are untouched by it.
        let gains = |s: &Settings| s.rows.iter().map(|r| r.gain).collect::<Vec<_>>();
        assert_ne!(gains(&s), gains(&Settings::first_launch()));
    }

    /// Bookkeeping is not a setting, and no scope may reset it.
    ///
    /// `extra` carries a newer build's keys and the migration flags say which
    /// ladders have run. A reset that cleared either would re-run migrations
    /// over already-migrated settings, or drop somebody else's keys.
    #[test]
    fn a_reset_does_not_touch_the_bookkeeping() {
        let mut s = Settings::first_launch();
        s.extra.insert("from_a_newer_build".into(), Value::from(7));
        s.desk_state_shift_v19 = true;
        s.pad_state_shift_v18 = true;
        s.reset(ResetScope::Everything);
        assert_eq!(
            s.extra.get("from_a_newer_build"),
            Some(&Value::from(7)),
            "a reset dropped a newer build's key"
        );
        assert!(s.desk_state_shift_v19, "a reset un-ran a migration");
        assert!(s.pad_state_shift_v18, "a reset un-ran a migration");
        assert!(s.video_default_applied, "a reset re-armed the video migration");
        assert!(s.shows_default_applied, "a reset re-armed the shows migration");
    }

    /// The pre-reset copy is taken from MEMORY and reads back whole.
    ///
    /// From memory and not by copying the file, because a setting changed
    /// this frame may not have reached disk yet — a file copy would offer a
    /// way back to a desk one edit older than the one being destroyed.
    #[test]
    fn a_backup_is_a_way_back_to_the_live_desk() {
        let dir = std::env::temp_dir()
            .join(format!("tangent-backup-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.backup.json");
        let _ = std::fs::remove_file(&path);

        assert!(
            Settings::load_backup_from(&path).is_none(),
            "an absent backup read as Some"
        );

        let mut live = Settings::first_launch();
        live.window_size_percent = 175;
        live.theme_name = "Rhodes".into();
        // NOT saved to a settings file first: this is the case the doc
        // comment names — the live desk is ahead of the file on disk, and a
        // backup taken by copying that file would be one edit stale.
        assert!(live.write_backup_to(&path), "the backup could not be written");

        let back = Settings::load_backup_from(&path).expect("the backup did not read back");
        assert_eq!(back.window_size_percent, 175);
        assert_eq!(back.theme_name, "Rhodes");

        // A torn or absent backup is `None`, never half a desk: a way back
        // that restores nine tenths of your settings is worse than none,
        // because you cannot tell which tenth went.
        let _ = std::fs::write(&path, "{ not json");
        assert!(
            Settings::load_backup_from(&path).is_none(),
            "an unreadable backup was offered as a way back"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An ABSENT file is still a first launch, and nothing is moved aside.
    #[test]
    fn a_missing_settings_file_is_a_first_launch() {
        let dir = std::env::temp_dir().join(format!("tangent-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let _env = SETTINGS_PATH_ENV.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the lock above is what makes this single-threaded.
        unsafe { std::env::set_var("TANGENT_SETTINGS_PATH", &path) };
        let s = Settings::load();
        unsafe { std::env::remove_var("TANGENT_SETTINGS_PATH") };

        assert!(!dir.join("settings.json.unreadable").exists());
        assert!(s.show_recorder);
        // The default desk: the kit in channel 0's first bay, the Keys in
        // channel 1's. See `Settings::default`.
        assert_eq!(
            s.legacy_inserts().first().map(String::as_str),
            Some(crate::dialogs::DRUMPAD_PATH)
        );
        assert_eq!(
            s.legacy_inserts().get(crate::recorder::INSERTS).map(String::as_str),
            Some(crate::dialogs::KEYS_PATH)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A custom tuning survives a save/load round trip and is usable.
    #[test]
    fn a_custom_tuning_round_trips_through_the_settings_file() {
        let mut s = Settings::default();
        s.fretboard_tuning = Settings::CUSTOM_TUNING.to_owned();
        s.fretboard_custom_name = Some("Nashville".to_owned());
        s.fretboard_custom_open = Some("40,45,50,55,59,64".to_owned());

        let json = s.to_json();
        let back = Settings::from_json(&json);
        assert_eq!(back.fretboard_custom_name.as_deref(), Some("Nashville"));
        let spec = back.fretboard_spec();
        assert_eq!(spec.tuning.name, "Nashville");
        assert_eq!(spec.tuning.strings(), 6);
    }

    /// The two keys are absent, not null, when no custom tuning exists — the
    /// same rule `custom_font_path` follows, so an older build never meets them.
    #[test]
    fn an_unused_custom_tuning_writes_no_keys_at_all() {
        let json = Settings::default().to_json();
        assert!(!json.contains("fretboard_custom_name"), "{json}");
        assert!(!json.contains("fretboard_custom_open"), "{json}");
    }

    /// A hand-edited or corrupt custom tuning falls back rather than reaching
    /// the solver. Descending strings would break its monotone search
    /// invariant, which is a silent wrong answer rather than a crash.
    #[test]
    fn an_invalid_custom_tuning_falls_back_to_standard() {
        for bad in [
            "64,59,55,50,45,40",  // descending: violates the solver's invariant
            "40,45,notanumber",   // unparseable
            "",                   // empty
            "40,45,50,55,59,64,64,64,64,64,64,64,64", // 13 strings, over MAX
        ] {
            let mut s = Settings::default();
            s.fretboard_tuning = Settings::CUSTOM_TUNING.to_owned();
            s.fretboard_custom_name = Some("Broken".to_owned());
            s.fretboard_custom_open = Some(bad.to_owned());
            assert!(s.custom_tuning().is_none(), "{bad:?} should be refused");
            assert_eq!(
                s.fretboard_spec().tuning.name,
                "Standard",
                "{bad:?} should fall back rather than reach the solver"
            );
        }
    }

    /// **The Shift+wheel zoom counts survive a relaunch, and a hostile file
    /// cannot put the desk into a shape it cannot draw.** Persisted like the
    /// grid, clamped like every other count.
    #[test]
    fn the_visible_counts_round_trip_and_clamp() {
        let mut s = Settings::default();
        s.mixer_visible = 5;
        s.arr_visible = 12;
        s.midi_keys_visible = 24;
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.mixer_visible, 5);
        assert_eq!(back.arr_visible, 12);
        assert_eq!(back.midi_keys_visible, 24);
        // Out-of-range values from a hand-edited file are clamped on load —
        // but zero is the AUTO sentinel now, not an under-range count, so it
        // survives untouched to let the monitor-derived default run.
        let wild = Settings::from_json(
            r#"{"mixer_visible": 999, "arr_visible": 0, "midi_keys_visible": 3}"#,
        );
        // To what a view can lay out (`VISIBLE_MAX`, a geometry number): the
        // desk's width it clamped to before has gone with the fixed desk.
        assert_eq!(wild.mixer_visible as usize, crate::recorder::VISIBLE_MAX, "too many clamps down");
        assert_eq!(wild.arr_visible, 0, "zero is the auto sentinel, left as itself");
        assert_eq!(wild.midi_keys_visible, 12, "too few keys clamps to the floor");
        // The heights the counts were chosen at ride along, and nonsense
        // reads as "not recorded".
        let mut s = Settings::default();
        s.arr_visible_at = 1112.0;
        s.mixer_visible_at = 1400.5;
        let back = Settings::from_json(&s.to_json());
        assert_eq!((back.arr_visible_at, back.mixer_visible_at), (1112.0, 1400.5));
        let wild = Settings::from_json(r#"{"arr_visible_at": -3, "mixer_visible_at": "x"}"#);
        assert_eq!((wild.arr_visible_at, wild.mixer_visible_at), (0.0, 0.0));
    }

    #[test]
    fn a_pre_lanes_projects_pad_plugins_follow_their_drumpad() {
        use crate::recorder::{DRUM_PADS, INSERTS};
        use crate::desk_legacy::pad_rack_index;
        use crate::desk_legacy::V32_STRIPS as STRIPS;
        // A session as an older build wrote it: the drumpad on channel 7,
        // and a plugin on pad 36 sitting in the ONE pad block that existed.
        // **The default desk already seeds a drumpad on channel 1**, and the
        // migration takes the LOWEST drum channel — correctly. So the fixture
        // has to be a bare desk, or it tests channel 1 while claiming to test
        // channel 7.
        // The migration works on the file's dense legacy table, before
        // anything is bound to identity, so that is what it is handed here.
        let bare = || vec![String::new(); crate::desk_legacy::V32_INSERT_SPACE];
        let mut s = bare();
        s[7 * INSERTS] = crate::dialogs::DRUMPAD_PATH.to_owned();
        let legacy = (STRIPS + 1 + 36) * INSERTS;
        s[legacy] = "/x/Kick.vst3".to_owned();

        move_legacy_pad_racks(&mut s);

        // It followed the drumpad to channel 7's block, and left nothing
        // behind on channel 0's — which is somebody else's kit now.
        assert_eq!(
            s[pad_rack_index(7, 36) * INSERTS],
            "/x/Kick.vst3",
            "the pad plugin did not follow its drumpad"
        );
        assert!(
            s[legacy].is_empty(),
            "the plugin was copied rather than moved, so channel 0 now has one too"
        );

        // A drumpad already on channel 0 is the identity — and running the
        // migration twice must not undo the first run.
        let mut z = bare();
        z[0] = crate::dialogs::DRUMPAD_PATH.to_owned();
        z[legacy] = "/x/Kick.vst3".to_owned();
        move_legacy_pad_racks(&mut z);
        move_legacy_pad_racks(&mut z);
        assert_eq!(z[legacy], "/x/Kick.vst3", "channel 0 lost its pad plugin");

        // And a session with no per-pad plugins at all is untouched, which
        // is every session anybody actually has.
        let mut plain = bare();
        plain[7 * INSERTS] = crate::dialogs::DRUMPAD_PATH.to_owned();
        let before = plain.clone();
        move_legacy_pad_racks(&mut plain);
        assert_eq!(plain, before, "an empty pad block was rewritten");
        let _ = DRUM_PADS;
    }

    /// **A desk with more than one drum lane keeps every lane's pad FX.**
    /// The drumpad search skipped channel 0, so drumpads on channels 0 and 7
    /// read channel 0's own pad block (seats 36..163) as the pre-lanes one
    /// and moved it over channel 7's on every load: channel 7's per-pad
    /// plugins overwritten, channel 0's emptied. And a drum lane whose own
    /// block is already furnished is no pre-lanes file either, whatever sits
    /// at 36. Each of the three is red at the base and at the lane's first
    /// commit. At the V32 literals, like the function.
    #[test]
    fn a_second_drum_lane_never_takes_channel_zeros_pad_fx() {
        use crate::desk_lift::{v32_pad_seat, V32_BAYS, V32_INSERT_SPACE};
        let drums = crate::dialogs::DRUMPAD_PATH;
        let bay = |seat: usize, b: usize| seat * V32_BAYS + b;
        let desk = |lanes: &[usize]| {
            let mut d = vec![String::new(); V32_INSERT_SPACE];
            for ch in lanes {
                d[ch * V32_BAYS] = drums.to_owned();
            }
            d
        };

        // Channels 0 and 7 both carry a kit, each with its own pad FX.
        let mut both = desk(&[0, 7]);
        both[bay(v32_pad_seat(0, 0), 0)] = "/x/A.vst3".to_owned();
        both[bay(v32_pad_seat(0, 36), 2)] = "/x/A36.vst3".to_owned();
        both[bay(v32_pad_seat(7, 0), 0)] = "/x/B.vst3".to_owned();
        let before = both.clone();
        move_legacy_pad_racks(&mut both);
        move_legacy_pad_racks(&mut both);
        assert_eq!(both, before, "a drum lane's pad FX moved onto another's");

        // Channel 0 alone, with nothing on 7's block to lose: still the
        // identity (channel 0's block is channel 0's).
        let mut zero_and_three = desk(&[0, 3]);
        zero_and_three[bay(v32_pad_seat(0, 5), 1)] = "/x/A5.vst3".to_owned();
        let before = zero_and_three.clone();
        move_legacy_pad_racks(&mut zero_and_three);
        assert_eq!(zero_and_three, before, "channel 0's pad FX left for channel 3");

        // Drumpads on 3 and 5 only, channel 0's block holding residue and
        // channel 3's block its own FX: nothing written over channel 3's.
        let mut furnished = desk(&[3, 5]);
        furnished[bay(v32_pad_seat(0, 0), 0)] = "/x/residue.vst3".to_owned();
        furnished[bay(v32_pad_seat(3, 0), 0)] = "/x/C.vst3".to_owned();
        let before = furnished.clone();
        move_legacy_pad_racks(&mut furnished);
        assert_eq!(furnished, before, "a furnished drum lane's pad FX were overwritten");

        // And the pre-lanes case still moves: one drumpad, on 7, the block
        // at 36 full and 7's own empty.
        let mut pre_lanes = desk(&[7]);
        pre_lanes[bay(v32_pad_seat(0, 36), 0)] = "/x/Kick.vst3".to_owned();
        move_legacy_pad_racks(&mut pre_lanes);
        assert_eq!(pre_lanes[bay(v32_pad_seat(7, 36), 0)], "/x/Kick.vst3");
        assert!(pre_lanes[bay(v32_pad_seat(0, 36), 0)].is_empty());
    }

    /// The click's sound is a PATH in the settings file, and the file is the
    /// only place it lives — a build that lost it on save would put the
    /// built-in click back every launch, silently.
    #[test]
    fn the_chosen_click_sound_round_trips() {
        let mut s = Settings::default();
        assert!(s.click_sample.is_empty(), "the default is the bundled click");
        s.click_sample = "/Users/x/Sounds/rim.wav".to_owned();
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.click_sample, "/Users/x/Sounds/rim.wav");

        // And back to the built-in, which is an EMPTY string rather than a
        // missing key: the reset writes it, and a reader that treated absent
        // and empty differently would keep the old path.
        let mut off = back;
        off.click_sample = String::new();
        assert!(Settings::from_json(&off.to_json()).click_sample.is_empty());
    }

    /// **The audio path survives the file, and is sanitised on the way out.**
    ///
    /// The three Setup keys, together, because they are read in the same breath
    /// by the host: a rate this build does not offer, a system that is not
    /// compiled in, or a channel toggle that failed to persist each produce the
    /// same symptom — Setup opens showing something other than what is running.
    #[test]
    fn the_audio_path_settings_round_trip() {
        let mut s = Settings::default();
        s.record_sample_rate = 96_000;
        s.audio_system = "JACK".to_owned();
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.sample_rate(), Some(96_000));
        assert_eq!(back.audio_system(), Some("JACK"));

        // **Sanitised at the point of use, not on the way in.** A file naming a
        // rate this build does not offer keeps it — a later build may — and
        // runs at the device's own in the meantime, which is the same bargain
        // the buffer size, the tuning and the capo already make.
        let mut odd = Settings::default();
        odd.record_sample_rate = 37_000;
        let back = Settings::from_json(&odd.to_json());
        assert_eq!(back.record_sample_rate, 37_000, "the file was rewritten");
        assert_eq!(back.sample_rate(), None, "37 kHz was offered to a device");

        // Zero and empty are "the device's own" and "the platform's own", which
        // is what every build before Setup did unconditionally.
        let d = Settings::default();
        assert_eq!(d.sample_rate(), None);
        assert_eq!(d.audio_system(), None);
    }

    /// Selecting a preset does not discard the custom tuning, so switching away
    /// and back does not lose work.
    #[test]
    fn choosing_a_preset_keeps_the_custom_tuning_on_disk() {
        let mut s = Settings::default();
        s.fretboard_custom_name = Some("Mine".to_owned());
        s.fretboard_custom_open = Some("38,45,50,55,59,64".to_owned());
        s.fretboard_tuning = "DADGAD".to_owned();
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.fretboard_spec().tuning.name, "DADGAD");
        assert!(back.custom_tuning().is_some(), "the custom tuning was lost");
    }

    /// **The legacy beats key cannot disagree with the bars that produced it.**
    ///
    /// Bars and the signature are the setting; `record_count_in_beats` is left
    /// in the file so a downgrade still counts something in. Writing it back
    /// unchanged let the two drift — the owner's file said 0 beats beside 1 bar
    /// of 4/4, which is 4 — so an older build would have counted them in for no
    /// bars at all. It is derived on the way out.
    #[test]
    fn the_legacy_count_in_key_is_derived_and_not_remembered() {
        let mut s = Settings::default();
        s.record_time_signature = "6/8".to_owned();
        s.record_count_in_bars = 2;
        // Stale, exactly as the broken cycle left it.
        s.record_count_in_beats = 0;

        let back = Settings::from_map(s.to_map());
        assert_eq!(back.record_count_in_bars, 2);
        assert_eq!(back.record_time_signature, "6/8");
        assert_eq!(
            back.record_count_in_beats, 12,
            "2 bars of 6/8 is 12 beats, whatever the stale key said"
        );
        // And the live accessor agrees with the file, which is the point.
        assert_eq!(back.count_in_beats(), 12);
    }

    #[test]
    fn a_first_launch_shows_everything_and_a_broken_file_does_not() {
        let first = Settings::first_launch();
        assert!(
            first.show_fretboard,
            "the guitar view is invisible on a fresh install"
        );
        assert_eq!(
            first.theory_views(),
            crate::theory_panel::Views::all(),
            "a fresh install does not open with every theory element"
        );
        assert!(
            first.show_recorder,
            "the recorder is invisible on a fresh install"
        );
        // **Both built-ins are loaded, and that is visibility too.** The
        // default desk carries the kit in channel 0's first bay and the Keys
        // in channel 1's, and a first launch keeps that: the Keys' window,
        // with its ten sounds, is reached by clicking the bay it is in.
        assert_eq!(
            first.legacy_inserts().first().map(String::as_str),
            Some(crate::dialogs::DRUMPAD_PATH),
            "a fresh install has no kit on the desk"
        );
        assert_eq!(
            first.legacy_inserts().get(crate::recorder::INSERTS).map(String::as_str),
            Some(crate::dialogs::KEYS_PATH),
            "a fresh install has no instrument on the desk"
        );

        // Nothing else moves: a first launch is the DEFAULTS plus what somebody
        // can SEE, not a second set of preferences to keep in step. Everything
        // listed here is visible; anything else appearing in this list would
        // mean a first launch had grown a preference of its own.
        let same = Settings {
            show_fretboard: false,
            theory_order: String::new(),
            show_recorder: false,
            ..first.clone()
        };
        assert_eq!(same, Settings::default());

        // An unreadable file is not a first launch.
        let dir = std::env::temp_dir().join(format!("tangent-firstrun-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let broken = dir.join("settings.json");
        std::fs::write(&broken, b"{ not json").unwrap();
        assert_eq!(
            Settings::load_from(&broken),
            Settings::default(),
            "a corrupt settings file rearranged the window"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`s` as its format-2 desk spells it**: every row says its name, its
    /// input and its arm, so a struct that left them UNSAID (a short array,
    /// `None` for an arm from before arms were kept) reads back with them
    /// said, and nothing else about it moves. The arm is said by the shipped
    /// rule, as `app::default_armed` resolves an unsaid one at launch.
    fn as_format2_says(mut s: Settings) -> Settings {
        // A format-2 desk names every ROW (the specials' names are theirs,
        // W5), so the names come back as wide as the desk.
        if s.arm_unsaid {
            let kinds: Vec<u8> = s.rows.iter().map(|r| r.kind_byte()).collect();
            let armed = crate::arrangement::armed_by_default(&kinds, |n| {
                crate::dialogs::SHIPPED_PIANOS.iter().any(|p| s.row_holds(n, p))
            });
            for (n, row) in s.rows.iter_mut().enumerate() {
                row.arm = Some(n) == armed;
            }
            s.arm_unsaid = false;
        }
        s
    }

    /// The JSON road is the same text the settings file holds, unknown keys
    /// included. Anything else and a round trip would quietly drop whatever a
    /// newer build knew about, which is the failure `extra` exists to prevent
    /// in the file.
    #[test]
    fn json_round_trips_unknown_keys_and_all() {
        let mut s = Settings::default();
        s.dark_mode = true;
        s.window_size_percent = 150;
        s.fretboard_tuning = "DADGAD".to_owned();
        s.dx7_cartridge = "/Users/x/Sysex/ROM1A.syx".to_owned();
        s.reverb_mix = 0.35;
        s.delay_mix = 0.2;
        s.chorus_mix = 0.6;
        s.track_gain = 0.8;
        s.track_path = "/Users/x/Music/backing.mp3".to_owned();
        s.hpf_mix = 0.3;
        s.lpf_mix = 0.45;
        s.limiter_mix = 0.7;
        s.effect_params
            .insert("reverb_size".into(), Value::from(0.8));
        s.effect_params.insert("hpf_slope".into(), Value::from("12"));
        s.effect_params
            .insert("limiter_ceiling".into(), Value::from(0.6));
        s.dx7_patch = 12;
        s.extra.insert(
            "a_key_from_a_later_build".into(),
            Value::String("kept".into()),
        );

        let back = Settings::from_json(&s.to_json());
        assert_eq!(back, as_format2_says(s), "a project round trip changed the settings");
        assert_eq!(
            back.extra.get("a_key_from_a_later_build"),
            Some(&Value::String("kept".into())),
            "the round trip dropped a key it did not understand"
        );
    }

    /// Garbage on the JSON road yields defaults, not a panic and not a
    /// refusal. Same rule as the settings file (spec §8).
    #[test]
    fn unreadable_json_settings_fall_back_to_defaults() {
        for junk in ["", "null", "[]", "{", "not json at all", "42"] {
            assert_eq!(
                Settings::from_json(junk),
                Settings::default(),
                "{junk:?} did not fall back"
            );
        }
    }
    use super::*;
    use crate::recorder::StripRef;

    /// **Every strip with switch `w` on**, rows then specials, by what each
    /// is: what a legacy strip mask said, read the way the desk keeps it now
    /// (the specials' switches are theirs, W5).
    fn on(s: &Settings, w: StripSwitch) -> Vec<StripRef> {
        (0..crate::desk_lift::V32_CHANNELS)
            .map(StripRef::Row)
            .chain(StripRef::SPECIALS)
            .filter(|x| s.strip_switch(*x, w))
            .collect()
    }

    /// A torn write costs the user every setting they ever chose, because
    /// `load_from` answers a parse error with all-defaults and then saves those
    /// over the wreckage.
    #[test]
    fn saving_is_atomic_and_leaves_no_debris() {
        let dir = std::env::temp_dir().join(format!("tangent-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        let mut s = Settings::default();
        s.window_size_percent = 175;
        s.save_to(&path);

        // It landed, it parses, and it is the file we meant.
        let back = Settings::load_from(&path);
        assert_eq!(back.window_size_percent, 175);

        // No temp file left beside it, on success.
        let debris: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(debris.is_empty(), "left temp files behind: {debris:?}");

        // Overwriting an existing file works and does not corrupt it.
        s.window_size_percent = 50;
        s.save_to(&path);
        assert_eq!(Settings::load_from(&path).window_size_percent, 50);
        // Exactly the settings file, and the one marker the first format-2
        // write leaves for the global shelf's conversion (design 6.6): no
        // temp file, no second copy.
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, [SHELF_PENDING_NAME, "settings.json"], "exactly one file and the shelf's marker");

        // The rename must not have reordered the keys: the file order is
        // Python's insertion order and unknown keys keep their place.
        let text = std::fs::read_to_string(&path).unwrap();
        let first = text.find("dark_mode").unwrap();
        let later = text.find("window_size_percent").unwrap();
        assert!(first < later, "key order did not survive the rename");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults_match_spec_table() {
        let s = Settings::default();
        // **Light theory and arrange, dark editor, Default**: the owner's
        // rulings. A settings file that names something else still wins,
        // which is what `theme_name` in the round-trip tests is for.
        assert!(!s.dark_mode && !s.arr_dark && s.me_dark);
        // The struct's own name matches the roles beside it, and the
        // SHIPPED theme is the same one: `first_launch` is where another
        // would be applied, and is also what `reset` goes back to.
        assert_eq!(s.theme_name, "Default");
        let fresh = Settings::first_launch();
        assert_eq!(fresh.theme_name, "Default", "a fresh install wears the Default theme");
        assert!(!fresh.dark_mode && !fresh.arr_dark && fresh.me_dark);
        // **Reset everything goes back to Default, dark**, from a theme and
        // a mode somebody chose — driven, because "the defaults are right"
        // and "the reset reaches them" are two different claims.
        let mut reset = Settings::default();
        crate::theme::by_name("Rhodes").expect("Rhodes is a factory theme").apply(&mut reset);
        reset.dark_mode = true;
        reset.reset(ResetScope::Everything);
        assert_eq!(reset.theme_name, "Default", "Reset everything left the theme");
        assert_eq!(reset.background_color, Settings::default().background_color, "Reset everything left Rhodes's colours");
        assert!(!reset.dark_mode, "Reset everything came back dark on the theory surfaces");
        assert_eq!(reset.font_choice, crate::fonts::FontChoice::default().key());
        assert_eq!(s.white_key_idle_color.to_hex(), "#e8dcc0");
        assert_eq!(s.black_key_idle_color.to_hex(), "#1a1a1a");
        assert_eq!(s.white_key_active_color.to_hex(), "#6c9bd2");
        assert_eq!(s.black_key_active_color.to_hex(), "#6c9bd2");
        assert_eq!(s.sustain_color.to_hex(), "#d2a36c");
        assert!(s.prefer_flats);
        assert!(s.chord_detection_enabled);
        assert_eq!(s.window_size_percent, 100);
        assert!(!s.borderless_mode);
        assert!(!s.keytoggle_enabled);
        assert!(s.custom_font_path.is_none());
        // D-UI-15: the guitar view is opt-in. Turning it on makes the window
        // taller, and a window that grows on its own after an update is the
        // geometry surprise the 2.2.0 tester report was about.
        assert!(!s.show_fretboard);
        assert_eq!(s.fretboard_tuning, "Standard");
        assert_eq!(s.fretboard_capo, 0);
    }

    #[test]
    fn a_fretboard_setting_from_the_future_still_opens_and_is_kept() {
        // Sanitising at USE rather than at LOAD is what lets a settings file
        // travel between builds: an older Tangent draws Standard, writes the
        // unknown name back untouched, and the newer one still finds its
        // tuning. The same file with a nonsense capo must not produce a board
        // with nothing on it either.
        let json = r##"{
            "fretboard_tuning": "Nashville High Strung",
            "fretboard_capo": 40,
            "show_fretboard": true
        }"##;
        let map = match serde_json::from_str::<Value>(json).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        let s = Settings::from_map(map);
        assert!(s.show_fretboard);
        assert_eq!(s.fretboard_tuning, "Nashville High Strung");
        assert_eq!(s.fretboard_capo, 40, "stored verbatim");
        let spec = s.fretboard_spec();
        assert_eq!(
            spec.tuning.name, "Standard",
            "unknown tuning draws as standard"
        );
        assert!(
            spec.capo < spec.frets,
            "a capo past the last fret is nobody's intent"
        );
        // And the round trip does not eat the value it could not understand.
        let out = serde_json::to_string(&Value::Object(s.to_map())).unwrap();
        assert!(out.contains("Nashville High Strung"));
        assert!(out.contains("\"fretboard_capo\":40"));
    }

    /// **The keyboard's rack survives growing from two sounds to eight.**
    /// The flat array bakes the sound count into every element's position,
    /// so a stride-2 era file read by plain zip would shear strip 1's knobs
    /// into strip 0's new sounds. The legacy key re-indexes into the wider
    /// rack; the full rack rides its own key; and the writer keeps the
    /// legacy key at its ORIGINAL stride so a build from that era reads its
    /// own file shape untouched.
    #[test]
    fn an_old_keys_rack_lands_in_the_right_sounds() {
        let n = crate::desk_lift::V32_CHANNELS;
        // A stride-2 era array: strip 1, sound 1 (the EP), knob 3 marked.
        let mut old = vec![0.5f64; n * 2 * 8];
        old[(2 + 1) * 8 + 3] = 0.91;
        let mut map = Map::new();
        map.insert("strip_keys_params".into(), serde_json::json!(old));
        let s = Settings::from_map(map);
        // A row's own rack, by sound and knob (each row keeps its own, W6).
        let knob = |s: &Settings, row: usize, sound: usize, k: usize| {
            s.rows[row].keys.params[crate::dialogs::keys_param_index(0, sound, k)]
        };
        let rack = |s: &Settings| s.rows.iter().map(|r| r.keys.params.clone()).collect::<Vec<_>>();
        assert!(
            (knob(&s, 1, 1, 3) - 0.91).abs() < 1e-9,
            "the mark sheared away from its strip and sound"
        );
        // A new sound's untouched knob sits at its own default, not at a
        // sheared neighbour's value: the clav's Pickup ships at 0.6.
        // f32 spec defaults widen inexactly; the tolerance is the same 1e-6
        // the cross-crate pinning test uses.
        assert!(
            (knob(&s, 1, 4, 3) - 0.6).abs() < 1e-6,
            "a new sound inherited an old strip's knob"
        );
        // Round trip: the full rack comes back exactly through the file this
        // build writes (format 2, the rack in each row's `keys`), and the
        // LEGACY writer's key still carries the two old sounds at the old
        // stride.
        let back = Settings::from_map(s.to_map());
        assert_eq!(rack(&back), rack(&s));
        let m = s.to_map_as(crate::desk_format::Format::Legacy);
        assert_eq!(rack(&Settings::from_map(m.clone())), rack(&s));
        let legacy = m["strip_keys_params"].as_array().expect("legacy key");
        assert_eq!(legacy.len(), n * 16, "the legacy key changed shape");
        assert!(
            (legacy[(2 + 1) * 8 + 3].as_f64().unwrap() - 0.91).abs() < 1e-9,
            "an old build would not find the knob where it left it"
        );
        // The rack key is the legacy stride too, however many sounds the
        // live rack has grown since (`dialogs::V32_KEYS_PATCHES`).
        let full = m["strip_keys_params8"].as_array().expect("full rack key");
        assert_eq!(full.len(), n * crate::dialogs::V32_KEYS_PATCHES * 8);
    }

    #[test]
    fn the_shipped_tunings_all_survive_a_round_trip() {
        for t in tangent_core::fretboard::TUNINGS {
            let mut s = Settings::default();
            s.fretboard_tuning = t.name.to_string();
            s.fretboard_capo = 5;
            let back = Settings::from_map(s.to_map());
            assert_eq!(back.fretboard_spec().tuning.name, t.name);
            assert_eq!(back.fretboard_spec().capo, 5);
        }
    }

    #[test]
    fn unknown_keys_preserved_and_key_order_stable() {
        let json = r##"{
            "future_key": {"nested": [1, 2]},
            "dark_mode": true,
            "white_key_idle_color": "#ABCDEF"
        }"##;
        let map = match serde_json::from_str::<Value>(json).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        let s = Settings::from_map(map);
        assert!(s.dark_mode);
        // case-insensitive parse, lowercase serialization
        assert_eq!(s.white_key_idle_color.to_hex(), "#abcdef");
        assert!(s.extra.contains_key("future_key"));

        let out = s.to_map();
        let keys: Vec<&str> = out.keys().map(|k| k.as_str()).collect();
        assert_eq!(keys[0], "dark_mode");
        // 13: `show_chord_strip` and the two note-name toggles went in ahead
        // of it, and the popout windows' two keys came out. The index is not
        // the point: that the order is DETERMINISTIC is, so a settings file
        // does not churn its key order on every save.
        assert_eq!(keys[13], "keytoggle_enabled");
        assert_eq!(*keys.last().unwrap(), "future_key");
        // custom_font_path is absent when None
        assert!(!out.contains_key("custom_font_path"));
    }

    /// **The background switch ships ON, an old file reads ON, and OFF is
    /// what the file remembers.** The owner's ruling: streaming the window
    /// while he works in another app is the case it exists for, so a file
    /// from before the key (every file on every machine today) must not
    /// quietly opt anybody out. Written only when off, like the heart's
    /// drift, so an untouched file keeps its byte-for-byte shape; at the
    /// END, ahead only of a newer build's keys; and put back by the Layout
    /// reset, beside the border it shares a hover with.
    #[test]
    fn the_background_switch_ships_on_and_remembers_off() {
        assert!(Settings::default().background_meters, "the default is not on");
        assert!(Settings::first_launch().background_meters, "a first launch is not on");
        // A file written before the key existed.
        let old = Settings::from_map(map_of(r#"{"dark_mode": true, "borderless_mode": true}"#));
        assert!(old.background_meters, "a settings file from before the switch read as off");
        // An untouched desk writes nothing for it.
        assert!(!Settings::first_launch().to_map().contains_key("background_meters"));
        assert!(!Settings::default().to_map().contains_key("background_meters"));
        // Off round-trips, through the map and through the file's own text.
        let mut off = Settings::first_launch();
        off.extra.insert("from_a_newer_build".into(), Value::from(1));
        off.background_meters = false;
        let map = off.to_map();
        assert_eq!(map.get("background_meters"), Some(&Value::Bool(false)));
        let keys: Vec<&str> = map.keys().map(String::as_str).collect();
        assert_eq!(
            keys[keys.len() - 2..],
            ["background_meters", "from_a_newer_build"],
            "the switch is not written at the end, ahead only of the extras"
        );
        assert!(!Settings::from_map(map).background_meters, "off did not survive the map");
        assert!(!Settings::from_json(&off.to_json()).background_meters, "off did not survive the file");
        // And back on writes nothing again, rather than `true`.
        off.background_meters = true;
        assert!(!off.to_map().contains_key("background_meters"));
        // A file that says on in so many words reads on too.
        assert!(Settings::from_map(map_of(r#"{"background_meters": true}"#)).background_meters);
        // The Layout reset turns it back on; Colours does not touch it.
        let mut s = Settings::first_launch();
        s.background_meters = false;
        s.reset(ResetScope::Colours);
        assert!(!s.background_meters, "the colours reset touched the window's pacing");
        s.reset(ResetScope::Layout);
        assert!(s.background_meters, "the layout reset left the switch off");
    }

    fn map_of(json: &str) -> Map<String, Value> {
        match serde_json::from_str::<Value>(json).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        }
    }

    #[test]
    fn insert_keys_round_trip_and_stay_absent_until_one_is_made() {
        // Absent from an untouched desk, so a file from an install that
        // never keyed anything keeps its byte-for-byte shape. (The legacy
        // writer's key: a format-2 file spells the keys inside its `desk`.)
        let legacy = |s: &Settings| s.to_map_as(crate::desk_format::Format::Legacy);
        assert!(!legacy(&Settings::default()).contains_key("insert_keys"));

        use crate::desk_id::{slot_key, Node, TrackId};
        let t = |n: u32| Node::Track(TrackId(n));
        let mut s = Settings::default();
        s.insert_keys.set(slot_key(t(3), 1).expect("a bay"), Some(t(7)));
        // The master's displayed slot 5: its ORIGINAL rack's third bay.
        s.insert_keys.set(slot_key(Node::Master, 5).expect("a bay"), Some(t(0)));
        let out = legacy(&s);
        // Written at the END, ahead only of the preserved extras — the
        // additive-key law every new key here follows.
        assert_eq!(out.keys().last().map(String::as_str), Some("insert_keys"));
        let back = Settings::from_map(out);
        assert_eq!(back.insert_keys, s.insert_keys);
        // And through the file this build writes.
        assert_eq!(Settings::from_map(s.to_map()).insert_keys, s.insert_keys, "format 2 lost a key");

        // A file with keys AND an unknown future key keeps both.
        let s2 = Settings::from_map(map_of(
            r#"{"insert_keys": [{"strip": 2, "slot": 0, "from": 9},
                                {"strip": 2, "slot": 0, "from": 4},
                                {"slot": 0, "from": 1}],
                "future_key": true}"#,
        ));
        assert_eq!(s2.insert_keys.get(slot_key(t(2), 0).expect("a bay")), Some(t(9)), "first edge wins the bay");
        assert_eq!(s2.insert_keys.0.len(), 1, "the malformed row was skipped");
        assert!(s2.extra.contains_key("future_key"));
    }

    /// **A track's MIDI device set round-trips, sits at the END of the map,
    /// and is absent until somebody narrows a track.**
    ///
    /// The additive-key law, with the extra thing this key has to prove: its
    /// ABSENCE has to read as "every device on every channel", which is what
    /// every settings file written before this existed means. The opposite
    /// default would open every one of them with every MIDI track deaf.
    #[test]
    fn the_midi_device_sets_round_trip_at_the_end_and_are_absent_until_narrowed() {
        // The legacy writer's key, which every file before format 2 carries;
        // a format-2 file spells each row's set inside its `desk` (below).
        let legacy = |s: &Settings| s.to_map_as(crate::desk_format::Format::Legacy);
        assert!(
            !legacy(&Settings::default()).contains_key("channel_midi_inputs"),
            "a desk nobody has narrowed wrote the key"
        );

        let mut s = Settings::default();
        s.rows[2].input = "midi:Keystation 88".to_owned();
        // **And the KIND that input implies.** "The input IS the kind", so a
        // channel bound to a keyboard is a MIDI channel — a fixture that
        // bound one without saying so described a desk that cannot exist,
        // and `heal_orphan_inputs` now takes the binding off exactly that
        // shape. The sets under test are unaffected either way; what changed
        // is that the desk they hang on is a real one.
        s.rows[2].kind = Some(crate::desk_model::RowKind::Midi);
        for row in &mut s.rows[..3] {
            row.midi = crate::recorder::MidiInputSel::EVERYTHING;
        }
        s.rows[2].midi = crate::recorder::MidiInputSel {
            devices: vec!["Keystation 88".to_owned()],
            channel: Some(2),
        };
        let out = legacy(&s);
        assert_eq!(
            out.keys().last().map(String::as_str),
            Some("channel_midi_inputs"),
            "the device sets are not the last of our own keys"
        );
        let back = Settings::from_map(out);
        let sets = |s: &Settings| s.rows.iter().map(|r| r.midi.clone()).collect::<Vec<_>>();
        assert_eq!(sets(&back), sets(&s));
        // Through the file this build writes, where every row says its set:
        // the three narrowed here, and every other row listening to
        // everything, which is what the legacy key's absence meant.
        let says_the_sets = |read: &Settings| {
            read.rows[..3].iter().map(|r| &r.midi).eq(s.rows[..3].iter().map(|r| &r.midi))
                && read.rows[3..].iter().all(|r| r.midi.is_everything())
        };
        assert!(says_the_sets(&Settings::from_map(s.to_map())), "format 2 lost a device set");

        // Through the JSON road too: the same text, and the same constraint.
        let json = Settings::from_json(&s.to_json());
        assert!(says_the_sets(&json), "the JSON road lost a device set");

        // A file with sets AND an unknown future key keeps both.
        let s2 = Settings::from_map(map_of(
            r#"{"channel_inputs": ["midi:Nord Stage"],
                "channel_midi_inputs": {"0": {"devices": ["Nord Stage"], "channel": 4}},
                "future_key": true}"#,
        ));
        assert_eq!(
            s2.rows[0].midi.devices,
            vec!["Nord Stage".to_owned()]
        );
        assert_eq!(s2.rows[0].midi.channel, Some(4));
        assert!(s2.extra.contains_key("future_key"));

        // And a desk reset takes them: a wiped desk that kept a device set
        // would be waiting to make the first MIDI track somebody binds deaf
        // to the keyboard in front of them.
        let mut wiped = s.clone();
        wiped.reset(ResetScope::Everything);
        assert!(wiped.rows.iter().all(|r| r.midi.is_everything()));
    }

    /// **A file written before this feature derives its device sets from the
    /// ports it named, and every old value goes on meaning what it meant.**
    ///
    /// `"midi:all"` could only ever have meant every port on every channel,
    /// and `"midi:<port>"` could only ever have named one port on every
    /// channel — the old grammar had no way to say anything else. So there is
    /// no migration arm and no version gate: a file with no
    /// `channel_midi_inputs` derives one at load whatever its stamp, which is
    /// also what makes a downgrade round-trip land right.
    #[test]
    fn an_old_file_derives_its_device_sets_from_the_ports_it_named() {
        let s = Settings::from_json(
            r#"{"settings_version": 21,
                "channel_kinds": [1, 1, 2, 0],
                "channel_inputs": ["midi:all", "midi:Keystation 88", "0+1", ""]}"#,
        );
        assert!(
            s.rows[0].midi.is_everything(),
            "\"midi:all\" stopped meaning every device on every channel"
        );
        assert_eq!(
            s.rows[1].midi.devices,
            vec!["Keystation 88".to_owned()],
            "the port an old file named was not carried into the set"
        );
        assert_eq!(
            s.rows[1].midi.channel, None,
            "an old file gained a channel filter it never asked for"
        );
        // The legacy strings are untouched, so an older build reading this
        // file back finds exactly what it wrote.
        assert_eq!(s.rows[1].input, "midi:Keystation 88");
        // And saving it writes the summary an older build understands.
        let text = s.to_json();
        assert!(
            text.contains("\"midi:Keystation 88\""),
            "the old one-device summary was not written back"
        );
    }

    /// **The bypassed bays round-trip, sit at the END of the map, and are
    /// absent until somebody switches something off.**
    ///
    /// The additive-key law, with one extra thing to prove: the ABSENCE of
    /// the key has to read as "everything is in circuit". The opposite
    /// default would open every session written before this existed with
    /// plugins silently switched off, which is a bug nobody would think to
    /// look for in a settings file.
    #[test]
    fn insert_bypass_round_trips_at_the_end_and_is_absent_until_one_is_made() {
        // The legacy writer's key; a format-2 file spells the bypassed bays
        // inside its `desk` (the round trip below).
        let legacy = |s: &Settings| s.to_map_as(crate::desk_format::Format::Legacy);
        assert!(!legacy(&Settings::default()).contains_key("insert_bypass"));
        let ids = crate::desk_legacy::identity_ids(crate::desk_lift::V32_CHANNELS);
        let bay = |seat: usize, b: usize| crate::desk_legacy::bay_at(&ids, seat, b).expect("a bay");
        assert!(
            Settings::default().bypass.is_empty(),
            "a fresh desk came up with a bay switched off"
        );

        let mut s = Settings::default();
        // Out of order and out of seat order, so the sorting is doing work.
        assert!(s.bypass.insert(bay(crate::desk_legacy::MASTER_EXTRA_SEAT, 1)));
        assert!(s.bypass.insert(bay(3, 2)));
        assert!(s.bypass.insert(bay(3, 0)));
        // Setting a bay that is already set changes nothing and says so.
        assert!(!s.bypass.insert(bay(3, 0)));
        let out = legacy(&s);
        assert_eq!(
            out.keys().last().map(String::as_str),
            Some("insert_bypass"),
            "insert_bypass is not the last of our own keys"
        );
        // The legacy file keeps its seats sorted, whatever order they
        // were flagged in.
        assert_eq!(
            BypassBays::from_json(out.get("insert_bypass").expect("written")).0,
            vec![(3, 0), (3, 2), (crate::desk_legacy::MASTER_EXTRA_SEAT, 1)],
            "the list was not written sorted"
        );
        let back = Settings::from_map(out);
        assert_eq!(back.bypass, s.bypass);
        assert_eq!(Settings::from_map(s.to_map()).bypass, s.bypass, "format 2 lost a bypass");

        // A file with bypasses AND an unknown future key keeps both, and a
        // malformed row is skipped rather than failing the list.
        let s2 = Settings::from_map(map_of(
            r#"{"insert_bypass": [{"seat": 5, "bay": 1},
                                  {"seat": 5, "bay": 1},
                                  {"seat": -2, "bay": 0},
                                  {"bay": 0}],
                "future_key": true}"#,
        ));
        assert!(s2.bypass.contains(&bay(5, 1)));
        assert_eq!(s2.bypass.len(), 1, "a bad row or a repeat got in");
        assert!(s2.extra.contains_key("future_key"));

        // And the desk reset takes them: a wiped desk keeping a flag would
        // be waiting to silence the first plugin loaded onto it.
        let mut wiped = s.clone();
        wiped.reset(ResetScope::Everything);
        assert!(wiped.bypass.is_empty());
    }

    #[test]
    fn window_geometry_keys_are_absent_until_something_is_placed() {
        // A fresh install must not gain a stored position of (0, 0), which
        // would pin the window to the top-left corner forever.
        let out = Settings::default().to_map();
        for key in ["window_x", "window_y"] {
            assert!(!out.contains_key(key), "{key} should be absent by default");
        }
        assert_eq!(out["teach_apply_all_keys"], Value::Bool(true));
    }

    #[test]
    fn window_geometry_round_trips_including_negative_coordinates() {
        // Negative coordinates are ordinary on a monitor left of the primary,
        // so they must survive rather than being treated as invalid.
        let s = Settings::from_map(map_of(
            r#"{"window_x": -1920, "window_y": -40,
                "teach_apply_all_keys": false}"#,
        ));
        assert_eq!(
            s.window_pos_for_use(),
            Some(egui::Pos2::new(-1920.0, -40.0))
        );
        assert!(!s.teach_apply_all_keys);

        let back = Settings::from_map(s.to_map());
        assert_eq!(back.window_pos_for_use(), s.window_pos_for_use());
        assert!(!back.teach_apply_all_keys);
    }

    /// **An older build's popout keys load, reach nothing, and ride along.**
    ///
    /// Nothing detaches any more and nothing here remembers where a popout
    /// window was, so the keys a build that could detach wrote are strangers
    /// to this one. They must not stop the file loading or disturb the keys
    /// around them, and they are kept in `extra` exactly as written, as
    /// every key this build does not know is. A file this build writes from
    /// scratch has none of them.
    #[test]
    fn an_older_builds_popout_keys_load_and_ride_along_unread() {
        let popout = [
            ("chord_window_detached", Value::Bool(true)),
            ("detached_chord_height", Value::from(180)),
            ("detached_chord_width", Value::from(640)),
            ("detached_chord_x", Value::from(-300)),
            ("detached_chord_y", Value::from(220)),
            ("fretboard_detached", Value::Bool(true)),
            ("fretboard_win_w", Value::from(880)),
            ("theory_detached", Value::Bool(true)),
            ("theory_win_h", Value::from(380)),
            ("recorder_detached", Value::Bool(true)),
            ("recorder_win_x", Value::from(40)),
        ];
        let mut file = map_of(r#"{"dark_mode": true, "window_x": 12}"#);
        for (key, value) in &popout {
            file.insert((*key).to_owned(), value.clone());
        }
        let s = Settings::from_map(file);
        assert!(s.dark_mode, "a key beside them stopped reading");
        assert_eq!(s.window_x, Some(12), "a key beside them stopped reading");
        for (key, value) in &popout {
            assert_eq!(s.extra.get(*key), Some(value), "{key} was not kept as written");
        }
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.extra, s.extra, "a save changed an older build's keys");
        let fresh = Settings::default().to_map();
        for (key, _) in &popout {
            assert!(!fresh.contains_key(*key), "this build still writes {key}");
        }
    }

    #[test]
    fn half_written_position_is_ignored_rather_than_half_applied() {
        let s = Settings::from_map(map_of(r#"{"window_x": 100}"#));
        assert_eq!(s.window_pos_for_use(), None);
    }

    #[test]
    fn clamping_keeps_a_window_reachable_and_tolerates_no_monitor() {
        let size = egui::Vec2::new(460.0, 150.0);
        let mon = Some(egui::Vec2::new(1920.0, 1080.0));
        // Off the right/bottom edge: pulled fully back on screen.
        assert_eq!(
            clamp_to_monitor(egui::Pos2::new(5000.0, 5000.0), size, mon),
            egui::Pos2::new(1460.0, 930.0)
        );
        // Negative: pulled to the origin.
        assert_eq!(
            clamp_to_monitor(egui::Pos2::new(-800.0, -600.0), size, mon),
            egui::Pos2::ZERO
        );
        // **And a window bigger than the screen comes down to it.** A size
        // remembered from a desktop arrives on a laptop in the same file;
        // clamping only the POSITION pins its corner on screen and lets the
        // rest hang off the bottom.
        let huge = egui::Vec2::new(3000.0, 2000.0);
        let fitted = clamp_size_to_monitor(huge, mon);
        assert!(fitted.x < mon.unwrap().x, "width not brought in: {fitted:?}");
        assert!(fitted.y < mon.unwrap().y, "height not brought in: {fitted:?}");
        // A window that already fits is not touched at all.
        let small = egui::Vec2::new(400.0, 300.0);
        assert_eq!(clamp_size_to_monitor(small, mon), small);
        // No monitor, no opinion.
        assert_eq!(clamp_size_to_monitor(huge, None), huge);
        // Already on screen: untouched.
        assert_eq!(
            clamp_to_monitor(egui::Pos2::new(100.0, 80.0), size, mon),
            egui::Pos2::new(100.0, 80.0)
        );
        // Unknown monitor: never clamp to a guess.
        assert_eq!(
            clamp_to_monitor(egui::Pos2::new(-800.0, -600.0), size, None),
            egui::Pos2::new(-800.0, -600.0)
        );
        // A window larger than the monitor still shows its top-left corner.
        assert_eq!(
            clamp_to_monitor(
                egui::Pos2::new(50.0, 50.0),
                egui::Vec2::new(4000.0, 4000.0),
                mon
            ),
            egui::Pos2::ZERO
        );
    }

    #[test]
    fn garbage_file_yields_defaults() {
        let dir = std::env::temp_dir().join(format!("tangent-settings-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wrong_typed_keys_fall_back_per_key() {
        let json = r#"{"dark_mode": "yes", "window_size_percent": 150}"#;
        let map = match serde_json::from_str::<Value>(json).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        let s = Settings::from_map(map);
        assert!(!s.dark_mode); // wrong type => default, which ships light on the theory surfaces
        assert_eq!(s.window_size_percent, 150);
    }
    /// **A migration's numbers are frozen, and this is what says so.**
    ///
    /// A migration describes a move between two shapes the app HAD. Both are
    /// history, so neither may be spelled with a constant that is still moving:
    /// reading today's `SLOTS` in a version-10 rule means the rule silently
    /// redefines itself the next time the desk changes shape, and a file
    /// written years ago gets shuffled by something that no longer describes
    /// anything.
    ///
    /// It nearly bit: `was < 11` computed the bus's insert slot as
    /// `Strip::Fx.index() * INSERTS`, and the desk is about to change shape.
    ///
    /// Written as "these numbers are what they were", not "these numbers equal
    /// today's constants" — the second would pass today and fail for the right
    /// reason at exactly the wrong moment.
    #[test]
    fn the_historical_migrations_do_not_read_todays_constants() {
        assert_eq!(V10_SLOTS, 5, "version 10 had five instrument slots");
        assert_eq!(V10_INPUTS, 4, "version 10 had four inputs");
        assert_eq!(V11_STRIPS, 12, "version 11 had twelve channels plus a master");
        assert_eq!(V11_INSERTS, 3, "version 11 had three bays");
        assert_eq!(V11_FX_INDEX, 11, "the effects bus was channel 11 at version 11");

        // And the move itself still does what it did: the one input keeps its
        // place, and everything after it shifts by the three that were added.
        assert_eq!(desk_channel_moved(0), 0, "slot 0 moved");
        assert_eq!(desk_channel_moved(V10_SLOTS), V10_SLOTS, "the one input moved");
        assert_eq!(
            desk_channel_moved(V10_SLOTS + 1),
            V10_SLOTS + V10_INPUTS,
            "the backing track did not land after the four inputs"
        );

        // The source itself, because a comment cannot be tested and this rule
        // is one somebody will break by reaching for the nearest constant.
        //
        // **By identifier, over every historical region**: the frozen
        // `migrate_*` steps and the pre-lanes pad move, `migrate_from`, and
        // `adopt_desk` (the lift half; `fold_v32_desk` is the one place that
        // may know this build's widths). Comments explain the frozen numbers
        // by naming the live ones, which is right in prose, so the search is
        // over CODE; and a frozen name such as `V12_CHANNELS` is its own
        // identifier, never a match for `CHANNELS`. The banned list is the
        // corpus's: every capacity constant the unlimited desk deletes.
        let src = include_str!("settings.rs");
        use crate::era_corpus::{banned_in, region};
        for (what, code, allow) in [
            (
                "the frozen migrate_* steps",
                region(src, "fn desk_channel_moved", "/// Recorder backgrounds this app shipped"),
                &[][..],
            ),
            // `recorder::VideoMode` and `recorder::Layout` are not desk shape.
            ("migrate_from", region(src, "    fn migrate_from(", "\n    }\n"), &["recorder"][..]),
            ("adopt_desk", region(src, "    fn adopt_desk(", "    fn fold_v32_desk("), &[][..]),
        ] {
            let read = banned_in(code, allow);
            assert!(
                read.is_empty(),
                "{what} reads the live {read:?}; freeze it beside `V10_SLOTS` or in `desk_lift`"
            );
        }
    }

    /// **A desk that SHRINKS must not eat the rows past its new end before the
    /// migration has seen them.**
    ///
    /// This is the trap the whole `LegacyDesk` staging exists for, and it is
    /// about to be sprung: the rework replaces five instrument slots and four
    /// inputs with eight general channels, so `STRIPS` goes from 12 to 11 and
    /// every desk array loses its last row.
    ///
    /// `from_map` read those arrays with `.take(STRIPS + 1)` against the LIVE
    /// constant and `shift_remove`d the key on the way past — so the rows over
    /// the new length were never read, and were not left in `extra` either. On
    /// the first launch of the new build, for every existing user, the master's
    /// colour, its name and its three insert plugins would have been dropped
    /// and the master handed whatever sat at the old index 11, which is the
    /// effects bus. The only copy is the file the next save overwrites.
    ///
    /// Written against a SYNTHETIC shrink rather than against today's numbers:
    /// the fault cannot be reproduced until `STRIPS` actually changes, and a
    /// test that waits for that is a test that fails on the commit that needed
    /// it. So this checks the property directly — everything the file held is
    /// visible to the migration, and the clamp happens after.
    #[test]
    fn a_shrinking_desk_reaches_the_migration_before_it_is_clamped() {
        use crate::recorder::INSERTS;
        use crate::desk_legacy::V32_STRIPS as STRIPS;

        // A file from a desk WIDER than this build's, by two channels — which
        // is the shape a v11 file has the moment `STRIPS` drops.
        let wide = STRIPS + 2;
        let colors: Vec<String> = (0..=wide).map(|i| (i % 27).to_string()).collect();
        let names: Vec<String> = (0..=wide).map(|i| format!("\"ch{i}\"")).collect();
        let inserts: Vec<String> = (0..(wide + 1) * INSERTS)
            .map(|i| format!("\"/x/p{i}.vst3\""))
            .collect();
        let json = format!(
            r#"{{"settings_version": {SETTINGS_VERSION},
                 "strip_colors_v2": [{}],
                 "strip_names": [{}],
                 "strip_inserts": [{}]}}"#,
            colors.join(","),
            names.join(","),
            inserts.join(",")
        );

        let s = Settings::from_json(&json);

        // What survives is this build's shape, taken from the FRONT — not a
        // window that slid because something was dropped early. The rows'
        // names are the rows' array (the specials' are theirs, W5), and
        // every legacy strip, rows and specials alike, holds what the file
        // put at its index.
        assert_eq!(
            s.rows.len(),
            crate::desk_lift::V32_CHANNELS,
            "the names were not clamped to this build's desk"
        );
        for i in 0..=STRIPS {
            let strip = crate::desk_legacy::strip_at_v32(i).expect("a legacy strip");
            assert_eq!(s.strip_name(strip), format!("ch{i}"), "strip {i} ({strip:?}) moved");
            assert_eq!(
                s.strip_paint(strip),
                (i % 27) as i64,
                "strip {i}'s ({strip:?}) colour moved"
            );
        }
        // The insert space carries the PAD seats past the master now, so
        // the clamp is wider than the strips — what matters is the FRONT
        // never slid.
        assert!(
            s.legacy_inserts().len() <= crate::desk_legacy::V32_INSERT_SPACE
        );
        for i in 0..((STRIPS + 1) * INSERTS).min(s.legacy_inserts().len()) {
            assert_eq!(s.legacy_inserts()[i], format!("/x/p{i}.vst3"), "bay {i} moved");
        }
    }

    /// And the staging never truncates BEFORE a migration that needs the rows.
    ///
    /// Reading the source, because the property is about an ordering that no
    /// value can witness once it has been lost: `from_map` must not clamp, and
    /// the clamp must be the last thing that happens.
    #[test]
    fn the_desk_is_clamped_after_the_migration_and_not_during_the_read() {
        let src = include_str!("settings.rs");
        let from_map = &src[src.find("fn from_map").expect("from_map")
            ..src.find("fn adopt_desk").expect("adopt_desk")];
        for banned in [
            "take(crate::recorder::STRIPS",
            "take((crate::recorder::STRIPS",
        ] {
            assert!(
                !from_map.contains(banned),
                "the read path clamps to today's desk with `{banned}`; stage it \
                 in `LegacyDesk` and clamp in `adopt_desk` instead"
            );
        }
        let order = from_map
            .find("migrate_from")
            .zip(from_map.find("adopt_desk"))
            .expect("both are called");
        assert!(
            order.0 < order.1,
            "the desk is clamped before the migration can move anything"
        );
    }

    /// **The split desk migrates whole: a working v11 desk sounds and looks
    /// the same on the v12 one.**
    ///
    /// The fixture is the hard case: two loaded slots (one with a full rack of
    /// three effects), the always-open input plus one extra, colours, names,
    /// sends and a muted input — nine old generals into eight channels, with
    /// the occupied ones taking the front seats.
    #[test]
    fn a_v11_desk_survives_the_split() {
        use crate::recorder::{Strip, INSERTS};
        // The insert rows are built by OLD INDEX rather than counted by hand:
        // 39 strings is exactly the shape a miscounted fixture silently
        // shifts, which is the fault the migration exists to prevent.
        let mut old_inserts = vec![String::new(); 13 * INSERTS];
        let put = |v: &mut Vec<String>, row: usize, bay: usize, p: &str| {
            v[row * INSERTS + bay] = p.to_owned();
        };
        put(&mut old_inserts, 0, 0, "/x/Pro-R 2.vst3"); // slot 0, full rack
        put(&mut old_inserts, 0, 1, "/x/Pro-Q 4.vst3");
        put(&mut old_inserts, 0, 2, "/x/Saturn 2.vst3");
        put(&mut old_inserts, 2, 0, "/x/Pro-C 3.vst3"); // slot 2, one effect
        put(&mut old_inserts, 9, 0, "/x/Pro-G.vst3"); // the backing track's
        put(&mut old_inserts, 12, 0, "/x/Pro-L 2.vst3"); // the master's
        let inserts_json = old_inserts
            .iter()
            .map(|p| format!("{p:?}"))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{
            "settings_version": 11,
            "plugin_slots": ["/x/Grand 8.vst3", null, "/x/Diva.vst3", null, null],
            "plugin_gains": [0.8, 1.0, 0.6, 1.0, 1.0],
            "input_gains": [0.9, 0.7, 1.0, 1.0],
            "record_extra_inputs": ["uid-4"],
            "strip_colors_v2": [3, 0, 7, 0, 0, 16, 21, 0, 0, 23, 0, 0, 5],
            "strip_names": ["Piano", "", "Lead", "", "", "Mic", "Amp", "", "", "", "", "", "Sum"],
            "strip_sends": [1.0, 1.0, 0.4, 1.0, 1.0, 0.0, 0.2, 0.0, 0.0, 0.1, 0.0, 0.5],
            "strip_muted": 32,
            "strip_inserts": [{inserts_json}]
        }}"#
        );
        let s = Settings::from_json(&json);

        // Occupancy: slot0, slot2, input0, input1 are occupied -> channels
        // 0..4. Unoccupied fill 4..8: slot1, slot3, slot4, input2; input3 is
        // the dropped ninth.
        let kinds = |rows: &[crate::desk_model::TrackRow]| rows.iter().map(|r| r.kind_byte()).collect::<Vec<_>>();
        assert_eq!(kinds(&s.rows[..4]), [1, 1, 2, 2], "the occupied four");
        // The channels the split itself left empty stay empty. Channel 7 is
        // the frozen v17 migration's business (it seats the drumpad there for
        // a pre-v17 file), so this split-focused test does not speak for it.
        assert!(
            kinds(&s.rows[4..7]).iter().all(|k| *k == 0) && kinds(&s.rows[8..]).iter().all(|k| *k == 0),
            "the split occupied a channel it should not have: {:?}",
            kinds(&s.rows[4..])
        );

        // Slot 0's instrument went to bay 1, its three effects kept two.
        let dense = s.legacy_inserts();
        let bays = |ch: usize| {
            let row = Strip::Channel(ch).index() * INSERTS;
            (dense[row].as_str(), dense[row + 1].as_str(), dense[row + 2].as_str())
        };
        assert_eq!(
            bays(0),
            ("/x/Grand 8.vst3", "/x/Pro-R 2.vst3", "/x/Pro-Q 4.vst3"),
            "channel 0 is not the piano with its first two effects"
        );
        assert_eq!(
            bays(1),
            ("/x/Diva.vst3", "/x/Pro-C 3.vst3", ""),
            "channel 1 is not the lead with its one effect"
        );
        // The slots are spent: the file's keys were consumed and nothing
        // writes them back.
        assert!(!s.to_json().contains("plugin_slots"), "the spent key was written back");

        // Gains followed their channels.
        assert!((s.rows[0].gain - 0.8).abs() < 1e-9, "the piano's fader moved");
        assert!((s.rows[1].gain - 0.6).abs() < 1e-9, "the lead's fader moved");
        assert!((s.rows[2].gain - 0.9).abs() < 1e-9, "input 1's fader moved");
        assert!((s.rows[3].gain - 0.7).abs() < 1e-9, "input 2's fader moved");

        // Colours and names followed too.
        assert_eq!(s.rows[0].color, 3, "the piano lost its colour");
        assert_eq!(s.rows[1].color, 7, "the lead lost its colour");
        assert_eq!(s.rows[2].color, 16, "the mic lost its teal");
        assert_eq!(s.rows[0].name, "Piano");
        assert_eq!(s.rows[1].name, "Lead");
        assert_eq!(s.rows[2].name, "Mic");
        assert_eq!(s.rows[3].name, "Amp");
        assert_eq!(
            s.strip_name(StripRef::Master), "Sum",
            "the master lost its name in the shrink - the LegacyDesk bug again"
        );

        // Sends: the piano's 1.0, the lead's 0.4. The track's 0.1 is
        // DROPPED with its strip — v13 retired BACKING — and lands nowhere.
        assert!((s.strip_send(StripRef::Row(0)) - 1.0).abs() < 1e-9);
        assert!((s.strip_send(StripRef::Row(1)) - 0.4).abs() < 1e-9);
        assert!(
            !(0..s.rows.len()).any(|n| (s.strip_send(StripRef::Row(n)) - 0.1).abs() < 1e-9),
            "the retired backing track's send leaked onto another strip"
        );
        // The click's send is DELETED, whatever the file said.
        // (Old click send was 0.0 here; the rule is structural: Strip::sends.)
        assert!(!Strip::Click.sends());

        // The muted input (old bit 5, input 0) is still the muted MIC, which
        // is channel 2 now.
        assert_eq!(
            s.word(|r| r.mute),
            1 << Strip::Channel(2).index(),
            "the mute followed the wrong channel"
        );

        // The master's rack survived the move down.
        assert_eq!(
            s.legacy_inserts()[crate::desk_legacy::V32_STRIPS * INSERTS].as_str(),
            "/x/Pro-L 2.vst3",
            "the master's limiter vanished"
        );
        // The track's own insert retires WITH the track — into no bay at all.
        assert!(
            !s.legacy_inserts().iter().any(|p| p == "/x/Pro-G.vst3"),
            "the retired backing track's gate leaked into another bay"
        );
        // And the master's rack is at the master's row, not a bay adrift.
        assert_eq!(
            s.legacy_inserts()[crate::desk_legacy::V32_STRIPS * INSERTS + 1].as_str(),
            "",
            "something leaked into the master's second bay"
        );

        // The click comes up AUTO. A stored zero is not a choice for a column
        // that never existed — and it no longer has to be, because the click
        // is dressed by whichever palette is in force rather than by a colour
        // baked into the defaults.
        assert_eq!(s.strip_paint(StripRef::Click), 0);
    }

    /// A v11 desk that never loaded a VST keeps making a sound: the DX7 is
    /// seeded into the first unused channel.
    #[test]
    fn a_desk_with_no_instruments_gets_the_dx7_seeded() {
        use crate::recorder::{Strip, INSERTS};
        let s = Settings::from_json(r#"{"settings_version": 11}"#);
        // Input 0 is always occupied -> channel 0, audio. The seed lands on
        // channel 1, the first unused.
        assert_eq!(s.rows[0].kind_byte(), 2);
        assert_eq!(s.rows[1].kind_byte(), 1, "nothing took the built-in");
        assert_eq!(
            s.legacy_inserts()[Strip::Channel(1).index() * INSERTS].as_str(),
            crate::dialogs::BUILTIN_PATH
        );
        assert!(
            (s.strip_send(StripRef::Row(1)) - 1.0).abs() < 1e-9,
            "the seeded instrument does not reach the reverb"
        );
    }

    /// **The seats are written as a whole head and a sparse tail, and the
    /// desk that comes back is the desk that went out.** A plugin in a pad
    /// rack and one on the far folder-extra seat both ride the tail; the
    /// head is exactly `HEAD_BAYS` long whatever is occupied; the tail is
    /// the file's own key and never a stranger in `extra`; and the file no
    /// longer carries thousands of `""`.
    #[test]
    fn the_seats_are_a_whole_head_and_a_sparse_tail() {
        let mut s = Settings::default();
        let far = 4149 * crate::recorder::INSERTS;
        let pad = 200;
        s.set_legacy_insert(far, &"/x/Brusfri.vst3".to_owned());
        s.set_legacy_insert(pad, &"/x/PadComp.vst3".to_owned());
        s.set_legacy_insert(5 * crate::recorder::INSERTS, &"/x/Channel5.vst3".to_owned());
        // The legacy writer's shape, which every file before format 2 holds
        // and the legacy reader still takes; the round trip below is through
        // the file this build writes.
        let map = s.to_map_as(crate::desk_format::Format::Legacy);
        let head = map.get("strip_inserts").and_then(Value::as_array).expect("the head");
        assert_eq!(head.len(), crate::arrangement::HEAD_BAYS, "the head is not written whole");
        assert_eq!(head[5 * crate::recorder::INSERTS], Value::String("/x/Channel5.vst3".into()));
        let tail = map.get("strip_inserts_tail").and_then(Value::as_object).expect("a tail");
        assert_eq!(
            tail.keys().cloned().collect::<Vec<_>>(),
            vec![pad.to_string(), far.to_string()],
            "the tail is not the far seats in order"
        );
        let text = s.to_json();
        assert!(text.matches("\"\"").count() < 400, "thousands of empties again: {}", text.len());

        let back = Settings::from_json(&text);
        assert_eq!(back.legacy_inserts(), s.legacy_inserts(), "the desk moved through the file");
        assert!(!back.extra.contains_key("strip_inserts_tail"), "the tail became a stranger");
        assert_eq!(back.legacy_inserts().len(), crate::desk_legacy::V32_INSERT_SPACE);

        let legacy = serde_json::to_string(&Value::Object(map)).expect("json");
        assert_eq!(Settings::from_json(&legacy).legacy_inserts(), s.legacy_inserts(), "the legacy shape read differently");

        // A desk with nothing past the head writes no tail at all.
        let plain = Settings::default();
        assert!(
            !plain.to_map_as(crate::desk_format::Format::Legacy).contains_key("strip_inserts_tail"),
            "an empty tail was written"
        );
        assert_eq!(Settings::from_json(&plain.to_json()).legacy_inserts(), plain.legacy_inserts());
    }

    /// **An older build's array and this build's tail meet on the dense
    /// desk, and the array wins where it speaks.** The file an older build
    /// saves after reading a 21: its trailing-trimmed array, and the tail it
    /// carried through as a key it did not know.
    #[test]
    fn an_older_builds_array_and_the_tail_meet_on_the_dense_desk() {
        use crate::recorder::INSERTS;
        let json = serde_json::json!({
            "settings_version": 20,
            "strip_inserts": ["/x/A.vst3", "", "", "/x/B.vst3"],
            "strip_inserts_tail": {
                "3": "/x/Stale.vst3",
                "200": "/x/PadComp.vst3",
                "12447": "/x/Brusfri.vst3",
                "9000": "",
                "x": "/x/Nowhere.vst3",
                "99999999": "/x/PastTheMap.vst3"
            }
        })
        .to_string();
        let s = Settings::from_json(&json);
        assert_eq!(s.legacy_inserts()[0], "/x/A.vst3");
        assert_eq!(s.legacy_inserts()[3], "/x/B.vst3", "the tail's stale copy beat the array");
        assert_eq!(s.legacy_inserts()[200], "/x/PadComp.vst3", "a pad-rack seat did not land");
        assert_eq!(s.legacy_inserts()[4149 * INSERTS], "/x/Brusfri.vst3", "the far seat did not land");
        assert!(s.legacy_inserts()[9000].is_empty(), "an empty path made a seat");
        assert_eq!(s.legacy_inserts().len(), crate::desk_legacy::V32_INSERT_SPACE, "a seat past the map grew it");
        assert!(!s.extra.contains_key("strip_inserts_tail"));
    }

    /// **The v17 drumpad seat survives a staged desk.** Every real file
    /// carries `strip_inserts`, which stages into `LegacyDesk` and REPLACES
    /// `self.legacy_inserts()` at adoption — so the migration's seat, written
    /// on `self`, was thrown away: upgraders got a MIDI-all channel 8 with
    /// three empty bays and nothing to play.
    #[test]
    fn v17_drumpad_seat_survives_a_staged_desk() {
        use crate::recorder::INSERTS;
        let json = serde_json::json!({
            "settings_version": 16,
            "strip_inserts": vec![""; 84],
            "channel_kinds": [0, 0, 0, 0, 0, 0, 0, 0],
        })
        .to_string();
        let s = Settings::from_json(&json);
        assert_eq!(s.rows[7].kind_byte(), 1, "track 8 did not become MIDI");
        assert_eq!(s.rows[7].input, "midi:all");
        assert_eq!(
            s.legacy_inserts()[7 * INSERTS].as_str(),
            crate::dialogs::DRUMPAD_PATH,
            "the drumpad seat was clobbered by the staged desk"
        );
    }

    /// **Pre-badge icons derive from the FILE's desk, not the default.**
    /// The derivation used to run before `adopt_desk`, when
    /// `strip_inserts` still held the default — a drum badge landed on
    /// whatever the file kept on channel 2, and the file's real drumpad
    /// channel went unbadged.
    #[test]
    fn pre_badge_icons_derive_from_the_files_own_desk() {
        use crate::recorder::INSERTS;
        let mut inserts = vec![String::new(); 84];
        inserts[INSERTS] = "/x/Grand 8.vst3".to_owned();
        inserts[7 * INSERTS] = crate::dialogs::DRUMPAD_PATH.to_owned();
        let json = serde_json::json!({
            "settings_version": 19,
            "strip_inserts": inserts,
        })
        .to_string();
        let s = Settings::from_json(&json);
        assert_eq!(s.rows[1].icon, 0, "the piano wears a drum badge");
        assert_eq!(s.rows[7].icon, 1, "the drumpad lost its badge");
    }

    /// **A first launch opens on the system's own everything, and AUTO.**
    ///
    /// The owner: "the setup options should default to system and auto
    /// render ahead". Four separate fields spell "system" four different
    /// ways in this file - an empty string, a `None`, and two zeroes that
    /// each mean "whatever the device says" - so the rule is easy to break
    /// one field at a time and impossible to see broken by reading any one
    /// of them. Asserted together, in the words the Setup dialog uses.
    ///
    /// Render ahead is the one that actually moved: it defaulted to OFF
    /// while the feature was new, and a negative is the AUTO sentinel the
    /// engine resolves per callback.
    #[test]
    fn a_first_launch_is_system_everything_and_auto_render_ahead() {
        let s = Settings::default();
        assert_eq!(s.audio_system(), None, "the audio system is not the platform's");
        assert_eq!(s.record_audio_device, None, "the input device is not the system's");
        assert_eq!(s.buffer_frames(), None, "the buffer is not the device's own");
        assert_eq!(s.sample_rate(), None, "the rate is not the device's own");
        assert!(
            s.render_ahead_ms < 0.0,
            "render ahead is not AUTO: {}",
            s.render_ahead_ms
        );
        // And the sentinel survives a round trip through the file, which is
        // the half a default can quietly lose: the clamp on the way in reads
        // any negative as auto and must not flatten it to zero.
        let back = Settings::from_json(&serde_json::to_string(&s.to_map()).expect("to_json"));
        assert!(
            back.render_ahead_ms < 0.0,
            "auto did not survive a save and load: {}",
            back.render_ahead_ms
        );
    }

    /// **Unknown keys keep the FILE's order.** `settings_version` sits
    /// right before the extras in a file this build wrote, and removing it
    /// with `remove` (= swap_remove under preserve_order) rotated the last
    /// extra into its slot on every single load.
    #[test]
    fn extras_keep_their_file_order_past_the_version_stamp() {
        let s = Settings::from_json(
            r#"{"settings_version": 19, "zz_future_a": 1, "zz_future_b": 2, "zz_future_c": 3}"#,
        );
        let keys: Vec<&str> = s.extra.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            ["zz_future_a", "zz_future_b", "zz_future_c"],
            "removing the version stamp shuffled the preserved extras"
        );
    }
}

/// **settings_save**: what one settings save costs — `to_map`, the pretty
/// print, the bytes — and the read back. Ignored; run in RELEASE with
/// `--ignored --nocapture`. Here rather than in `perf_fixtures` because
/// `to_map` and `load_from` are private, as they should be.
#[cfg(test)]
mod perf_probe {
    use super::*;
    use crate::perf_fixtures::{per_call, say};

    #[test]
    #[ignore]
    fn perf_settings_save() {
        println!(
            "settings_save [{}]: Settings::default().to_map() + to_string_pretty, and load_from",
            crate::perf_fixtures::build()
        );
        let s = Settings::default();
        let map_t = per_call(50, || {
            std::hint::black_box(s.to_map());
        });
        say("settings", "-", "to_map()", map_t, true);
        let map = s.to_map();
        let pretty_t = per_call(50, || {
            std::hint::black_box(
                serde_json::to_string_pretty(&Value::Object(map.clone())).expect("json"),
            );
        });
        say("settings", "-", "to_string_pretty (incl. map clone)", pretty_t, true);
        let text = serde_json::to_string_pretty(&Value::Object(map.clone())).expect("json");
        println!(
            "settings     -   settings.json = {} bytes ({:.1} KB), {} top-level keys, strip_inserts {} entries",
            text.len(),
            text.len() as f64 / 1024.0,
            map.len(),
            s.legacy_inserts().len()
        );
        let dir = crate::perf_fixtures::scratch("settings");
        let path = dir.join("settings.json");
        let save_t = per_call(20, || s.save_to(&path));
        say("settings", "-", "save_to (map + pretty + write + rename)", save_t, true);
        let load_t = per_call(20, || {
            std::hint::black_box(Settings::load_from(&path));
        });
        say("settings", "-", "load_from (read + parse + from_map)", load_t, true);
        let back = Settings::load_from(&path);
        assert_eq!(back.to_json(), s.to_json(), "the save did not round trip");

        // **The owner's desk**: fifteen occupied seats, one of them at
        // 4149 — a folder-extra rack — which is what defeated the old
        // trailing trim and made every settings write carry 12,448 seats.
        let mut owner = Settings::default();
        for (bay, path) in [
            (6usize, "/Library/Audio/Plug-Ins/VST3/Pro-Q 3.vst3"),
            (9, "/Library/Audio/Plug-Ins/VST3/Rhodes Anthology.vst3"),
            (15, "/Library/Audio/Plug-Ins/VST3/Reverb.vst3"),
            (21, "/Library/Audio/Plug-Ins/VST3/Compressor.vst3"),
            (30, "/Library/Audio/Plug-Ins/VST3/Delay.vst3"),
            (45, "/Library/Audio/Plug-Ins/VST3/Chorus.vst3"),
            (200, "/Library/Audio/Plug-Ins/VST3/PadComp.vst3"),
            (4149 * crate::recorder::INSERTS, "/Library/Audio/Plug-Ins/VST3/Brusfri.vst3"),
        ] {
            owner.set_legacy_insert(bay, path);
        }
        let text = owner.to_json();
        let seats = owner
            .to_map()
            .get("strip_inserts")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        println!(
            "settings     -   the owner's desk: settings.json = {} bytes ({:.1} KB), strip_inserts array {} entries, {} lines of \"\"",
            text.len(),
            text.len() as f64 / 1024.0,
            seats,
            text.lines().filter(|l| l.trim() == "\"\"," || l.trim() == "\"\"").count()
        );
        let save_o = per_call(20, || owner.save_to(&path));
        say("settings", "-", "the owner's desk: save_to", save_o, true);
        let load_o = per_call(20, || {
            std::hint::black_box(Settings::load_from(&path));
        });
        say("settings", "-", "the owner's desk: load_from", load_o, true);
        assert_eq!(
            Settings::load_from(&path).legacy_inserts(),
            owner.legacy_inserts(),
            "the owner's desk did not round trip"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// **Format 2 on the settings file's own road** (W3-persist-v23-v8): the
/// backups and the shelf marker that must exist before the first format-2
/// write, and the refused desk kept beside the file. Every path is a temp
/// folder of the test's own; the format-2 writer is reached through
/// `save_to_as`, never by flipping `WRITE_V8`.
#[cfg(test)]
mod format2_tests {
    use super::*;
    use crate::desk_format::Format;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tangent-w3-settings-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn fixture(name: &str) -> &'static str {
        crate::era_corpus::SETTINGS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| *t)
            .expect("fixture")
    }

    /// **The backup and the shelf marker land before the settings file
    /// changes**: with the settings write made to fail (its temp name is a
    /// folder), the file is untouched and both already stand, the marker
    /// naming the shuffle set the legacy load raised. The next write lands
    /// format 2 and leaves both alone.
    #[test]
    fn the_backup_and_the_pending_marker_come_before_the_first_format_2_write() {
        let dir = scratch("pending");
        let path = dir.join("settings.json");
        let text = fixture("settings-v19.json");
        std::fs::write(&path, text).expect("fixture");
        let s = Settings::load_report(&path).expect("reads");
        let want: Vec<&str> = s.shelf_shuffles().names();
        assert!(!want.is_empty(), "the fixture raises no shuffle; pick one that does");
        std::fs::create_dir_all(path.with_extension("json.tmp")).expect("a blocking folder");
        s.save_to_as(&path, Format::V2);
        assert_eq!(std::fs::read_to_string(&path).expect("file"), text, "the settings changed first");
        assert_eq!(
            std::fs::read_to_string(dir.join(SETTINGS_BACKUP_NAME)).expect("backup"),
            text,
            "the backup is not the legacy file"
        );
        let marker: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(SHELF_PENDING_NAME)).expect("marker"))
                .expect("json");
        assert_eq!(marker["shuffles"], serde_json::json!(want), "the marker names another set");
        assert_eq!(marker["settings_version"], 19);

        std::fs::remove_dir_all(path.with_extension("json.tmp")).expect("unblock");
        s.save_to_as(&path, Format::V2);
        let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("file")).expect("json");
        assert!(crate::desk_format::is_format2(&on_disk["desk"]), "the write did not land");
        // A second format-2 write makes no backup and no marker: the
        // conversion's source set is the FIRST load's, and a load of the
        // format-2 file raises none.
        std::fs::write(dir.join(SETTINGS_BACKUP_NAME), "kept").expect("sentinel");
        std::fs::write(dir.join(SHELF_PENDING_NAME), "kept").expect("sentinel");
        let again = Settings::load_report(&path).expect("reads");
        assert!(again.shelf_shuffles().is_empty(), "a format-2 file raised a shuffle");
        again.save_to_as(&path, Format::V2);
        assert_eq!(std::fs::read_to_string(dir.join(SETTINGS_BACKUP_NAME)).expect("b"), "kept");
        assert_eq!(std::fs::read_to_string(dir.join(SHELF_PENDING_NAME)).expect("m"), "kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **No marker once the conversion has run**, and none from a legacy
    /// write: a pstate file deleted after the conversion must never come
    /// back, and the legacy writer has no format-2 side effect at all.
    #[test]
    fn the_marker_is_written_only_before_a_conversion_and_only_by_format_2() {
        let dir = scratch("done");
        let path = dir.join("settings.json");
        std::fs::write(&path, fixture("settings-v19.json")).expect("fixture");
        let s = Settings::load_report(&path).expect("reads");
        s.save_to_as(&path, Format::Legacy);
        assert!(!dir.join(SHELF_PENDING_NAME).exists() && !dir.join(SETTINGS_BACKUP_NAME).exists());
        std::fs::write(dir.join(SHELF_DONE_NAME), "").expect("done");
        s.save_to_as(&path, Format::V2);
        assert!(!dir.join(SHELF_PENDING_NAME).exists(), "a marker after the conversion ran");
        assert!(dir.join(SETTINGS_BACKUP_NAME).exists(), "the backup is not the conversion's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A refused desk costs the desk and nothing else** on the file road:
    /// every other setting is kept, the default desk stands, the raw desk
    /// is kept as `settings.desk-refused.json` (the next free name when one
    /// already stands), a notice says so, and the file is never set aside
    /// as unreadable.
    #[test]
    fn a_refused_settings_desk_keeps_every_other_setting() {
        let dir = scratch("refused");
        let path = dir.join("settings.json");
        let s = Settings::from_json(fixture("settings-v22.json"));
        let mut v = Value::Object(s.to_map_as(Format::V2));
        let first = v["desk"]["rows"][0]["id"].clone();
        v["desk"]["rows"][1]["id"] = first;
        v["theme_name"] = Value::from("Kept Theme");
        v["dark_mode"] = Value::from(true);
        std::fs::write(&path, serde_json::to_string_pretty(&v).expect("json")).expect("file");
        std::fs::write(dir.join(DESK_REFUSED_NAME), "an earlier one").expect("taken");
        let mut read = Settings::load_report(&path).expect("the file reads");
        read.keep_refused_desk(&path);
        assert!(read.unreadable.is_none(), "a refused desk cost the file");
        assert_eq!(read.theme_name, "Kept Theme");
        assert!(read.dark_mode);
        let fresh = Settings::default();
        assert_eq!(read.legacy_inserts(), fresh.legacy_inserts(), "the desk is not the default desk");
        assert!(read.rows.iter().map(|r| r.kind).eq(fresh.rows.iter().map(|r| r.kind)));
        let side = dir.join("settings.desk-refused-2.json");
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(&side).expect("side file")).expect("json");
        assert_eq!(kept, v["desk"], "the side file is not the refused desk");
        assert_eq!(std::fs::read_to_string(dir.join(DESK_REFUSED_NAME)).expect("old"), "an earlier one");
        let notice = read.desk_notice.expect("no notice");
        assert!(notice.contains("settings.desk-refused-2.json") && !notice.contains('\u{2014}'), "{notice}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The rows' ids ride a format-2 settings file**: a permuted, minted
    /// desk reads back with every id on its row and the counter kept. A
    /// legacy file cannot say them, so it reads back as the identity desk.
    #[test]
    fn track_ids_ride_a_format_2_settings_file() {
        let mut s = Settings::default();
        let (a, b) = (s.rows[0].id, s.rows[3].id);
        (s.rows[0].id, s.rows[3].id) = (b, a);
        s.rows[5].id = crate::desk_id::TrackId(40);
        s.next_track_id = 41;
        let back = Settings::from_json(&Value::Object(s.to_map_as(Format::V2)).to_string());
        assert_eq!(back.desk_ids(), s.desk_ids());
        assert_eq!(back.next_track_id, 41);
        let legacy = Settings::from_json(&Value::Object(s.to_map_as(Format::Legacy)).to_string());
        assert_eq!(legacy.desk_ids(), crate::desk_legacy::identity_ids(crate::desk_lift::V32_CHANNELS));
    }

    /// **Reset Desk empties every row in place, and an emptied row is a new
    /// track** (design 3): it wears an id minted past every id the session
    /// held, never the identity id a reorder may have put on another row,
    /// and the counter keeps rising.
    #[test]
    fn a_reset_desk_mints_fresh_ids_and_hands_none_back() {
        use crate::desk_id::TrackId;
        let mut s = Settings::default();
        let (a, b) = (s.rows[0].id, s.rows[3].id);
        (s.rows[0].id, s.rows[3].id) = (b, a);
        s.rows[5].id = TrackId(32);
        s.rows[6].id = TrackId(33);
        s.next_track_id = 34;
        let held: std::collections::BTreeSet<TrackId> =
            s.desk_ids().into_iter().chain([TrackId(5), TrackId(6)]).collect();
        s.reset(ResetScope::Desk);
        let fresh: std::collections::BTreeSet<TrackId> = s.desk_ids().into_iter().collect();
        assert_eq!(fresh.len(), crate::desk_lift::V32_CHANNELS, "two reset rows share an id");
        assert!(fresh.is_disjoint(&held), "a reset row took back an id the session held");
        assert!(s.rows.iter().all(|r| u64::from(r.id.0) >= 34));
        assert_eq!(s.next_track_id, 34 + crate::desk_lift::V32_CHANNELS as u64);
    }

    /// **A short format-2 desk reads as exactly its own rows, at a spent
    /// counter too** (W6: the desk is the list of rows that exist). One row
    /// at `t4294967295` raises the counter past the u32 space; the rows the
    /// reader used to pad to thirty-two all wore that row's own id once. Now
    /// nothing is padded, so no row is handed an id at all: the file's four
    /// keep theirs, and the document reads the same four.
    #[test]
    fn a_short_desk_at_a_spent_counter_reads_as_its_own_rows() {
        use crate::desk_id::TrackId;
        let mut v = Value::Object(Settings::default().to_map_as(Format::V2));
        let rows = v["desk"]["rows"].as_array_mut().expect("rows");
        rows.truncate(4);
        for (row, id) in rows.iter_mut().zip([u64::from(u32::MAX), 40, 41, 0]) {
            row["id"] = Value::from(id);
        }
        v["desk"]["next_id"] = Value::from(5_000_000_000u64);
        let back = Settings::from_json(&v.to_string());
        assert_eq!(back.desk_ids(), [TrackId(u32::MAX), TrackId(40), TrackId(41), TrackId(0)]);
        assert_eq!(back.next_track_id, 5_000_000_000, "the counter was not kept");
        // And the same desk as a document's.
        let mut doc = Map::new();
        doc.insert("desk".into(), v["desk"].clone());
        let a = crate::arrangement::Arrangement::from_json(&Value::Object(doc).to_string());
        assert_eq!(a.desk.expect("a desk").row_ids(), back.desk_ids(), "the document read other rows");
    }

    /// **Sixty-five routes read as sixty-five.** The read stopped at the
    /// gesture's cap and the next save cut the rest out of the file.
    #[test]
    fn every_route_in_a_file_is_read() {
        let routes: Vec<Value> = (0..65)
            .map(|i| serde_json::json!({"from": i % 32, "kind": "hardware", "first": i, "stereo": false, "gain": 1.0}))
            .collect();
        let s = Settings::from_json(&serde_json::json!({"routes": routes}).to_string());
        assert_eq!(s.routes.0.len(), 65);
        let back = Settings::from_json(&s.to_json());
        assert_eq!(back.routes.0.len(), 65, "a save cut the routes past the cap");
    }
}
