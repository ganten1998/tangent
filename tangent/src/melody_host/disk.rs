//! **What a decode was heard to hold, kept beside the song**: one file per
//! decode, range and rate in the project's `state/`.
//!
//! Listening to a three-minute take is seconds of work and its answer is a
//! few hundred kilobytes, so a project opened again reads it instead. **The
//! folder is a cache and nothing else**: every file in it can be deleted at
//! any time, a file that does not check out is listened to again, and nothing
//! a person made is kept only here (the edits are the document's).
//!
//! The name says what was heard, never which clip asked: two clips of one
//! file share one entry, and a take recorded over an old path has another
//! hash and so another name. The path it came from is inside, for the sweep.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tangent_melody::analysis::{Analysis, Detected, Range};

/// The first bytes of every file, and the layout's version after them.
const MAGIC: [u8; 4] = *b"TMEL";
const LAYOUT: u32 = 1;

/// **Where a project keeps them**: its `state/` folder and the file the
/// decode came from, spelled as the document spells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shelf {
    /// The project's own folder, the one the document lies in.
    pub project: PathBuf,
    /// The clip's path as the document has it, relative to `project`.
    pub file: String,
}

/// Whose analysis a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Name {
    pub content: u64,
    pub rate: u32,
    pub range: Range,
    /// The attacks its notes were split at, folded. They come from a detector
    /// with a version of its own, which nobody would think to count in
    /// [`tangent_melody::ALGO`]: another answer from it is another analysis.
    pub onsets: u64,
}

/// A range as the file's name and header spell it.
fn word(range: Range) -> &'static str {
    match range {
        Range::Voice => "voice",
        Range::Bass => "bass",
        Range::Instrument => "instrument",
    }
}

impl Shelf {
    fn state(&self) -> PathBuf {
        self.project.join("state")
    }

    fn at(&self, name: Name) -> PathBuf {
        let Name { content, rate, range, onsets } = name;
        let (range, algo) = (word(range), tangent_melody::ALGO);
        self.state().join(format!("melody-{content:016x}-{rate}-{range}-{algo}-{onsets:016x}.bin"))
    }

    /// The analysis kept under `name`, if there is one and all of it reads.
    pub fn read(&self, name: Name, frames: u64) -> Option<Analysis> {
        let a = unpack(&std::fs::read(self.at(name)).ok()?)?;
        (a.content == name.content && a.fits(name.rate, frames)).then_some(a)
    }

    /// **Keep it, whole or not at all**, and drop what it replaces: an entry
    /// for the same file, rate and range with other sound in it or split at
    /// other attacks, and one for a file that is no longer there.
    ///
    /// Never for a project that has no folder yet: making one here would be a
    /// project nobody asked to keep.
    pub fn write(&self, name: Name, a: &Analysis) -> bool {
        if !self.project.is_dir() || !a.done {
            return false;
        }
        let state = self.state();
        if std::fs::create_dir_all(&state).is_err() {
            return false;
        }
        let at = self.at(name);
        // Two workers may be keeping the same file under two ranges at once,
        // and the name before `.tmp` is each one's own.
        let tmp = at.with_extension("tmp");
        let kept = std::fs::write(&tmp, pack(a, name.range, &self.file)).is_ok() && std::fs::rename(&tmp, &at).is_ok();
        if kept {
            self.sweep(&at, name);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
        kept
    }

    fn sweep(&self, kept: &Path, name: Name) {
        let Ok(dir) = std::fs::read_dir(self.state()) else {
            return;
        };
        let ours = |p: &Path| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("melody-") && n.ends_with(".bin"))
        };
        for p in dir.flatten().map(|e| e.path()).filter(|p| p != kept && ours(p)) {
            let Some((rate, range, file)) = head(&p) else {
                // Cut short, or another layout's: a cache nobody can read.
                let _ = std::fs::remove_file(&p);
                continue;
            };
            let replaced = file == self.file && rate == name.rate && range == name.range;
            if replaced || !self.project.join(&file).exists() {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

/// Which decode a file is about: its rate, its range and its path, off the
/// front of it alone.
fn head(at: &Path) -> Option<(u32, Range, String)> {
    use std::io::Read;
    let mut front = Vec::new();
    std::fs::File::open(at).ok()?.take(8 * 1024).read_to_end(&mut front).ok()?;
    let mut r = Reader(&front);
    let h = r.head()?;
    Some((h.rate, h.range, h.file))
}

struct Head {
    rate: u32,
    frames: u64,
    content: u64,
    range: Range,
    hop_s: f64,
    file: String,
}

/// FNV-1a over the bytes: a file cut short or altered is heard again.
fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// A curve with holes in it: a bit per hop, then only the hops that hold a
/// number. Half a sung take is silence and consonants.
fn put_curve(out: &mut Vec<u8>, curve: &[f32]) {
    for eight in curve.chunks(8) {
        out.push(eight.iter().enumerate().fold(0, |b, (i, v)| b | (u8::from(!v.is_nan()) << i)));
    }
    for v in curve.iter().filter(|v| !v.is_nan()) {
        out.extend(v.to_le_bytes());
    }
}

/// **An analysis as bytes.** Every number keeps its bits: the plan made from
/// a kept analysis has the same signature as the plan made from a fresh one,
/// so the renders are the same renders.
fn pack(a: &Analysis, range: Range, file: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + file.len() + a.hops() * 7 + a.notes.len() * 32);
    out.extend(MAGIC);
    out.extend(LAYOUT.to_le_bytes());
    out.extend(a.rate.to_le_bytes());
    out.extend(a.frames.to_le_bytes());
    out.extend(a.content.to_le_bytes());
    out.push(Range::ALL.iter().position(|r| *r == range).unwrap_or(0) as u8);
    out.extend(a.hop_s.to_le_bytes());
    out.extend((file.len() as u32).to_le_bytes());
    out.extend(file.as_bytes());
    out.extend((a.hops() as u32).to_le_bytes());
    put_curve(&mut out, &a.f0_cents);
    out.extend(a.voiced.iter());
    out.extend(a.energy_db.iter().map(|e| e.to_le_bytes()[0]));
    out.push(u8::from(a.alt_cents.is_some()));
    if let Some(alt) = &a.alt_cents {
        put_curve(&mut out, alt);
    }
    out.extend((a.notes.len() as u32).to_le_bytes());
    for n in a.notes.iter() {
        for f in [n.start, n.vowel, n.end] {
            out.extend(f.to_le_bytes());
        }
        out.extend(n.centre_c.to_le_bytes());
        out.extend(n.confidence.to_le_bytes());
    }
    let check = sum(&out);
    out.extend(check.to_le_bytes());
    out
}

/// What is left of a file being read. Every step answers `None` past the end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(now)
    }

    fn word<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u32(&mut self) -> Option<u32> {
        self.word().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.word().map(u64::from_le_bytes)
    }

    fn f32(&mut self) -> Option<f32> {
        self.word().map(f32::from_le_bytes)
    }

    fn head(&mut self) -> Option<Head> {
        if self.word()? != MAGIC || self.u32()? != LAYOUT {
            return None;
        }
        let (rate, frames, content) = (self.u32()?, self.u64()?, self.u64()?);
        let range = *Range::ALL.get(usize::from(self.word::<1>()?[0]))?;
        let hop_s = self.word().map(f64::from_le_bytes)?;
        let len = self.u32()? as usize;
        let file = String::from_utf8(self.take(len)?.to_vec()).ok()?;
        Some(Head { rate, frames, content, range, hop_s, file })
    }

    fn curve(&mut self, hops: usize) -> Option<Arc<[f32]>> {
        let holds = self.take(hops.div_ceil(8))?;
        (0..hops).map(|h| if holds[h / 8] >> (h % 8) & 1 == 1 { self.f32() } else { Some(f32::NAN) }).collect()
    }
}

/// The analysis in a file's bytes, if all of it is there.
fn unpack(bytes: &[u8]) -> Option<Analysis> {
    let (body, check) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if sum(body).to_le_bytes() != check {
        return None;
    }
    let mut r = Reader(body);
    let Head { rate, frames, content, hop_s, .. } = r.head()?;
    let hops = r.u32()? as usize;
    let f0_cents = r.curve(hops)?;
    let voiced = Arc::from(r.take(hops)?);
    let energy_db = r.take(hops)?.iter().map(|b| i8::from_le_bytes([*b])).collect();
    let alt_cents = if r.word::<1>()? == [1] { Some(r.curve(hops)?) } else { None };
    let count = r.u32()? as usize;
    let notes = (0..count)
        .map(|_| {
            let (start, vowel, end) = (r.u64()?, r.u64()?, r.u64()?);
            Some(Detected { start, vowel, end, centre_c: r.f32()?, confidence: r.f32()? })
        })
        .collect::<Option<Arc<[Detected]>>>()?;
    let analysed_to_s = if rate == 0 { 0.0 } else { frames as f64 / f64::from(rate) };
    Some(Analysis { rate, frames, content, hop_s, f0_cents, voiced, energy_db, alt_cents, notes, analysed_to_s, done: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(content: u64) -> Analysis {
        let f0 = |h: usize| if h % 7 < 4 { 6_000.25 + h as f32 / 3.0 } else { f32::NAN };
        Analysis {
            rate: 48_000,
            frames: 48_000,
            content,
            hop_s: tangent_melody::HOP_S,
            f0_cents: (0..201).map(f0).collect(),
            voiced: (0..201).map(|h| h as u8).collect(),
            energy_db: (0..201).map(|h| (h as i32 - 128).clamp(-128, 0) as i8).collect(),
            alt_cents: Some((0..201).map(|h| f0(h + 3)).collect()),
            notes: Arc::from([Detected { start: 5, vowel: 70, end: 9_000, centre_c: 6_000.1, confidence: 0.7 }]),
            analysed_to_s: 1.0,
            done: true,
        }
    }

    fn bits(a: &Analysis) -> (Vec<u32>, Vec<u32>, Vec<u8>, Vec<i8>) {
        let of = |c: &[f32]| c.iter().map(|v| v.to_bits()).collect();
        (of(&a.f0_cents), of(a.alt_cents.as_ref().expect("the second curve")), a.voiced.to_vec(), a.energy_db.to_vec())
    }

    /// **What was kept is what was heard, to the bit, or it is nothing**: a
    /// file cut anywhere, and one with any one byte changed, does not read.
    /// Undone (the sum not compared), a changed pitch reads as a pitch.
    #[test]
    fn a_kept_answer_reads_whole_or_not_at_all() {
        let a = heard(9);
        let kept = pack(&a, Range::Bass, "media/a take.wav");
        let b = unpack(&kept).expect("what was just written");
        assert_eq!((b.rate, b.frames, b.content, b.hop_s.to_bits()), (a.rate, a.frames, a.content, a.hop_s.to_bits()));
        assert_eq!(bits(&a), bits(&b));
        assert_eq!((&a.notes, a.analysed_to_s, b.done), (&b.notes, b.analysed_to_s, true));
        assert!((0..kept.len()).all(|n| unpack(&kept[..n]).is_none()), "half a file read as a whole one");
        for n in 0..kept.len() {
            let mut hurt = kept.clone();
            hurt[n] ^= 0x10;
            assert!(unpack(&hurt).is_none(), "byte {n} may be anything");
        }
    }

    /// **The folder keeps what the project's files hold now**: one answer a
    /// file, rate and range, none for a file that is gone, and nobody else's
    /// files touched.
    /// Undone (no sweep), seven files stand where four belong.
    #[test]
    fn an_answer_goes_with_the_sound_it_is_about() {
        let project = std::env::temp_dir().join(format!("tangent-melody-{}-sweep", std::process::id()));
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(project.join("media")).expect("a project");
        for f in ["a.wav", "b.wav", "gone.wav"] {
            std::fs::write(project.join("media").join(f), b"x").expect("a file");
        }
        let shelf = |file: &str| Shelf { project: project.clone(), file: format!("media/{file}") };
        let name = |content: u64, range: Range| Name { content, rate: 48_000, range, onsets: 1 };
        let foreign = project.join("state/pstate-keep.bin");
        std::fs::create_dir_all(project.join("state")).expect("its state");
        std::fs::write(&foreign, b"not ours").expect("a foreign file");
        std::fs::write(project.join("state/melody-torn.bin"), b"TM").expect("a torn one");

        assert!(shelf("gone.wav").write(name(1, Range::Voice), &heard(1)));
        std::fs::remove_file(project.join("media/gone.wav")).expect("the file goes");
        assert!(shelf("a.wav").write(name(2, Range::Voice), &heard(2)));
        assert!(shelf("a.wav").write(name(2, Range::Bass), &heard(2)));
        assert!(shelf("b.wav").write(name(3, Range::Voice), &heard(3)));
        // `b.wav` is recorded over.
        assert!(shelf("b.wav").write(name(4, Range::Voice), &heard(4)));
        let left = std::fs::read_dir(project.join("state")).expect("the folder").count();
        assert_eq!(left, 4, "two ranges of one file, one of another, and somebody else's");
        assert!(foreign.exists());
        assert!(shelf("a.wav").read(name(2, Range::Bass), 48_000).is_some());
        assert!(shelf("b.wav").read(name(3, Range::Voice), 48_000).is_none());
        // A decode of another length is not this one, whatever its name says.
        assert!(shelf("b.wav").read(name(4, Range::Voice), 47_999).is_none());
        let _ = std::fs::remove_dir_all(&project);
    }
}
