//! **Every surface with the mode on, for a person to look at.** Not a test of
//! anything: an eye, on the software rasteriser of `face::fit`. No window, no
//! graphics card.
//!
//!     TANGENT_SHOT=<folder> cargo test -p tangent-ui --lib app_assign::shots -- --ignored
//!
//! `TANGENT_SHOT_ONLY=<part of a name>` draws those alone, and
//! `TANGENT_SHOT_THEMES=Celadon,Dune` other themes.

use super::super::*;
use super::tests::{a_song, bay, on, Rig};
use crate::face::fit::{raster, write_png};

const SCALE: f32 = 2.0;

/// All of a rig's windows as they stand on the screen.
fn picture(rig: &Rig, path: &std::path::Path) {
    let wins = rig.wins.borrow();
    let mut all = rig.main;
    for (_, w) in wins.iter() {
        all = all.union(w.rect);
    }
    let all = all.expand(if wins.is_empty() { 0.0 } else { 16.0 });
    let px = |v: f32| (v * SCALE).round() as usize;
    let (w, h) = (px(all.width()), px(all.height()));
    let mut out = [0x55, 0x59, 0x5e, 0xff].repeat(w * h);
    let atlas = rig.atlas.borrow();
    let mut put = |rect: Rect, shapes: &[egui::epaint::ClippedShape]| {
        let (ww, wh) = (px(rect.width()), px(rect.height()));
        let rgba = raster(&rig.ctx, SCALE, (ww, wh), egui::Color32::BLACK, shapes.to_vec(), &atlas);
        let (x0, y0) = (px(rect.left() - all.left()), px(rect.top() - all.top()));
        for y in 0..wh {
            let (to, from) = (((y0 + y) * w + x0) * 4, y * ww * 4);
            out[to..to + ww * 4].copy_from_slice(&rgba[from..from + ww * 4]);
        }
    };
    put(rig.main, &rig.shapes);
    for (_, w) in wins.iter() {
        put(w.rect, &w.shapes);
    }
    write_png(path, &out, w, h);
    eprintln!("{}: {w}x{h}", path.display());
}

fn dressed(name: &str, size: Vec2) -> Rig {
    let ctx = crate::face::fit::a_ctx(crate::fonts::FontChoice::Courier);
    let mut rig = a_song(ctx, size);
    let theme = crate::theme::factory().into_iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no {name}"));
    theme.apply(&mut rig.app.settings);
    rig.app.settings.theme_name = name.to_owned();
    for (target, cc) in [("t500:gain", 21), ("t500:pan", 22), ("t503:gain", 23), ("band:tempo", 14), ("do:play", 41)] {
        let mut a = on(target, cc);
        if target == "do:play" {
            a.way = crate::control_name::Way::Press;
        }
        rig.app.assign_control(a);
    }
    let mut amp = on("t500-c0-b1:p:2", 24);
    amp.tenant = crate::faces_amp::AMP_PATH.to_owned();
    rig.app.assign_control(amp);
    let mut row = on("t500-c0-b2:p:3", 25);
    row.tenant = "@tangent-comp".to_owned();
    rig.app.assign_control(row);
    let mut keys = on("t500:keys:1:3", 26);
    keys.device = "Pads".to_owned();
    rig.app.assign_control(keys);
    rig
}

#[test]
#[ignore = "writes pictures for a person to look at"]
fn the_mode() {
    let Ok(folder) = std::env::var("TANGENT_SHOT") else {
        eprintln!("TANGENT_SHOT not set");
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let only = std::env::var("TANGENT_SHOT_ONLY").unwrap_or_default();
    // Two that are dark and two whose band is pale.
    let themes = std::env::var("TANGENT_SHOT_THEMES").unwrap_or_else(|_| "Default,Valentine,Stillwater,Sandstone".to_owned());
    for name in themes.split(',') {
        let shots: [(&str, Vec2, fn(&mut Rig)); 10] = [
            ("desk", Vec2::new(1300.0, 860.0), |r| {
                r.app.start_assigning();
            }),
            ("desk-off", Vec2::new(1300.0, 860.0), |_| {}),
            ("timeline", Vec2::new(1300.0, 860.0), |r| {
                r.app.open_arrangement_for_shot();
                r.app.setup_open = false;
                r.app.start_assigning();
                r.frames(2);
                r.app.pick_control("t503:gain".parse().expect("a control"));
                r.turn(21, &[60, 64, 70]);
            }),
            ("amp", Vec2::new(1000.0, 700.0), |r| {
                r.app.open_unit_face(bay("t500-c0-b1"));
                r.frames(4);
                r.app.start_assigning();
                r.frames(2);
                r.app.pick_control("t500-c0-b1:p:2".parse().expect("a control"));
            }),
            ("comp", Vec2::new(1000.0, 700.0), |r| {
                r.app.open_unit_face(bay("t500-c0-b2"));
                r.frames(4);
                r.app.start_assigning();
                r.turn(30, &[10, 20, 30]);
            }),
            ("keys", Vec2::new(1000.0, 700.0), |r| {
                r.app.open_keys_panel_for_shot(1);
                r.frames(4);
                r.app.start_assigning();
            }),
            ("pads", Vec2::new(1000.0, 700.0), |r| {
                r.app.set_drumpad_lane(2);
                r.app.open_drumpad_for_shot();
                r.app.drumpad_focus(4);
                r.frames(4);
                r.app.start_assigning();
            }),
            ("list", Vec2::new(1000.0, 700.0), |r| {
                let mut gone = on("t502:gain", 40);
                gone.device = "Old box".to_owned();
                r.app.assign_control(gone);
                let mut rests = on("t503-c0-b1:p:7", 41);
                rests.tenant = "/plugins/Plate.vst3".to_owned();
                r.app.assign_control(rests);
                r.app.unassign_control(&on("t500:gain", 21));
                r.app.unassign_control(&on("t500:pan", 22));
                r.app.unassign_control(&on("t503:gain", 23));
                let mut row = on("t500-c0-b2:p:3", 25);
                row.tenant = "@tangent-comp".to_owned();
                r.app.unassign_control(&row);
                r.app.open_assignments();
            }),
            ("smallest", crate::settings::MIN_WINDOW, |r| {
                let ctx = r.ctx.clone();
                r.app.apply_menu_action(&ctx, MenuAction::ToggleScreenReaderMode);
                r.app.start_assigning();
            }),
            ("waits", Vec2::new(1300.0, 860.0), |r| {
                r.turn(21, &[20, 22, 24]);
            }),
        ];
        for (what, size, set) in shots {
            if !what.contains(&only) {
                continue;
            }
            let mut rig = dressed(name, size);
            rig.frames(2);
            set(&mut rig);
            // Long enough for what fades in.
            rig.frames(30);
            picture(&rig, &folder.join(format!("{what}-{}.png", name.to_lowercase())));
        }
    }
}
