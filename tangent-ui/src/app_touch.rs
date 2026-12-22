//! **The hand on the transport row**: which of the band's buttons it is on,
//! whether that button is down, and for how long that is shown.
//!
//! The band only draws what it is told (`RecorderView::touch`). What is told
//! is worked out here once a frame, before the band is drawn, from the one
//! function the press handler acts on too ([`TangentApp::band_press`]): a
//! button lights under the hand where it would take a press.

use super::*;
use recorder_panel::{Hit, RowTouch};

/// How long a press is shown at the least, in seconds. A quick tap is over in
/// a frame or two, and on a fast screen that is too short to see.
const HOLD_S: f64 = 0.1;

/// What the app remembers of the hand on the row.
#[derive(Default)]
pub(super) struct RowHand {
    /// What the band is told this frame.
    pub(super) touch: Option<RowTouch>,
    /// The press being shown, until the button is let go and [`HOLD_S`] is up.
    press: Option<Press>,
}

struct Press {
    on: Hit,
    since: f64,
    /// The button that made it is still down, as far as anybody can tell.
    /// Once false it stays false: only another press starts another.
    held: bool,
    /// The window has had the keyboard since. The click that brings a window
    /// forward can arrive before the news that it has, and only a focus that
    /// was there can be lost.
    focused: bool,
}

/// What a primary press on the band takes hold of.
pub(super) enum BandPress {
    Heart,
    /// A number of the LCD's, by its row and its part.
    Lcd(u8, u8),
    /// A control, or bare band.
    Control(Option<Hit>),
}

impl TangentApp {
    /// **What a primary press at `pos` takes on the band, and `None` where the
    /// press is somebody else's.**
    ///
    /// Asked by the press handler, which acts on it, and by
    /// [`Self::sense_row`], which lights the button under the hand by it. A
    /// surface that takes the band's presses away has its line here, and the
    /// buttons then stop lighting under it with no second list to keep.
    pub(super) fn band_press(&self, ctx: &egui::Context, band: Rect, pos: Pos2) -> Option<BandPress> {
        // On macOS a ctrl-click is a right-click.
        let secondary = cfg!(target_os = "macos") && ctx.input(|i| i.modifiers.ctrl);
        if secondary
            || !band.contains(pos)
            || self.input_menu.is_some()
            || self.menu_state.is_some()
            || self.band_popup_owns()
            || self.drumpad_owns(Some(pos))
            || self.dialog_blocks_pointer(ctx)
        {
            return None;
        }
        let view = self.recorder_layout_view();
        if self.heart_at(band, &view, pos) {
            return Some(BandPress::Heart);
        }
        if let Some((row, part)) = recorder_panel::lcd_part_at(band, &view, pos) {
            return Some(BandPress::Lcd(row, part));
        }
        Some(BandPress::Control(recorder_panel::hit_test(band, &view, pos)))
    }

    /// **Whether `hit` is turned down before it does anything.** A held tempo
    /// refuses everything that would move it, and a host with nothing to
    /// record or play through has no transport to ask.
    pub(super) fn band_refuses(&self, hit: Hit) -> bool {
        let tempo = matches!(hit, Hit::SetTempo(_) | Hit::TapTempo | Hit::Type(recorder::NumField::Tempo));
        let transport = matches!(hit, Hit::Record | Hit::Play | Hit::Stop | Hit::Pause | Hit::Capture);
        (tempo && self.recorder.tempo_held()) || (transport && !self.caps.capture_devices)
    }

    /// The row's button that would take a press at `pos`. Whether the host
    /// then finds anything left to do is not asked: Play lights while the song
    /// rolls and Pause while it is stopped, because a button that lies dead
    /// under the hand looks broken.
    fn row_button_at(&self, ctx: &egui::Context, pos: Pos2) -> Option<Hit> {
        match self.band_press(ctx, self.last_band, pos)? {
            BandPress::Control(Some(hit)) if hit.is_row_button() && !self.band_refuses(hit) => Some(hit),
            _ => None,
        }
    }

    /// **Read the hand**, once a frame and before the band is drawn, so that a
    /// press is seen on the frame it is made.
    ///
    /// The buttons act on the press, so a press is shown until the hand lets
    /// go, wherever it has wandered and whatever the press opened. Letting go
    /// is not always heard. Another window can take the release, and so can a
    /// system panel or the cover over a long job, so a press also ends with
    /// the focus, with the window and with the host's own word that the hand
    /// is up.
    pub(super) fn sense_row(&mut self, ctx: &egui::Context) {
        let (now, frame_s, focused) = ctx.input(|i| (i.time, f64::from(i.predicted_dt), i.focused));
        let (pressed, down, at) =
            ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos()));
        if pressed {
            if let Some(on) = at.and_then(|p| self.row_button_at(ctx, p)) {
                self.row_hand.press = Some(Press { on, since: now, held: true, focused });
            } else if let Some(p) = &mut self.row_hand.press {
                // This press began somewhere else, so the last one is over,
                // heard or not.
                p.held = false;
            }
        }
        let gone = !down || self.splash_up || self.hand_is_provably_up() || self.sight == crate::host::Sight::Hidden;
        if let Some(p) = &mut self.row_hand.press {
            p.focused |= focused;
            let unfocused = p.focused && !focused;
            p.held &= !(gone || unfocused);
            let shown = now - p.since;
            if !p.held {
                if (0.0..HOLD_S).contains(&shown) {
                    // One frame, for when it is over. egui takes a frame's
                    // length off what it is asked for, and without that length
                    // put back the frame would come early and ask again.
                    ctx.request_repaint_after(Duration::from_secs_f64(HOLD_S - shown + frame_s));
                } else {
                    self.row_hand.press = None;
                }
            }
        }
        self.row_hand.touch = match &self.row_hand.press {
            Some(p) => Some(RowTouch { on: p.on, down: true }),
            None => self.row_button_under_hand(ctx).map(|on| RowTouch { on, down: false }),
        };
    }

    /// The button the hand rests on: one that would take a press, with nothing
    /// else going on under that hand.
    fn row_button_under_hand(&self, ctx: &egui::Context) -> Option<Hit> {
        let at = self.band_pointer?;
        // A button that is down belongs to whatever it was pressed on: a knob,
        // a clip, a fader that has been dragged up here. And a right one coming
        // up opens its menu later in this frame, over a lip lit for one frame.
        let (down, menu) = ctx.input(|i| (i.pointer.any_down(), i.pointer.secondary_released()));
        let busy = menu || down && !self.hand_is_provably_up();
        if busy || self.splash_up || self.midi_edit_owns(Some(at)) || crate::shell::window_over(ctx, at) {
            return None;
        }
        self.row_button_at(ctx, at)
    }

    /// **A focused button pressed from the keyboard** goes down for as long as
    /// a tap does. The key itself brings the frame that shows it.
    pub(super) fn show_key_press(&mut self, ctx: &egui::Context, hit: Hit) {
        if hit.is_row_button() && !self.band_refuses(hit) {
            let (since, focused) = ctx.input(|i| (i.time, i.focused));
            self.row_hand.press = Some(Press { on: hit, since, held: false, focused });
        }
    }
}

#[cfg(test)]
#[path = "app_touch_tests.rs"]
mod tests;
