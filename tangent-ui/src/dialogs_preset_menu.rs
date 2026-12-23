//! The preset menu in the windows that wear it, drawn by [`show`] itself: the
//! asks as they leave a window, Escape, and the pictures.
//!
//! `preset_menu`'s own tests hold the menu to its rules in a bare panel. What
//! is here needs a window: which bay a step is for, which of two things one
//! key shuts, and what the whole of it looks like.

use super::*;
use crate::face::fit;
use crate::ports::PresetRow;

/// A plugin window as large as the screen it is on, which is how an OS window
/// looks to what is drawn in it, and a hand at it.
struct Window {
    ctx: egui::Context,
    dialog: Option<Dialog>,
    face: Color32,
    size: Vec2,
    stacked: bool,
    clock: f64,
    film: fit::Atlas,
    shapes: Vec<egui::epaint::ClippedShape>,
    asked: Option<DialogAction>,
}

impl Window {
    fn new(font: fonts::FontChoice, set: &crate::settings::Settings, dialog: Dialog, body: Vec2) -> Self {
        let ctx = fit::a_ctx(font);
        ctx.style_mut(|s| {
            s.animation_time = 0.0;
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        ctx.set_pixels_per_point(fit::SHOT_SCALE);
        let p = crate::recorder_panel::palette(set);
        remember_lcd(&ctx, p.lcd, p.lcd_face);
        Window {
            ctx,
            dialog: Some(dialog),
            face: crate::recorder_panel::panel_face(set),
            size: body + Vec2::new(0.0, crate::shell::CHROME_BAR_H),
            stacked: false,
            clock: 0.0,
            film: fit::Atlas::default(),
            shapes: Vec::new(),
            asked: None,
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.clock += 0.05;
        let place = Placement::default();
        let place = Placement { caps: crate::host::Caps::NONE, ..place };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.clock),
            events,
            ..Default::default()
        };
        let (dialog, face, stacked) = (&mut self.dialog, self.face, self.stacked);
        let mut asked = None;
        let out = self.ctx.run(input, |ctx| {
            let did = if stacked {
                show_stacked(ctx, dialog, face, place)
            } else {
                show(ctx, dialog, face, place)
            };
            asked = did.or(asked.take());
        });
        self.film.soak(&out.textures_delta);
        self.shapes = out.shapes;
        if asked.is_some() {
            self.asked = asked;
        }
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    /// Where a word stands; the last painted, which lies on top.
    fn at(&self, word: &str) -> Pos2 {
        fn walk(s: &egui::Shape, word: &str, at: &mut Option<Pos2>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, word, at)),
                egui::Shape::Text(t) if t.galley.text() == word => {
                    *at = Some(Rect::from_min_size(t.pos, t.galley.rect.size()).center());
                }
                _ => {}
            }
        }
        let mut at = None;
        self.shapes.iter().for_each(|cs| walk(&cs.shape, word, &mut at));
        at.unwrap_or_else(|| panic!("{word:?} is not on the window"))
    }

    fn moves(&mut self, to: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.settle();
    }

    fn click(&mut self, pos: Pos2) -> Option<DialogAction> {
        self.asked = None;
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let modifiers = egui::Modifiers::NONE;
            let button = egui::PointerButton::Primary;
            self.frame(vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]);
        }
        self.settle();
        self.asked.take()
    }

    fn key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            let modifiers = egui::Modifiers::NONE;
            self.frame(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
        self.settle();
    }

    /// The left and right arrow of the strip: the two sideways triangles of
    /// the size `paint_arrow` draws, wherever on the panel its strip lies.
    fn arrows(&self) -> [Pos2; 2] {
        let mut at: Vec<Pos2> = self
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Path(p) if p.closed && p.points.len() == 3 => {
                    let r = p.visual_bounding_rect();
                    (r.size() - Vec2::new(5.5, 9.0)).abs().max_elem().lt(&0.1).then(|| r.center())
                }
                _ => None,
            })
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert!(at.len() > 1, "there is no pair of arrows on the window");
        [at[0], at[at.len() - 1]]
    }

    /// Open the list from between the arrows, whatever the closed menu says,
    /// and take the pointer off it.
    fn opens(&mut self) {
        let [back, on] = self.arrows();
        let _ = self.click(back + (on - back) / 2.0);
        self.moves(Pos2::new(self.size.x - 2.0, 40.0));
    }

    fn shoot(&mut self, name: &str) {
        let Ok(dir) = std::env::var("TANGENT_SHOT_DIR") else {
            return;
        };
        let shapes = self.shapes.clone();
        let (w, h, px) = fit::develop(&self.film, &self.ctx, fit::SHOT_SCALE, self.size, self.face, shapes);
        fit::write_png(&Path::new(&dir).join(format!("{name}.png")), &px, w, h);
    }
}

fn row(name: &str, category: &str, about: &str) -> PresetRow {
    PresetRow {
        name: name.to_owned(),
        path: format!("/p/{name}"),
        about: about.to_owned(),
        category: category.to_owned(),
    }
}

fn shelf(groups: &[(&str, &[&str])]) -> Vec<PresetRow> {
    let about = "a line about the sound, as long as the ones that ship with it are";
    groups.iter().flat_map(|(c, names)| names.iter().map(move |n| row(n, c, about))).collect()
}

/// **The menus as they ship**, by unit, with the preset each opens on: out of
/// the file `TANGENT_SHOT_ROWS` names, which the binary writes
/// (`every_menu_written_out`), because the presets are its own and this crate
/// has never seen one.
fn shipped(unit: &str) -> (String, Vec<PresetRow>) {
    let file = std::env::var("TANGENT_SHOT_ROWS").expect("TANGENT_SHOT_ROWS names no file of rows");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).filter(|l: &Vec<&str>| l[0] == unit).collect();
    let start = lines.first().map_or("", |l| l[1]);
    (start.to_owned(), lines.iter().map(|l| row(l[2], l[3], l[4])).collect())
}

fn few_rows() -> Vec<PresetRow> {
    shelf(&[("", &["Bass Even", "Bus Glue", "Drum Snap", "Parallel Smash", "Peak Catcher", "Vocal Level"])])
}

fn settings_of(theme: &str) -> crate::settings::Settings {
    let mut set = crate::settings::Settings::default();
    let t = crate::theme::factory().into_iter().find(|t| t.name == theme).expect("no such theme");
    t.apply(&mut set);
    set
}

fn bay(rack: crate::desk_id::Rack) -> crate::desk_id::SeatBay {
    crate::desk_id::SeatBay::new(crate::desk_id::Node::Track(crate::desk_id::TrackId(3)), rack, 1)
}

/// A unit's window at the size it opens at on a screen too small for more.
fn face_window(font: fonts::FontChoice, set: &crate::settings::Settings, path: &str, rows: Vec<PresetRow>) -> Window {
    let &(_, n, stepped, pedals, size, _) =
        fit::FACES.iter().find(|(p, ..)| *p == path).expect("the sweeps do not walk this face");
    let mut live = fit::a_worst_case_face(path, n, stepped, pedals);
    live.preset_name.clear();
    live.preset_rows = rows;
    let dialog = Dialog::InsertFace { bay: bay(crate::desk_id::Rack::Chain(0)), live: Box::new(live) };
    let mut w = Window::new(font, set, dialog, size);
    w.settle();
    w
}

/// Put the panel on a preset, and say which one a fresh unit opens on.
fn stand(w: &mut Window, on: &str, start: &str) {
    if let Some(Dialog::InsertFace { live, .. }) = &mut w.dialog {
        live.preset_on = on.to_owned();
        live.preset_at = format!("/p/{on}");
        live.preset_start = start.to_owned();
    }
    w.settle();
}

/// **An arrow in a window is a step for the bay the window is on**, in the
/// desk's own slot and in a pedal's stacked window, and on the pedal's it says
/// whose presets it steps, because the amp under it has presets as well.
///
/// Undone (`on_board` left as it was), the pedal's arrow says nothing of it.
#[test]
fn an_arrow_steps_the_bay_its_window_is_on() {
    use crate::desk_id::Rack;
    let set = crate::settings::Settings::default();
    for (stacked, rack) in [(false, Rack::Chain(0)), (true, Rack::Pedal(0))] {
        let mut w = face_window(fonts::FontChoice::default(), &set, "@tangent-comp", few_rows());
        w.stacked = stacked;
        let at = bay(rack);
        if let Some(Dialog::InsertFace { bay, .. }) = &mut w.dialog {
            *bay = at;
        }
        w.settle();
        let [back, on] = w.arrows();
        for (pos, way) in [(back, -1), (on, 1)] {
            match w.click(pos) {
                Some(DialogAction::FaceStepPreset { bay, by }) => assert_eq!((bay, by), (at, way)),
                _ => panic!("the arrow at {pos:?} asked for something else, stacked {stacked}"),
            }
        }
        let says = |w: &Window, words: &str| {
            let mut found = false;
            for cs in &w.shapes {
                if let egui::Shape::Text(t) = &cs.shape {
                    found |= t.galley.text() == words;
                }
            }
            found
        };
        w.moves(on);
        assert!(says(&w, "next preset"));
        assert_eq!(says(&w, "steps this pedal's own presets"), stacked);
    }
}

/// **Every plugin of ours wears the arrows, and both of them ask**, at the
/// smallest its window can be dragged to and in all three fonts: the eighteen of
/// the picker's shelf but Melody, whose window has no presets to name, and the
/// two voices. On the IR they say it is an impulse they step.
///
/// Undone (the arrows left out of `preset_menu`), the first of them has none.
#[test]
fn every_plugin_of_ours_wears_the_arrows() {
    let set = crate::settings::Settings::default();
    let shelf = crate::faces::SUITE_UNITS.iter().map(|(p, ..)| *p).filter(|p| *p != crate::melody::UNIT);
    let units: Vec<&str> = shelf.chain([crate::faces_analog::ANALOG_PATH, crate::faces_sampler::SAMPLER_PATH]).collect();
    assert_eq!(units.len(), 19);
    for font in fit::FONTS {
        for &unit in &units {
            let mut w = face_window(font, &set, unit, few_rows());
            let [back, on] = w.arrows();
            assert!(back.x > 0.0 && on.x < w.size.x && on.y < w.size.y, "{unit}: an arrow is off the window");
            let what = if unit == "@tangent-ir" { "impulse" } else { "preset" };
            for (pos, way, says) in [(back, -1, "previous"), (on, 1, "next")] {
                let asked = matches!(w.click(pos), Some(DialogAction::FaceStepPreset { by, .. }) if by == way);
                assert!(asked, "{unit} in {}: the arrow at {pos:?} is no step {way}", font.key());
                w.moves(pos);
                let _ = w.at(&format!("{says} {what}"));
            }
        }
    }
}

/// **The names that ship are read whole in the smallest windows there are**, in
/// all three fonts: what a hand on an arrow reads is the name it has landed
/// on. Fifteen letters fit a window of 400 points, and the longest there is
/// fits the Imager's 340, whose strip has two lines, and the amp's 600.
///
/// Undone (the menu left its share of the row and no more), the Comp's
/// "Parallel Smash" is cut.
#[test]
fn the_names_that_ship_are_whole_in_the_smallest_windows() {
    let set = crate::settings::Settings::default();
    for font in fit::FONTS {
        for (path, name) in [
            ("@tangent-comp", "Parallel Smash"),
            ("@tangent-tape", "Clean Transfer"),
            ("@tangent-denoise", "While Recording"),
            ("@tangent-imager", "One Microphone Wide"),
            (crate::faces_amp::AMP_PATH, crate::faces::LONGEST_SHIPPED),
        ] {
            let mut w = face_window(font, &set, path, vec![row(name, "", "")]);
            stand(&mut w, name, "");
            let _ = w.at(name);
        }
    }
}

/// **The Keys window's arrows step its own sound's presets**, by its strip.
#[test]
fn an_arrow_in_the_keys_window_steps_its_strip() {
    let set = crate::settings::Settings::default();
    let dialog = Dialog::KeysPatch {
        slot: 4,
        selected: 6,
        params: [0.25; KEYS_PARAMS],
        preset_rows: few_rows(),
        preset_name: String::new(),
        preset_on: Default::default(),
    };
    let mut w = Window::new(fonts::FontChoice::default(), &set, dialog, KEYS_SIZE.1);
    w.settle();
    let [back, on] = w.arrows();
    for (pos, way) in [(back, -1), (on, 1)] {
        assert!(matches!(w.click(pos), Some(DialogAction::StepKeysPreset { slot: 4, by }) if by == way), "{way}");
    }
}

/// **Escape shuts the list and leaves the window**, and the next one shuts the
/// window.
///
/// Undone (`shell::surface` not asking whether a list is open), the first
/// Escape takes the window with it.
#[test]
fn escape_shuts_the_list_before_the_window() {
    let set = crate::settings::Settings::default();
    let mut w = face_window(fonts::FontChoice::default(), &set, "@tangent-comp", few_rows());
    let at = w.at("load\u{2026}");
    w.click(at);
    assert!(egui::Popup::is_any_open(&w.ctx), "the list did not open");
    w.key(egui::Key::Escape);
    assert!(w.dialog.is_some(), "Escape shut the window with a list open in it");
    assert!(!egui::Popup::is_any_open(&w.ctx), "Escape left the list open");
    w.key(egui::Key::Escape);
    assert!(w.dialog.is_none(), "the second Escape did not shut the window");
}

/// The menu's pictures, with the presets that ship in it: the amp, the Comp at
/// its narrowest, the Imager, the Analog and the Keys, each shut, open, with a
/// category lit, a preset and an arrow under the pointer, and over an empty
/// folder; with somebody's own among them; and every other window shut and
/// open. On two themes whose windows are pale and two whose windows are dark,
/// one of each in dark mode, which darkens both.
///
///     TANGENT_ROWS_OUT=<file> cargo test -p tangent every_menu_written_out -- --ignored
///     TANGENT_SHOT_ROWS=<file> TANGENT_SHOT_DIR=<folder> cargo test -p tangent-ui \
///         the_preset_menus_pictures -- --ignored
///
/// `TANGENT_SHOT_ONLY=<part of a name>` draws fewer, `TANGENT_SHOT_THEMES` is a
/// list with commas, a theme and `:dark` for its dark mode, `TANGENT_SHOT_FONT` one of the three fonts' keys.
#[test]
#[ignore = "writes pictures for a person to look at"]
fn the_preset_menus_pictures() {
    let var = |k: &str| std::env::var(format!("TANGENT_SHOT_{k}")).ok();
    let only = var("ONLY").unwrap_or_default();
    let themes = var("THEMES").unwrap_or_else(|| "Default,Sandstone:dark,Urushi:dark,Stillwater".to_owned());
    let font = var("FONT").and_then(|k| fit::FONTS.into_iter().find(|f| f.key() == k)).unwrap_or_default();
    // Somebody's own: as short as a name gets and longer than the menu is wide.
    let few = ["Kick", "My bus", "The one from the second evening, with the window open"].map(str::to_owned).to_vec();
    let many = few.iter().cloned().chain((1..=30).map(|i| format!("Take {i:02}"))).collect::<Vec<_>>();
    let none = Vec::new();
    let (amp, comp, imager) = (crate::faces_amp::AMP_PATH, "@tangent-comp", "@tangent-imager");
    for theme in themes.split(',') {
        let (theme, mode) = theme.split_once(':').unwrap_or((theme, ""));
        let mut set = settings_of(theme);
        set.dark_mode = mode == "dark";
        let dress = format!("{}{}", theme.to_lowercase(), if set.dark_mode { "-dark" } else { "" });
        for (name, path, own, on, group, over) in [
            ("amp-600", amp, &none, "Hillside Drive", "Ambient", "Empty Planetarium"),
            ("amp-600-many", amp, &many, "Take 12", "Experimental", "Radio in the Shed"),
            ("comp-400", comp, &none, "Parallel Smash", "", "Peak Catcher"),
            ("comp-400-own", comp, &few, "My bus", "On a mix", "Bus Glue"),
            ("imager-340", imager, &none, "One Microphone Wide", "", "Lows in the Middle"),
            ("imager-340-own", imager, &few, "One Microphone Wide", "Yours", "Kick"),
            ("analog-900", crate::faces_analog::ANALOG_PATH, &none, "Glass Pad", "Plucks and Bells", "Soft Mallet"),
        ] {
            let title = format!("{name}-{dress}");
            if !title.contains(&only) {
                continue;
            }
            let (start, mut rows) = shipped(path);
            rows.extend(own.iter().map(|n| row(n, "", "")));
            let mut w = face_window(font, &set, path, rows);
            stand(&mut w, on, &start);
            w.shoot(&format!("{title}-1-shut"));
            w.opens();
            w.shoot(&format!("{title}-2-open"));
            if !group.is_empty() {
                let at = w.at(group);
                w.moves(at);
                w.shoot(&format!("{title}-3-category"));
            }
            let at = w.at(over);
            w.moves(at);
            w.shoot(&format!("{title}-4-preset"));
            w.key(egui::Key::Escape);
            let [_, next] = w.arrows();
            w.moves(next);
            w.shoot(&format!("{title}-5-arrow"));
            if let Some(Dialog::InsertFace { live, .. }) = &mut w.dialog {
                live.preset_rows.clear();
            }
            stand(&mut w, "", "");
            w.moves(Pos2::new(w.size.x - 2.0, 40.0));
            w.shoot(&format!("{title}-6-empty"));
        }
        // The rest of the shelf, each on the longest name it ships.
        for &(path, ..) in fit::FACES.iter().filter(|(p, ..)| ![amp, comp, imager, crate::faces_analog::ANALOG_PATH].contains(p)) {
            let title = format!("rest-{}-{dress}", path.trim_start_matches("@tangent-"));
            if !title.contains(&only) {
                continue;
            }
            let (start, rows) = shipped(path);
            let on = rows.iter().max_by_key(|r| r.name.len()).map(|r| r.name.clone()).unwrap_or_default();
            let mut w = face_window(font, &set, path, rows);
            stand(&mut w, &on, &start);
            w.shoot(&format!("{title}-1-shut"));
            if !on.is_empty() {
                w.opens();
                w.shoot(&format!("{title}-2-open"));
            }
        }
        let title = format!("keys-360-{dress}");
        if title.contains(&only) {
            keys_pictures(font, &set, &title);
        }
    }
}

/// The Keys window dragged to its smallest. Its body is drawn here into a
/// panel of that size: [`show`] draws it inline at the size it opens at.
fn keys_pictures(font: fonts::FontChoice, set: &crate::settings::Settings, title: &str) {
    let Ok(dir) = std::env::var("TANGENT_SHOT_DIR") else {
        return;
    };
    let ctx = fit::a_ctx(font);
    ctx.style_mut(|s| s.animation_time = 0.0);
    ctx.set_pixels_per_point(fit::SHOT_SCALE);
    let face = crate::recorder_panel::panel_face(set);
    // The electric piano, which has the most of any of the ten.
    let sound = 1;
    let (_, rows) = shipped(&crate::preset::keys_unit(sound));
    let on = |rows: &[PresetRow]| rows.get(1).map_or_else(Default::default, |r| (r.name.clone(), r.path.clone()));
    let (mut selected, mut name) = (sound, String::new());
    let mut params: [f32; KEYS_PARAMS] = std::array::from_fn(|k| KEYS_PARAM_SPECS[sound][k].2);
    let mut film = fit::Atlas::default();
    let mut clock = 0.0;
    let mut frame = |rows: &[PresetRow], events: Vec<egui::Event>| {
        clock += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, KEYS_MIN)),
            time: Some(clock),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let _ = keys_panel(ui, face, 0, &mut selected, &mut params, rows, &mut name, &on(rows));
            });
        });
        film.soak(&out.textures_delta);
        out.shapes
    };
    let find = |shapes: &[egui::epaint::ClippedShape], word: &str| {
        shapes.iter().rev().find_map(|cs| match &cs.shape {
            egui::Shape::Text(t) if t.galley.text() == word => {
                Some(Rect::from_min_size(t.pos, t.galley.rect.size()).center())
            }
            _ => None,
        })
    };
    let press = |pos, pressed| {
        let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers }]
    };
    let _ = frame(&rows, Vec::new());
    let shut = frame(&rows, Vec::new());
    // The closed menu is the last thing drawn that is as low as its strip.
    let menu = Pos2::new(120.0, KEYS_MIN.y - 24.0);
    let _ = frame(&rows, press(menu, true));
    let _ = frame(&rows, press(menu, false));
    let _ = frame(&rows, Vec::new());
    let open = frame(&rows, Vec::new());
    let over = find(&open, &rows[3].name).expect("the list did not open");
    let _ = frame(&rows, vec![egui::Event::PointerMoved(over)]);
    let lit = frame(&rows, Vec::new());
    // Nothing saved: the arrows are there and do not press.
    let _ = frame(&[], vec![egui::Event::PointerMoved(Pos2::new(4.0, 4.0))]);
    let empty = frame(&[], Vec::new());
    for (state, shapes) in [("1-shut", shut), ("2-open", open), ("4-preset", lit), ("6-empty", empty)] {
        let (w, h, px) = fit::develop(&film, &ctx, fit::SHOT_SCALE, KEYS_MIN, face, shapes);
        fit::write_png(&Path::new(&dir).join(format!("{title}-{state}.png")), &px, w, h);
    }
}
