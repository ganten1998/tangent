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
        let Name { content, rate, range } = name;
        self.state().join(format!("melody-{content:016x}-{rate}-{}-{}.bin", word(range), tangent_melody::ALGO))
    }

    /// The analysis kept under `name`, if there is one and all of it reads.
    pub fn read(&self, name: Name, frames: u64) -> Option<Analysis> {
        let a = unpack(&std::fs::read(self.at(name)).ok()?)?;
        (a.content == name.content && a.fits(name.rate, frames)).then_some(a)
    }

    /// **Keep it, whole or not at all**, and drop what it replaces: an entry
    /// for the same file, rate and range with other sound in it, and one for
    /// a file that is no longer there.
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
