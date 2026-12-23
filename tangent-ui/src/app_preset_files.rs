//! **What a preset holds that is no knob**: the file a sampler's plays, and
//! the levels a denoiser's has learned. Whether the panel stands on it.
//! Putting it back is the landing's (`app_presets.rs`, `turn_unit`).

use super::TangentApp;
use crate::ports::{BaySettings, PresetLoaded};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

/// Two learned levels that are one: far below what an ear or a face tells
/// apart, above what a number loses on its way through a file.
const ONE_LEVEL: f32 = 1.0e-4;

/// How much of each end of two files is compared before they are called one.
const ENDS: u64 = 64 * 1024;

/// **Whether two paths are one sample**: the same file, or a copy of it. A
/// copy is as long as what it was made from and begins and ends as it does,
/// and a recording that agrees with another in all three is that recording.
fn one_sample(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let len = |p: &Path| std::fs::metadata(p).ok().filter(std::fs::Metadata::is_file).map(|m| m.len());
    let Some(long) = len(a).filter(|n| Some(*n) == len(b)) else {
        return false;
    };
    let ends = |p: &Path| -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(p)?;
        let mut read = Vec::new();
        file.by_ref().take(ENDS).read_to_end(&mut read)?;
        file.seek(SeekFrom::Start(long.saturating_sub(ENDS)))?;
        file.take(ENDS).read_to_end(&mut read)?;
        Ok(read)
    };
    matches!((ends(a), ends(b)), (Ok(a), Ok(b)) if a == b)
}

impl TangentApp {
    /// **Whether the sampler standing at `stands` plays the file `p` names.**
    ///
    /// The preset names its file where it was saved, and the bay plays the
    /// copy a load brought into this project, so the two paths agree only in
    /// the project the preset was saved in; anywhere else the files are asked
    /// (`one_sample`). The strip asks this every frame, so an answer is kept
    /// until the presets are read again.
    pub(super) fn sample_stands(&self, stands: &BaySettings, p: &PresetLoaded) -> bool {
        if p.sample.is_empty() {
            return true;
        }
        let plays = stands.extra.iter().find(|(k, v)| k == "sample_path" && !v.is_empty());
        let Some((plays, doc)) = plays.map(|(_, v)| v).zip(self.kit_doc()) else {
            return false;
        };
        let both = (crate::drumpad::resolve(&doc, plays), PathBuf::from(&p.sample));
        let known = self.steps.one_sample.borrow().get(&both).copied();
        known.unwrap_or_else(|| {
            let one = one_sample(&both.0, &both.1);
            self.steps.one_sample.borrow_mut().insert(both, one);
            one
        })
    }

    /// The presets were read again, and the files they name may have changed
    /// with them.
    pub(super) fn forget_one_samples(&mut self) {
        self.steps.one_sample.get_mut().clear();
    }
}

/// `key` said as `value` where it was said before, or at the end where it was
/// not: the lines keep the order the unit has them in.
pub(super) fn put_line(lines: &mut Vec<(String, String)>, key: &str, value: String) {
    match lines.iter_mut().find(|(k, _)| k == key) {
        Some(line) => line.1 = value,
        None => lines.push((key.to_owned(), value)),
    }
}

/// Whether two units' lines say the same, in whatever order: the host writes a
/// file's lines after the ones it left alone, and a bay is no other bay for it.
pub(super) fn same_lines(a: &[(String, String)], b: &[(String, String)]) -> bool {
    a.len() == b.len() && a.iter().all(|line| b.contains(line))
}

/// Whether the unit standing at `stands` has the levels `p` holds, or `p`
/// holds none: a preset saved before anything was learned leaves what this
/// track has learned alone, for its knobs are what it is for.
pub(super) fn levels_stand(stands: &BaySettings, p: &PresetLoaded) -> bool {
    let level = |v: &str| v.parse::<f32>().ok();
    p.extra.is_empty()
        || (p.extra.len() == stands.extra.len()
            && p.extra.iter().all(|(k, v)| {
                let has = stands.extra.iter().find(|(s, _)| s == k).map(|(_, v)| v);
                has.is_some_and(|has| has == v || matches!((level(has), level(v)), (Some(a), Some(b)) if (a - b).abs() < ONE_LEVEL))
            }))
}
