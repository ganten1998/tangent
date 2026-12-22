//! **The renderer's surface, until its lane lands**: the names and the laws
//! of `tangent_melody::render`'s region calls, over a voice that is only made
//! louder or softer by how far it is moved. Dropped with the merge.

use tangent_melody::analysis::Analysis;
use tangent_melody::plan::PitchRegion;
use tangent_melody::render::Backend;

#[allow(dead_code)]
pub(super) struct Patch {
    pub start: u64,
    pub end: u64,
    pub samples: Vec<f32>,
}

impl Patch {
    pub fn lay(&self, out: &mut [f32], channels: usize) {
        let at = self.start as usize * channels;
        if let Some(to) = out.get_mut(at..at + self.samples.len()) {
            to.copy_from_slice(&self.samples);
        }
    }
}

pub(super) fn region_key(region: &PitchRegion, _backend: Backend) -> u64 {
    let head = [region.start, region.end, region.hop0];
    let deltas = region.delta_c.iter().map(|d| u64::from(d.to_bits()));
    head.into_iter().chain(deltas).fold(0xcbf2_9ce4_8422_2325, |h: u64, w| (h ^ w).wrapping_mul(0x0000_0100_0000_01b3))
}

pub(super) struct Renderer;

impl Renderer {
    pub fn new(_rate: u32) -> Self {
        Self
    }

    pub fn region(&mut self, interleaved: &[f32], channels: usize, a: &Analysis, r: &PitchRegion, _: Backend) -> Vec<Patch> {
        let (from, to) = (r.start as usize * channels, (r.end as usize * channels).min(interleaved.len()));
        let samples = interleaved[from..to]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let hop = (r.start as f64 + (i / channels) as f64) / a.hop_frames() - r.hop0 as f64;
                let delta = r.delta_c.get(hop.round().max(0.0) as usize).copied().unwrap_or(0.0);
                s * (1.0 - delta / 4800.0)
            })
            .collect();
        vec![Patch { start: r.start, end: r.end, samples }]
    }
}
