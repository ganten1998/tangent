//! **Presets changed under a player's hands, in the engine**: a tool that
//! plays any sound through the amp's lane and loads what a list says when it
//! says it, as the desk sends it.
//!
//! ```text
//! WALK=<folder> <binary> walk_the_presets_as_a_list_says --ignored --nocapture
//! ```
//!
//! Every `<folder>/<name>.walk` is one lane: its first line is the rate and
//! the sound's file (interleaved stereo, 32-bit float, no header), every line
//! after it a time in seconds and a preset's name, and where that is asked
//! `without`, which of its pedals to leave off (`comp`, `echo`). What was heard
//! is `<name>.f32` beside it, and `<name>.at` the frame each load began at.

use super::amp_boards::{amp_and_pedals_at, heard, load_amp_preset};
use super::*;
use crate::factory::amp_sounds;

/// See the module.
#[test]
#[ignore = "a tool: WALK names a folder of lists"]
fn walk_the_presets_as_a_list_says() {
    let dir = PathBuf::from(std::env::var("WALK").expect("WALK names a folder"));
    let mut lists: Vec<PathBuf> = std::fs::read_dir(&dir).expect("the folder").flatten().map(|f| f.path()).collect();
    lists.retain(|f| f.extension().is_some_and(|e| e == "walk"));
    lists.sort();
    let one = |list: &Path| {
        let mut sounds = amp_sounds();
        let text = std::fs::read_to_string(list).expect("a list");
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let (rate, file) = lines.next().and_then(|l| l.split_once(' ')).expect("a rate and a file");
        let rate: u32 = rate.parse().expect("a rate");
        let bytes = std::fs::read(dir.join(file)).expect("a sound");
        let sound: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let frames = sound.len() / 2;
        let (mut e, seats) = amp_and_pedals_at(rate, sound);
        let mut got: Vec<f32> = Vec::with_capacity(frames * 2);
        let mut at = String::new();
        for line in lines {
            let (secs, name) = line.split_once(' ').expect("a time and a name");
            let from = (secs.parse::<f64>().expect("a time") * f64::from(rate)) as usize;
            while got.len() / 2 + 160 <= from {
                got.extend(heard(&mut e, 160));
            }
            at.push_str(&format!("{} {name}\n", got.len() / 2));
            let (name, without) = name.split_once(" without ").unwrap_or((name, ""));
            let s = sounds.iter_mut().find(|s| s.name == name).unwrap_or_else(|| panic!("no {name}"));
            for pedal in without.split(' ').filter(|p| !p.is_empty()) {
                for (_, place) in &mut s.state {
                    *place = place.replace(&format!("@tangent-{pedal}\non\n"), &format!("@tangent-{pedal}\noff\n"));
                }
            }
            got.extend(load_amp_preset(&mut e, &seats, s));
        }
        while got.len() / 2 < frames {
            got.extend(heard(&mut e, 160));
        }
        std::fs::write(list.with_extension("at"), at).expect("the times");
        let bytes: Vec<u8> = got.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(list.with_extension("f32"), bytes).expect("what was heard");
    };
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| while let Some(l) = lists.get(next.fetch_add(1, Ordering::Relaxed)) { one(l) });
        }
    });
    println!("{} lists", lists.len());
}
