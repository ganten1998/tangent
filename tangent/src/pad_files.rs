//! **A pad's sample file written again under a name that was another
//! sample's.**
//!
//! A run of kit steps takes away the samples of the kits it has left
//! (`tangent-ui`'s `app_step.rs`), so a later kit can bring a file under a
//! name that is free again. Everything here that remembers a file remembers it
//! by its path: the decoded sample, a refusal, and a decode still in the
//! crew's hands. Each of them is about the file that is gone, and the pad
//! would play the kick of a kit two steps back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The files a decode is still out for that are not what they were when it
/// was handed over.
#[derive(Default)]
pub(crate) struct Rewritten(HashSet<PathBuf>);

impl Rewritten {
    /// `files` hold something else now. What was decoded, refused and said
    /// about them goes, and an answer `reading` still has out is marked.
    pub fn note<D>(
        &mut self,
        files: Vec<PathBuf>,
        decoded: &mut HashMap<PathBuf, D>,
        refused: &mut HashSet<PathBuf>,
        why: &mut HashMap<PathBuf, String>,
        reading: impl Fn(&Path) -> bool,
    ) {
        for file in files {
            decoded.remove(&file);
            refused.remove(&file);
            why.remove(&file);
            if reading(&file) {
                self.0.insert(file);
            }
        }
    }

    /// Whether the answer that has just come back for `file` is about what
    /// was there before. Asked once an answer: the next one is about what is
    /// there now.
    pub fn stale(&mut self, file: &Path) -> bool {
        self.0.remove(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A name written again is a file nobody has read.** What was decoded
    /// from it and what was refused of it are forgotten, the files beside it
    /// are not, and the answer to a read that was out is passed over once.
    ///
    /// Undone (`decoded.remove` taken out), the pad plays the sample before.
    #[test]
    fn a_file_written_again_is_not_the_one_that_was_read() {
        let kick = PathBuf::from("media/Kick.wav");
        let snare = PathBuf::from("media/Snare.wav");
        let hat = PathBuf::from("media/Hat.wav");
        let mut decoded: HashMap<PathBuf, u8> = [(kick.clone(), 1), (hat.clone(), 3)].into();
        let mut refused: HashSet<PathBuf> = [snare.clone()].into();
        let mut why: HashMap<PathBuf, String> = [(snare.clone(), "gone".to_owned())].into();
        let mut again = Rewritten::default();
        again.note(vec![kick.clone(), snare.clone()], &mut decoded, &mut refused, &mut why, |p| p == kick);
        assert!(!decoded.contains_key(&kick), "the sample before is still played");
        assert!(refused.is_empty() && why.is_empty(), "the file is refused for one that is gone");
        assert_eq!(decoded.get(&hat), Some(&3), "a file nobody wrote was forgotten");
        assert!(again.stale(&kick), "the read that was out landed as the new file");
        assert!(!again.stale(&kick), "the read of the new file was passed over too");
        assert!(!again.stale(&snare), "a file nobody was reading is waited for");
    }
}
