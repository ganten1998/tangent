//! **The Melody window's place in the app**: which surface it is on, what it
//! is shown of the song, and what is done with what it asks for. The window
//! itself is `melody_panel.rs`, which knows none of this.
//!
//! A child of `app`, in a file of its own, so it reaches the app's private
//! roads and the app's own file holds only the calls.
//!
//! It is always a window of its own where one is allowed (`detached`), and in
//! fullscreen and reader mode a panel over the whole canvas. There is no chip
//! to choose by: a face opens in a window, and this is Melody's.

use super::*;
use crate::desk_id::{Node, SeatBay, TrackId};
use crate::melody;
use crate::melody_panel::{self as panel, Ask, Dress, Frame, Panel, Prefs, Song, Track};
use tangent_melody::model::GridSnap;

/// The window's name in egui's memory.
pub(super) const MELODY_WINDOW: &str = "melody";

/// The colours tracks nobody has painted take, one after another, so two of
/// them overlaid are two colours. The first is the desk's own green, which is
/// what an unpainted track's clips wear on the timeline.
const UNPAINTED: [usize; 5] = [20, 8, 26, 17, 23];
const DESK_GREEN: egui::Color32 = egui::Color32::from_rgb(0x2E, 0x6B, 0x46);

/// **Everything the app keeps for the window**, in one field of its own.
#[derive(Default)]
pub(super) struct MelodyUi {
    /// The window, while it is open.
    panel: Option<Panel>,
    /// In a window of its own this frame, decided once at the frame's start
    /// (`settle_melody_surface`).
    windowed: bool,
    /// Which surface it stood on last frame; `None` while closed.
    was_windowed: Option<bool>,
    /// Bring it to the front on its next pass.
    raise: bool,
    click_anchor: Option<(f64, Pos2)>,
    /// The note held in it this frame, for the host to sound. Taken away at
    /// the start of every frame and said again by the window as it draws, so
    /// a window that is gone, or was not drawn, holds nothing.
    held: Option<melody::Held>,
    /// What the host made of it.
    sounding: melody::Sounding,
    /// Where the canvas panel drew last frame.
    rect: Option<Rect>,
    /// Where the window's body did, in its own points.
    #[cfg(test)]
    window_rect: Option<Rect>,
}

impl TangentApp {
    /// **A Melody's chip pressed**: its window, on this track. Open already,
    /// it turns to the track and comes to the front. Answers whether the bay
    /// was one: on the master there is no clip to edit, and a word says so.
    pub(super) fn open_melody(&mut self, sb: SeatBay) -> bool {
        if self.plugin(sb) != Some(melody::UNIT) {
            return false;
        }
        let Node::Track(track) = sb.seat.node else {
            self.notify(crate::notify::Kind::Info, "Melody edits the audio clips on a track. There are none on the master.");
            return true;
        };
        self.melody_ui.raise = true;
        if self.with_melody(|p, song| p.go_to(track, song)).is_none() {
            let (prefs, song) = (self.melody_prefs(), self.melody_song());
            let p = Panel::open(track, prefs, &song.view(self, prefs.dark));
            self.melody_ui.panel = Some(p);
        }
        true
    }

    /// Put it away, keeping what a gesture still in the hand had done.
    pub(super) fn close_melody(&mut self) {
        let last = self.with_melody(|p, song| p.close(song)).flatten();
        self.melody_answers(last.into_iter().collect());
        self.melody_ui = MelodyUi::default();
    }

    /// It is open and drawn in the canvas: what the main window's surfaces
    /// under it stand down for.
    pub(super) fn melody_on_canvas(&self) -> bool {
        self.melody_ui.panel.is_some() && !self.melody_ui.windowed
    }

    /// Where it is on the canvas.
    pub(super) fn melody_rect(&self) -> Option<Rect> {
        self.melody_ui.rect.filter(|_| self.melody_on_canvas())
    }

    /// It is open in a window of its own.
    pub(super) fn melody_windowed(&self) -> bool {
        self.melody_ui.panel.is_some() && self.melody_ui.windowed
    }

    /// A field of its is being typed into.
    pub(super) fn melody_typing(&self) -> bool {
        self.melody_ui.panel.as_ref().is_some_and(|p| p.typing)
    }

    /// Whether the canvas panel has the pointer: over it, or in the middle of
    /// a gesture that began on it. The drumpad's rule (`drumpad_owns`).
    pub(super) fn melody_owns(&self, pointer: Option<Pos2>) -> bool {
        self.melody_on_canvas()
            && (self.melody_ui.panel.as_ref().is_some_and(Panel::busy)
                || pointer.zip(self.melody_ui.rect).is_some_and(|(p, r)| r.contains(p)))
    }

    /// **The note somebody is holding down in the window**, as of this frame,
    /// `None` for none: a level for the host to agree with once a frame, after
    /// the window has drawn. It makes no undo moment and changes nothing.
    pub fn melody_hold(&self) -> Option<&melody::Held> {
        self.melody_ui.held.as_ref()
    }

    /// What came of it. Answers whether the window has something to redraw.
    pub fn set_melody_sounding(&mut self, sounding: melody::Sounding) -> bool {
        let news = self.melody_ui.panel.is_some() && self.melody_ui.sounding != sounding;
        self.melody_ui.sounding = sounding;
        news
    }

    /// What this machine remembers of the window.
    fn melody_prefs(&self) -> Prefs {
        let s = &self.settings;
        Prefs {
            stacked: s.melody_stacked,
            snap: s.melody_snap,
            grid: GridSnap { exp: s.melody_grid_exp.clamp(-7, 3) as i8, triplet: s.melody_triplet, swing_pct: s.melody_swing_pct / 100.0 },
            dark: s.melody_dark,
            across_s: s.melody_across_s,
        }
    }

    /// Remember what the hand changed of them.
    fn melody_keep_prefs(&mut self) {
        let Some(p) = self.melody_ui.panel.as_ref().map(|p| p.prefs).filter(|p| *p != self.melody_prefs()) else { return };
        let s = &mut self.settings;
        (s.melody_stacked, s.melody_snap, s.melody_dark) = (p.stacked, p.snap, p.dark);
        (s.melody_grid_exp, s.melody_triplet) = (i64::from(p.grid.exp), p.grid.triplet);
        s.melody_swing_pct = (p.grid.swing_pct * 1000.0).round() / 10.0;
        s.melody_across_s = p.across_s;
        self.save_settings_soon();
    }

    /// The parts of the song that have to be put together for the window. The
    /// rest it borrows.
    fn melody_song(&self) -> MelodySong {
        let live = melody::live(self.plugins(), &self.out_of_circuit());
        let seated: std::collections::BTreeSet<TrackId> = self
            .plugins()
            .iter()
            .filter(|(_, unit)| unit.as_str() == melody::UNIT)
            .filter_map(|(bay, _)| bay.seat.node.track())
            .collect();
        let mut lanes: Vec<(usize, TrackId)> = seated.into_iter().filter_map(|id| Some((self.row_of(id)?, id))).collect();
        lanes.sort_unstable();
        let mut unpainted = 0;
        let tracks = lanes
            .into_iter()
            .map(|(lane, id)| Track {
                id,
                lane,
                name: self.channel_display_name(lane).to_owned(),
                color: match self.strip_color(recorder::StripRef::Row(lane)) {
                    0 => {
                        unpainted += 1;
                        if unpainted == 1 { DESK_GREEN } else { strip_ink(UNPAINTED[(unpainted - 2) % UNPAINTED.len()]) }
                    }
                    n => strip_ink(n),
                },
                frozen: self.lane_frozen(lane).is_some(),
                live: live.contains(&id),
            })
            .collect();
        MelodySong { tracks, tempo: self.live_tempo_map(), meter: self.live_meter_map() }
    }

    /// Run something on the open window with the song beside it.
    fn with_melody<R>(&mut self, f: impl FnOnce(&mut Panel, &Song<'_>) -> R) -> Option<R> {
        let mut p = self.melody_ui.panel.take()?;
        let (song, dark) = (self.melody_song(), p.prefs.dark);
        let out = f(&mut p, &song.view(self, dark));
        self.melody_ui.panel = Some(p);
        Some(out)
    }

    /// **Do what the window asked for.** One write is one undo moment, however
    /// many clips it is of, and every clip goes through `melody::set_edits`.
    fn melody_answers(&mut self, asks: Vec<Ask>) {
        for ask in asks {
            match ask {
                Ask::Write { clips, macros } => {
                    for (id, edits) in &clips {
                        if let Some(c) = self.arrangement.clips.iter_mut().find(|c| c.id == *id) {
                            melody::set_edits(c, edits.as_ref());
                        }
                    }
                    if let Some((track, m)) = macros {
                        let mut doc = melody::doc(&self.arrangement);
                        doc.tracks.insert(track.to_string(), m);
                        melody::set_doc(&mut self.arrangement, &doc);
                    }
                    self.arr_save_edits();
                }
                Ask::Locate(t) => self.request_recorder(recorder::RecorderRequest::Locate(t)),
                Ask::Close => self.close_melody(),
                // Only the window's own pass can move the window, and it has.
                Ask::Carry => {}
            }
        }
    }

    /// **Which surface it is on this frame**, decided once, before either
    /// draws or reads: a window wherever one is allowed, else the canvas. A
    /// gesture that was on the surface it left is let go there.
    ///
    /// And the canvas panel's keys, taken here, before anything else reads the
    /// keyboard: the desk's own keys are read before any panel is drawn, and
    /// among them G is the timeline's magnet and J is reader mode.
    pub(super) fn settle_melody_surface(&mut self, ctx: &egui::Context) {
        self.melody_ui.held = None;
        if self.melody_ui.panel.is_none() {
            return;
        }
        self.melody_ui.windowed = crate::detached::allowed(ctx, self.caps, self.reader_mode());
        let windowed = self.melody_ui.windowed;
        if self.melody_ui.was_windowed.replace(windowed).is_some_and(|was| was != windowed) {
            let last = self.with_melody(|p, song| p.close(song)).flatten();
            self.melody_answers(last.into_iter().collect());
        }
        if windowed || self.keys_are_elsewhere(ctx) || self.menu_state.is_some() || self.text_entry_active() {
            return;
        }
        let asks = self.with_melody(|p, song| {
            let acts = p.take_acts(ctx);
            p.act(ctx, song, &acts)
        });
        self.melody_answers(asks.unwrap_or_default());
    }

    /// **Draw it and read it**, on whichever surface it is: called where the
    /// other panels that have two are drawn.
    pub(super) fn draw_melody(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        self.melody_ui.rect = None;
        // A release can be one nobody hears, as in a native drag or under the
        // cover of a long job, and a note would go on without a hand on it.
        if self.hand_is_provably_up() {
            if let Some(p) = self.melody_ui.panel.as_mut() {
                p.no_button_is_down();
            }
        }
        if self.melody_windowed() {
            self.show_melody_window(ctx);
        } else if self.melody_on_canvas() {
            let whole = ui.max_rect();
            let r = whole.shrink2(whole.size() * 0.03);
            // Asked with the panel out: it answers for itself in there, and
            // what is wanted is whether anything stands over it.
            let p = self.melody_ui.panel.take();
            // Nor is it anybody's under the cover, which keeps the button's
            // and the keys' releases from it too.
            let live = self.menu_state.is_none() && !self.menu_ate_press && !self.splash_up && !self.dialog_blocks_pointer(ctx);
            self.melody_ui.panel = p;
            let frame = Frame { live, keys: false, paired: self.primary_paired, reader: self.reader_mode(), window: false };
            self.melody_ui.rect = r.is_positive().then_some(r);
            let asks = self.with_melody(|p, song| p.show(ui, r, song, frame)).unwrap_or_default();
            if let Some(p) = self.melody_ui.panel.as_ref() {
                let ink = self.melody_dress(p.prefs.dark).ink();
                ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(1.5_f32, ink.gamma_multiply(0.5)), egui::StrokeKind::Outside);
            }
            self.melody_answers(asks);
        }
        self.melody_ui.held = self.melody_ui.panel.as_mut().and_then(Panel::take_held);
        self.melody_keep_prefs();
    }

    fn melody_dress(&self, dark: bool) -> Dress {
        let s = &self.settings;
        Dress {
            fx_strip: s.fx_strip_color.to_color32(),
            meter_bg: s.meter_bg_color.to_color32(),
            lcd: s.scope_draw_color.to_color32(),
            dark,
        }
    }

    /// The window of its own, on the MIDI editor's road
    /// (`show_midi_editor_window`): resizable, its place and its size
    /// remembered.
    fn show_melody_window(&mut self, ctx: &egui::Context) {
        let held = self.dialog.as_ref().is_some_and(Dialog::is_modal) || self.stacked_dialog().is_some_and(Dialog::is_modal);
        let dark = self.settings.melody_dark;
        let spec = crate::detached::Spec {
            id: MELODY_WINDOW,
            title: "Melody",
            size: panel::WINDOW_SIZE,
            resizable: Some(crate::detached::Resizable {
                min: panel::WINDOW_MIN,
                remembered: self.settings.melody_window_size(),
                ink: self.melody_dress(dark).ink(),
            }),
            raise: std::mem::take(&mut self.melody_ui.raise),
            remembered: self.settings.melody_window_pos(),
            parent: self.surface_parent(),
            monitor: self.surface_frame().1,
            typing: self.melody_typing(),
            held,
        };
        let mut asks = Vec::new();
        let report = crate::detached::show(ctx, self.caps, &spec, &mut |ui| {
            let r = ui.max_rect();
            #[cfg(test)]
            {
                self.melody_ui.window_rect = Some(r);
            }
            let here = ui.ctx().clone();
            let paired = pair_click(&here, &mut self.melody_ui.click_anchor);
            // A press in here puts the app's menu away and is spent on that,
            // as a press on the main window is.
            let menu = self.menu_state.is_some();
            if menu && here.input(|i| i.pointer.any_pressed()) {
                self.menu_state = None;
            }
            let live = !held && !menu;
            let frame = Frame { live, keys: live, paired, reader: false, window: true };
            asks = self.with_melody(|p, song| p.show(ui, r, song, frame)).unwrap_or_default();
            if asks.contains(&Ask::Carry) {
                crate::detached::drag_window(&here);
            }
            let help = keys::help_progress_on(&here, MELODY_WINDOW, live && !self.melody_typing());
            if help > 0.0 {
                keys::draw_help(ui.painter(), r, false, self.panel_face(), help, self.key_gates(), keys::HelpView::Melody);
            }
            // The tabs of the tracks go on as well: they choose what is seen.
            let l = panel::Layout::new(r, 1, true);
            crate::control_lights::under_its_strip(ui, l.strip, &[l.grid, l.snap, l.stack], true, Vec::new());
        });
        self.raise_dialog |= report.raise;
        let s = &mut self.settings;
        let was = (s.melody_window_x, s.melody_window_y, s.melody_window_w, s.melody_window_h);
        if let Some(p) = report.place {
            (s.melody_window_x, s.melody_window_y) = (Some(p.x.round() as i64), Some(p.y.round() as i64));
        }
        if let Some(v) = report.size {
            (s.melody_window_w, s.melody_window_h) = (Some(v.x.round() as i64), Some(v.y.round() as i64));
        }
        if was != (s.melody_window_x, s.melody_window_y, s.melody_window_w, s.melody_window_h) {
            self.save_settings_soon();
        }
        // A gesture let go of on the frame of an undo is a moment before it
        // is undone.
        self.melody_answers(asks);
        self.window_carries(ctx, report.keys);
        if report.close {
            self.close_melody();
        }
    }
}

fn strip_ink(n: usize) -> egui::Color32 {
    let (r, g, b) = crate::mixer_panel::STRIP_COLORS[n.min(crate::mixer_panel::STRIP_COLORS.len() - 1)];
    egui::Color32::from_rgb(r, g, b)
}

/// What [`TangentApp::melody_song`] puts together.
struct MelodySong {
    tracks: Vec<Track>,
    tempo: crate::tempo::TempoMap,
    meter: crate::tempo::MeterMap,
}

impl MelodySong {
    fn view<'a>(&'a self, app: &'a TangentApp, dark: bool) -> Song<'a> {
        Song {
            arrangement: &app.arrangement,
            tracks: &self.tracks,
            heard: &app.melody_heard,
            infos: &app.clip_infos,
            tempo: &self.tempo,
            meter: &self.meter,
            at_s: app.recorder.position_s,
            rolls: app.recorder.playing || app.recorder.arr_recording || app.recorder.state.is_active(),
            sounding: &app.melody_ui.sounding,
            flats: app.settings.prefer_flats,
            dress: app.melody_dress(dark),
        }
    }
}

#[cfg(test)]
#[path = "app_melody_tests.rs"]
pub(super) mod tests;
