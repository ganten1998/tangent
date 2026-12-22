//! **What a preset holds that is no knob**: the file a sampler's plays, and
//! the levels a denoiser's has learned. Whether the panel stands on it, and
//! putting the levels back.

use super::TangentApp;
use crate::desk_id::SeatBay;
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

    /// **The levels `p` was saved with, on the denoiser in `bay`.** A preset
    /// that was saved before anything was learned holds none, and leaves what
    /// this track has learned alone: its knobs are what it is for.
    ///
    /// They go as settings do (`send_settings`) and not as knobs, because a
    /// unit reads them as it is built.
    pub(super) fn land_preset_levels(&mut self, bay: SeatBay, p: &PresetLoaded) {
        let Some(stands) = self.settings_now(bay).filter(|s| s.path == p.unit && !levels_stand(s, p)) else {
            return;
        };
        self.send_settings(BaySettings { extra: p.extra.clone(), ..stands });
    }
}

/// Whether the unit standing at `stands` has the levels `p` holds, or `p`
/// holds none.
pub(super) fn levels_stand(stands: &BaySettings, p: &PresetLoaded) -> bool {
    let level = |v: &str| v.parse::<f32>().ok();
    p.extra.is_empty()
        || (p.extra.len() == stands.extra.len()
            && p.extra.iter().all(|(k, v)| {
                let has = stands.extra.iter().find(|(s, _)| s == k).map(|(_, v)| v);
                has.is_some_and(|has| has == v || matches!((level(has), level(v)), (Some(a), Some(b)) if (a - b).abs() < ONE_LEVEL))
            }))
}
