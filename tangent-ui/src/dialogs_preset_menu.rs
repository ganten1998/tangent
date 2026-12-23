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
    film: fit::Film,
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
            face: p.bg,
            size: body + Vec2::new(0.0, crate::shell::CHROME_BAR_H),
            stacked: false,
            clock: 0.0,
            film: fit::Film::default(),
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

    /// The left and right arrow of the strip: the two sideways triangles.
    fn arrows(&self) -> [Pos2; 2] {
        let mut at: Vec<Pos2> = self
            .shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                egui::Shape::Path(p) if p.closed && p.points.len() == 3 => {
                    let r = p.visual_bounding_rect();
                    (r.height() > r.width() + 2.0 && r.top() > self.size.y * 0.5).then(|| r.center())
                }
                _ => None,
            })
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        [at[0], at[at.len() - 1]]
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

/// The amp's, as they are planned: the start above the categories, six of the
/// owner's, and somebody's own.
fn amp_rows() -> Vec<PresetRow> {
    shelf(&[
        ("Clean", &["Front Door", "Morning Downbeat", "Parking Level Two", "Room Twelve", "Ticket Gate"]),
        ("Driven", &["Gravel Turnout", "Hillside Drive", "Long Shadows", "Standing Room"]),
        ("Warm/Classic", &["Afternoon Shade", "Downstairs Bar", "Saturday Market"]),
        ("Ambient", &["Cabin Lights", "Dry Lake", "Outer Loop"]),
        ("Modulated", &["Ceiling Fan", "Seventeenth Floor"]),
        ("Experimental", &["Arcade Floor"]),
        ("", &["My lead", "The one from the second evening, with the window open"]),
    ])
}

/// The amp's with thirty of somebody's own, which is more than the list is
/// tall.
fn many_rows() -> Vec<PresetRow> {
    let mut rows = amp_rows();
    rows.extend((1..=30).map(|i| row(&format!("Take {i:02}"), "", "")));
    rows
}

fn analog_rows() -> Vec<PresetRow> {
    shelf(&[
        (
            "Leads",
            &["Breath Lead", "Coast Road Lead", "Fat Unison", "First Lead", "Paper Flute", "Pulse Lead", "Sync Lead", "Whistle"],
        ),
        ("Basses", &["Acid Bass", "Model Bass", "Pedal Bass", "Pluck Bass", "Round Bass", "Sub Bass", "Thumb Bass"]),
        ("Brass", &["Brass Stab", "Poly Brass", "SEM Brass", "Skyline Brass", "Velvet Brass"]),
        ("Pads", &["Dark Pad", "Glass Pad", "Hollow Pad", "Sea Air Pad", "Slow Dusk Pad", "Warm Pad"]),
        ("Strings", &["Ensemble Strings", "Rooftop Strings", "Strings"]),
        ("Plucks and Bells", &["Clav Pluck", "Harp", "Muted Double", "Pluck", "Poolside Bell", "Soft Mallet"]),
        ("Arps", &["Arp Bass Line", "Arp Pluck"]),
    ])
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

/// The menu's pictures: every window named in the plan, shut, open, with a
/// category lit and a preset under the pointer, and over an empty folder, on
/// two themes with a dark panel and two with a pale one. (A panel is the
/// theme's one colour in light mode and in dark.)
///
///     TANGENT_SHOT_DIR=<folder> cargo test -p tangent-ui \
///         the_preset_menus_pictures -- --ignored
///
/// `TANGENT_SHOT_ONLY=<part of a name>` draws fewer, `TANGENT_SHOT_THEMES` is a
/// list with commas, `TANGENT_SHOT_FONT` one of the three fonts' keys.
#[test]
#[ignore = "writes pictures for a person to look at"]
fn the_preset_menus_pictures() {
    let var = |k: &str| std::env::var(format!("TANGENT_SHOT_{k}")).ok();
    let only = var("ONLY").unwrap_or_default();
    let themes = var("THEMES").unwrap_or_else(|| "Default,Urushi,Stillwater,Squall".to_owned());
    let font = var("FONT").and_then(|k| fit::FONTS.into_iter().find(|f| f.key() == k)).unwrap_or_default();
    for theme in themes.split(',') {
        let set = settings_of(theme);
        let dress = theme.to_lowercase();
        for (name, path, rows, on, start, group, over) in [
            ("amp-600", crate::faces_amp::AMP_PATH, amp_rows(), "Hillside Drive", "Front Door", "Ambient", "Dry Lake"),
            ("amp-600-many", crate::faces_amp::AMP_PATH, many_rows(), "Take 12", "Front Door", "Modulated", "Ceiling Fan"),
            ("comp-400", "@tangent-comp", few_rows(), "Drum Snap", "", "", "Peak Catcher"),
            ("comp-400-full", "@tangent-comp", analog_rows(), "Warm Pad", "", "Brass", "Velvet Brass"),
            ("imager-340", "@tangent-imager", amp_rows(), "Front Door", "Front Door", "Yours", "My lead"),
            ("analog-900", crate::faces_analog::ANALOG_PATH, analog_rows(), "Glass Pad", "", "Plucks and Bells", "Soft Mallet"),
        ] {
            let title = format!("{name}-{dress}");
            if !title.contains(&only) {
                continue;
            }
            let mut w = face_window(font, &set, path, rows);
            stand(&mut w, on, start);
            w.shoot(&format!("{title}-1-shut"));
            let at = w.at(on);
            w.click(at);
            w.moves(Pos2::new(w.size.x - 2.0, 40.0));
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
    let face = crate::recorder_panel::palette(set).bg;
    let rows = shelf(&[("", &["Corner Piano", "Dry Room", "Evening Rain", "Sunday Veranda"])]);
    let (mut selected, mut name) = (0usize, String::new());
    let mut params: [f32; KEYS_PARAMS] = std::array::from_fn(|k| KEYS_PARAM_SPECS[0][k].2);
    let mut film = fit::Film::default();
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
                let _ = keys_panel(ui, face, 0, &mut selected, &mut params, rows, &mut name, &Default::default());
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
    let menu = find(&shut, "load\u{2026}").expect("the Keys strip has no menu");
    let _ = frame(&rows, press(menu, true));
    let _ = frame(&rows, press(menu, false));
    let _ = frame(&rows, Vec::new());
    let open = frame(&rows, Vec::new());
    let over = find(&open, "Evening Rain").expect("the list did not open");
    let _ = frame(&rows, vec![egui::Event::PointerMoved(over)]);
    let lit = frame(&rows, Vec::new());
    // Nothing of the owner's saved: the arrows are there and do not press.
    let _ = frame(&[], vec![egui::Event::PointerMoved(Pos2::new(4.0, 4.0))]);
    let empty = frame(&[], Vec::new());
    for (state, shapes) in [("1-shut", shut), ("2-open", open), ("4-preset", lit), ("6-empty", empty)] {
        let (w, h, px) = fit::develop(&film, &ctx, fit::SHOT_SCALE, KEYS_MIN, face, shapes);
        fit::write_png(&Path::new(&dir).join(format!("{title}-{state}.png")), &px, w, h);
    }
}
