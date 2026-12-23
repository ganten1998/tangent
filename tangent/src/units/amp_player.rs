//! **The amp's forty presets under somebody else's hands**: a tool that plays
//! any sound there is through every one of them, at the sound's own rate, and
//! says what each costs.
//!
//! The bench beside it (`amp_bench.rs`) voices a preset on the parts in
//! `audition.rs`, at one rate. What a preset does on a part nobody voiced it on
//! is this one's question: the sounds come out of a folder, and what is heard
//! goes back into it, to be read by whatever reads it.
//!
//! ```text
//! PLAY=<folder> [ONLY="One Name, Another"] [PATCHES=<file.json>] [TAIL=2] [COUNT=1] \
//!   <binary> play_a_folder_through_the_presets --ignored --nocapture
//! ```
//!
//! `<folder>/in/<name>.<rate>.f32` is interleaved stereo, 32-bit float, no
//! header; `<folder>/out/<name>.<rate>/<preset>.f32` is what comes back.
//! `PATCHES` is a file as the bench reads it, played after the table's own, or
//! alone with `ONLY`. With `COUNT` nothing is written: one preset at a time on
//! one thread, and the instructions a second of sound takes, pedal by pedal.

use super::amp_bench::{candidates, each, shipped, word, Patch};
use crate::audition::BLOCK;
use crate::builtin_fx::{spec_for, BuiltinUnit, AMP_PATH};

/// The pedals that are on and the amp behind them, at any rate, each with its
/// name.
pub(super) fn chain_at(p: &Patch, rate: f32) -> Vec<(&'static str, BuiltinUnit)> {
    let pedals = p.heard().map(|b| (b.path, spec_for(b.path).expect("a pedal").create(rate, &b.values)));
    let mut out: Vec<(&'static str, BuiltinUnit)> = pedals.collect();
    out.push((AMP_PATH, spec_for(AMP_PATH).expect("the amp").create(rate, &p.amp)));
    out
}

/// A stereo sound through a chain, and `tail` seconds of what comes after;
/// `took` is told after each unit's block which one it was.
pub(super) fn through(
    chain: &mut [(&'static str, BuiltinUnit)],
    dry: &[f32],
    tail_frames: usize,
    mut took: impl FnMut(usize),
) -> Vec<f32> {
    let frames = dry.len() / 2 + tail_frames;
    let mut out = Vec::with_capacity(frames * 2);
    let (mut a, mut b) = (vec![vec![0.0f32; BLOCK]; 2], vec![vec![0.0f32; BLOCK]; 2]);
    for from in (0..frames).step_by(BLOCK) {
        let n = BLOCK.min(frames - from);
        for (c, side) in a.iter_mut().enumerate() {
            side.resize(n, 0.0);
            side.iter_mut().enumerate().for_each(|(i, v)| *v = dry.get((from + i) * 2 + c).copied().unwrap_or(0.0));
        }
        b.iter_mut().for_each(|side| side.resize(n, 0.0));
        took(usize::MAX);
        for (k, (_, unit)) in chain.iter_mut().enumerate() {
            unit.process(&a, n, &mut b);
            std::mem::swap(&mut a, &mut b);
            took(k);
        }
        out.extend((0..n).flat_map(|f| [a[0][f], a[1][f]]));
    }
    out
}

/// This process's instructions so far; nothing where nobody counts them.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(super) fn instructions() -> u64 {
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    let mut b = [0u64; 64];
    // SAFETY: flavor 4 writes 37 words.
    assert_eq!(unsafe { proc_pid_rusage(std::process::id() as i32, 4, b.as_mut_ptr()) }, 0);
    b[31]
}
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub(super) fn instructions() -> u64 {
    0
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// See the module.
#[test]
#[ignore = "a tool: PLAY names a folder of sounds"]
fn play_a_folder_through_the_presets() {
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let dir = std::path::PathBuf::from(env("PLAY").expect("PLAY names a folder"));
    let mut patches = shipped();
    if let Some(file) = env("PATCHES") {
        patches.extend(candidates(&std::fs::read_to_string(&file).expect("the candidates")).expect("the candidates"));
    }
    if let Some(only) = env("ONLY") {
        let only: Vec<&str> = only.split(',').map(str::trim).collect();
        patches.retain(|p| only.contains(&p.title().as_str()));
        assert!(!patches.is_empty(), "there is none of these: {only:?}");
    }
    let tail: f32 = env("TAIL").map_or(2.0, |v| v.parse().expect("TAIL in seconds"));
    let count = env("COUNT").is_some();
    let mut sounds: Vec<_> = std::fs::read_dir(dir.join("in")).expect("in").flatten().map(|f| f.path()).collect();
    sounds.retain(|f| f.extension().is_some_and(|e| e == "f32"));
    sounds.sort();
    for sound in sounds {
        let stem = sound.file_stem().expect("a name").to_string_lossy().into_owned();
        let rate: f32 = stem.rsplit_once('.').and_then(|(_, r)| r.parse().ok()).expect("<name>.<rate>.f32");
        let dry = floats(&std::fs::read(&sound).expect("a sound"));
        let tail = (tail * rate) as usize;
        if count {
            for p in &patches {
                let mut chain = chain_at(p, rate);
                let mut spent = vec![0u64; chain.len()];
                let mut last = 0;
                through(&mut chain, &dry, tail, |k| {
                    let now = instructions();
                    if k != usize::MAX {
                        spent[k] += now - last;
                    }
                    last = instructions();
                });
                let secs = (dry.len() / 2 + tail) as f64 / f64::from(rate);
                let each: Vec<String> =
                    chain.iter().zip(&spent).map(|((path, _), n)| format!("{} {:.0}", word(path), *n as f64 / secs / 1.0e6)).collect();
                println!("{stem}\t{}\t{:.0}\t{}", p.title(), spent.iter().sum::<u64>() as f64 / secs / 1.0e6, each.join(", "));
            }
            continue;
        }
        let to = dir.join("out").join(&stem);
        std::fs::create_dir_all(&to).expect("out");
        each(&patches, |p| {
            let heard = through(&mut chain_at(p, rate), &dry, tail, |_| {});
            let bytes: Vec<u8> = heard.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(to.join(format!("{}.f32", p.title())), bytes).expect("what is heard");
        });
        println!("{stem}: {} presets", patches.len());
    }
}
