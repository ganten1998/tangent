//! **The Verb's face draws the kernel's own maps.** Its crate cannot see this
//! one, so `tangent-ui`'s `faces_verb` restates what it needs: the categories
//! and their noons, where TIME and PRE-DELAY stand, the ids, and the shape of
//! the list the tail's picture arrives in. This holds every one of them to the
//! kernel, for tests alone.
//!
//! The face's own tests draw a picture worked out a second time, and that one
//! is held here too, read out of the very file they use: without it they would
//! go on passing on a tail that nobody has.

use super::verb::{self, VerbParams};
use tangent_ui::faces_verb as face;

#[path = "../../../tangent-ui/src/faces_verb_fixture.rs"]
mod fixture;

/// The dials at rest, and enough other places to turn every one of them both
/// ways in every category.
fn settings() -> Vec<[f32; 16]> {
    let rest: [f32; 16] = std::array::from_fn(|i| fixture::TABLE[i].2);
    let mut out = Vec::new();
    for kind in 0..7 {
        let mut at = rest;
        at[0] = kind as f32 / 6.0;
        out.push(at);
        for id in 1..16 {
            for v in [0.0, 0.15, 0.7, 1.0] {
                let mut one = at;
                one[id] = v;
                out.push(one);
            }
        }
    }
    out
}

/// Every number the face restates is the kernel's.
///
/// Revert check, performed: the Dome's noon at 4 s in the face, and it is
/// named here.
#[test]
fn the_verbs_face_restates_the_kernels_maps() {
    assert_eq!(face::KIND_LABELS, verb::KIND_LABELS);
    assert_eq!(face::TIME_NOON, verb::TIME_NOON);
    assert_eq!(face::PICTURE_COLUMNS, verb::PICTURE_COLUMNS);
    assert_eq!(face::PICTURE_SPAN, verb::PICTURE_SPAN);
    for i in 0..=100 {
        let v = i as f32 / 100.0;
        assert_eq!(face::kind_of(v), verb::kind_of(v), "the category at {v}");
        assert!((face::predelay_s(v) - verb::predelay_s(v)).abs() < 1.0e-6);
        assert!((face::predelay_at(verb::predelay_s(v)) - v).abs() < 1.0e-4, "PRE-DELAY back at {v}");
        assert!((face::edge_s(v) / verb::edge_s(v) - 1.0).abs() < 1.0e-5, "EDGE at {v}");
        for kind in 0..7 {
            let s = verb::time_s(kind, v);
            assert!((face::time_s(kind, v) / s - 1.0).abs() < 1.0e-5, "TIME at {v}");
            assert!((face::time_at(kind, s) - v).abs() < 1.0e-4, "TIME back at {v}");
        }
    }
    // Which dial an id is: turn each in the kernel's own struct and see that
    // it is the field the face's name for it says.
    let at = |id: u32| {
        let mut p = VerbParams::from_values(&[0.0; 16]);
        *p.dial_mut(id).expect("sixteen dials") = 1.0;
        p
    };
    assert_eq!(at(face::P_KIND).kind, 1.0);
    assert_eq!(at(face::P_TIME).time, 1.0);
    assert_eq!(at(face::P_SIZE).size, 1.0);
    assert_eq!(at(face::P_PREDELAY).predelay, 1.0);
    assert_eq!(at(face::P_TONE).tone, 1.0);
    assert_eq!(at(face::P_BASS).bass, 1.0);
    assert_eq!(at(face::P_LOW_CUT).low_cut, 1.0);
    assert_eq!(at(face::P_DISTANCE).distance, 1.0);
    assert_eq!(at(face::P_ECHO).echo, 1.0);
    assert_eq!(at(face::P_CHIRP).chirp, 1.0);
    assert_eq!(at(face::P_SHAPE).shape, 1.0);
    assert_eq!(at(face::P_EDGE).edge, 1.0);
    assert_eq!(at(face::P_DRIVE).drive, 1.0);
    assert_eq!(at(face::P_MOTION).motion, 1.0);
    assert_eq!(at(face::P_WIDTH).width, 1.0);
    assert_eq!(at(face::P_MIX).mix, 1.0);
    assert!(VerbParams::default().dial_mut(face::ID_CEILING as u32).is_none());
}

/// The picture the face's tests draw is the one the kernel makes, and the
/// face reads the kernel's: at rest, and with every dial at four places in
/// every category.
///
/// Revert check, performed: a tail that falls 50 dB in TIME in the restated
/// one, and the first Room is named.
#[test]
fn the_picture_the_face_is_tested_with_is_the_kernels() {
    let rest = VerbParams::default();
    let table = VerbParams::from_values(&fixture::TABLE.map(|t| t.2));
    assert_eq!(verb::picture(&rest), verb::picture(&table), "a fresh Verb");
    for at in settings() {
        let (kernels, tests) = (verb::picture(&VerbParams::from_values(&at)), fixture::picture(&at));
        assert_eq!(kernels.len(), tests.len(), "{at:?}");
        assert!(face::Picture::read(&kernels).is_some(), "the face will not read {at:?}");
        for (i, (k, t)) in kernels.iter().zip(&tests).enumerate() {
            // Seconds in the span, in the wait for the first of it and in the
            // strokes' feet and heads, dB in everything else.
            let strokes = 4 + 3 * verb::PICTURE_COLUMNS;
            let seconds = i == 0 || i == 3 || (i >= strokes && (i - strokes) % 3 != 1);
            let near = if seconds { 1.0e-4 } else { 0.05 };
            assert!((k - t).abs() < near, "{at:?}: number {i} is {k} and the tests draw {t}");
        }
    }
}
