//! The late part of a long response, convolved in blocks eight times as
//! long as the title's and eight times less often.
//!
//! The uniform method reads every partition of the response, and the block
//! heard that long ago, at every block: 16 KB a partition, more than the
//! caches hold for a few long responses, so its time is the memory's. What
//! the response says [`LONG`] samples and more after a sound can wait until
//! that many samples have come: their spectra are then read once for eight
//! blocks. The output is the same convolution at the same time; nothing is
//! delayed.
//!
//! The partitions are given as spectra of windows of 2048 samples, each
//! half over the one before ([`response_of`]): only a response whose
//! windows do agree is split.
#![forbid(unsafe_code)]

use std::sync::OnceLock;

use super::BLOCK_SIZE;
use super::fft::{FFT_SIZE, IFFT_SCALE, Spectrum, bit_reverse_swap, c2r_pack, fft_plan, fft1024};

/// The title's blocks in a long one.
const BLOCKS: usize = 8;
pub(super) const LONG: usize = BLOCKS * BLOCK_SIZE;
/// Shorter responses are left whole.
pub(super) const WORTH: usize = 3 * BLOCKS;
/// How far, of the response's energy, its windows may disagree.
const AGREE: f64 = 1e-8;

/// A spectrum of [`LONG`] bins; the last one (Nyquist), real, in `im[0]`.
#[derive(Clone)]
struct Bins {
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Bins {
    fn zero() -> Self {
        Self { re: vec![0.0; LONG], im: vec![0.0; LONG] }
    }
}

struct Plan {
    reversed: Vec<u16>,
    /// Entries `half..2 * half`: the turns of the stage of that half.
    turns: Bins,
    /// `exp(-i pi k / LONG)`.
    split: Bins,
}

fn plan() -> &'static Plan {
    static PLAN: OnceLock<Plan> = OnceLock::new();
    PLAN.get_or_init(|| {
        let shift = u16::BITS - LONG.trailing_zeros();
        let mut turns = Bins::zero();
        let mut half = 1;
        while half < LONG {
            for k in 0..half {
                let (sin, cos) = (std::f64::consts::PI * k as f64 / half as f64).sin_cos();
                (turns.re[half + k], turns.im[half + k]) = (cos as f32, -sin as f32);
            }
            half *= 2;
        }
        let mut split = Bins::zero();
        for k in 0..LONG {
            let (sin, cos) = (std::f64::consts::PI * k as f64 / LONG as f64).sin_cos();
            (split.re[k], split.im[k]) = (cos as f32, -sin as f32);
        }
        Plan { reversed: (0..LONG).map(|i| (i as u16).reverse_bits() >> shift).collect(), turns, split }
    })
}

/// The complex transform of [`LONG`] points, forward, not scaled.
#[inline(always)]
fn transform(plan: &Plan, re: &mut [f32], im: &mut [f32]) {
    for (i, &j) in plan.reversed.iter().enumerate() {
        let j = usize::from(j);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    for (r, i) in re.as_chunks_mut::<2>().0.iter_mut().zip(im.as_chunks_mut::<2>().0) {
        *r = [r[0] + r[1], r[0] - r[1]];
        *i = [i[0] + i[1], i[0] - i[1]];
    }
    let mut half = 2;
    while half < LONG {
        let (wr, wi) = (&plan.turns.re[half..2 * half], &plan.turns.im[half..2 * half]);
        for (r, i) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
            let (ar, br) = r.split_at_mut(half);
            let (ai, bi) = i.split_at_mut(half);
            for (((((ar, ai), br), bi), wr), wi) in ar.iter_mut().zip(ai).zip(br).zip(bi).zip(wr).zip(wi) {
                let tr = *br * wr - *bi * wi;
                let ti = *br * wi + *bi * wr;
                (*br, *bi) = (*ar - tr, *ai - ti);
                (*ar, *ai) = (*ar + tr, *ai + ti);
            }
        }
        half *= 2;
    }
}

/// The spectrum of `2 * LONG` real samples.
#[inline(always)]
fn spectrum_of(plan: &Plan, samples: &[f32], out: &mut Bins) {
    for (k, pair) in samples.as_chunks::<2>().0.iter().enumerate().take(LONG) {
        (out.re[k], out.im[k]) = (pair[0], pair[1]);
    }
    transform(plan, &mut out.re, &mut out.im);
    let (r0, i0) = (out.re[0], out.im[0]);
    (out.re[0], out.im[0]) = (r0 + i0, r0 - i0);
    for k in 1..=LONG / 2 {
        let n = LONG - k;
        let (ar, ai, br, bi) = (out.re[k], out.im[k], out.re[n], out.im[n]);
        // The even samples' spectrum, and the odd ones' turned by a sample.
        let (er, ei) = (0.5 * (ar + br), 0.5 * (ai - bi));
        let (or, oi) = (0.5 * (ai + bi), 0.5 * (br - ar));
        let (c, s) = (plan.split.re[k], plan.split.im[k]);
        let (tr, ti) = (or * c - oi * s, or * s + oi * c);
        (out.re[k], out.im[k]) = (er + tr, ei + ti);
        (out.re[n], out.im[n]) = (er - tr, ti - ei);
    }
}

/// The last [`LONG`] of the `2 * LONG` samples with the spectrum `bins`,
/// which is used up.
#[inline(always)]
fn samples_of(plan: &Plan, bins: &mut Bins, out: &mut [f32]) {
    let (dc, ny) = (bins.re[0], bins.im[0]);
    (bins.re[0], bins.im[0]) = (0.5 * (dc + ny), 0.5 * (dc - ny));
    for k in 1..=LONG / 2 {
        let n = LONG - k;
        let (ar, ai, br, bi) = (bins.re[k], bins.im[k], bins.re[n], bins.im[n]);
        let (er, ei) = (0.5 * (ar + br), 0.5 * (ai - bi));
        let (tr, ti) = (0.5 * (ar - br), 0.5 * (ai + bi));
        let (c, s) = (plan.split.re[k], -plan.split.im[k]);
        let (or, oi) = (tr * c - ti * s, tr * s + ti * c);
        (bins.re[k], bins.im[k]) = (er - oi, ei + or);
        (bins.re[n], bins.im[n]) = (er + oi, or - ei);
    }
    // The inverse: the forward transform with the two parts exchanged.
    transform(plan, &mut bins.im, &mut bins.re);
    let scale = 1.0 / LONG as f32;
    for (pair, k) in out.as_chunks_mut::<2>().0.iter_mut().zip(LONG / 2..) {
        *pair = [bins.re[k] * scale, bins.im[k] * scale];
    }
}

#[inline(always)]
fn add_product(sum: &mut Bins, x: &Bins, h: &Bins) {
    let (r0, i0) = (sum.re[0] + x.re[0] * h.re[0], sum.im[0] + x.im[0] * h.im[0]);
    let (sr, si) = (&mut sum.re[..LONG], &mut sum.im[..LONG]);
    let (xr, xi, hr, hi) = (&x.re[..LONG], &x.im[..LONG], &h.re[..LONG], &h.im[..LONG]);
    for b in 0..LONG {
        sr[b] += xr[b] * hr[b] - xi[b] * hi[b];
        si[b] += xr[b] * hi[b] + xi[b] * hr[b];
    }
    (sr[0], si[0]) = (r0, i0);
}

/// The samples of a partition's window, as the uniform method hears them.
pub(super) fn window_of(part: &Spectrum) -> [f32; FFT_SIZE] {
    let plan = fft_plan();
    let mut buf = Box::new(part.clone());
    c2r_pack(&mut buf, plan);
    bit_reverse_swap(&mut buf, plan);
    fft1024::<true, false>(&mut buf, plan);
    std::array::from_fn(|i| if i % 2 == 0 { buf.re[i / 2] } else { buf.im[i / 2] } * IFFT_SCALE)
}

/// The response whose windows the partitions are the spectra of: window `p`
/// has the samples from `(p - 1) * BLOCK_SIZE` on. `Err` with how far the
/// windows disagree (a share of the energy) where they are not those of one
/// response. (The spectra lack the Nyquist bin: an alternating sample of one
/// size over the window, left out of the comparison.)
pub(super) fn response_of(parts: &[Spectrum]) -> Result<Vec<f32>, f64> {
    let mut response = Vec::with_capacity(parts.len() * BLOCK_SIZE);
    let (mut energy, mut off) = (0.0f64, 0.0f64);
    for (p, part) in parts.iter().enumerate() {
        let window = window_of(part);
        let (early, late) = window.split_at(BLOCK_SIZE);
        // (Sample 0 of a window is never heard.)
        let before = |i: usize| if p == 0 { 0.0 } else { response[(p - 1) * BLOCK_SIZE + i] };
        let sign = |i: usize| if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let swing = (1..BLOCK_SIZE).map(|i| sign(i) * f64::from(early[i] - before(i))).sum::<f64>() / (BLOCK_SIZE - 1) as f64;
        for i in 1..BLOCK_SIZE {
            let d = f64::from(early[i] - before(i)) - sign(i) * swing;
            off += d * d;
            energy += f64::from(early[i]).powi(2) + f64::from(late[i]).powi(2);
        }
        response.extend_from_slice(late);
    }
    let share = if energy > 0.0 { off / energy } else { 0.0 };
    if share <= AGREE { Ok(response) } else { Err(share) }
}

pub(super) struct Tail {
    parts: Vec<Bins>,
    /// The spectra of the long blocks heard, newest at `newest`; none of a silent one.
    heard: Vec<Option<Bins>>,
    spare: Vec<Bins>,
    newest: usize,
    /// The long block before and the one coming in, `at` blocks of it in.
    input: Vec<f32>,
    at: usize,
    sum: Bins,
    summed: bool,
    /// What the long block before makes heard during this one.
    out: Vec<f32>,
    sounds: bool,
}

impl Tail {
    /// The part of `response` from sample [`LONG`] on.
    pub(super) fn new(response: &[f32]) -> Option<Self> {
        let late = response.get(LONG..).filter(|l| !l.is_empty())?;
        let plan = plan();
        let parts: Vec<Bins> = late
            .chunks(LONG)
            .map(|chunk| {
                let mut samples = vec![0.0; 2 * LONG];
                samples[..chunk.len()].copy_from_slice(chunk);
                let mut bins = Bins::zero();
                spectrum_of(plan, &samples, &mut bins);
                bins
            })
            .collect();
        Some(Self {
            heard: vec![None; parts.len()],
            parts,
            spare: Vec::new(),
            newest: 0,
            input: vec![0.0; 2 * LONG],
            at: 0,
            sum: Bins::zero(),
            summed: false,
            out: vec![0.0; LONG],
            sounds: false,
        })
    }

    /// What the late part adds to the block about to be given, if anything.
    pub(super) fn now(&self) -> Option<&[f32]> {
        self.sounds.then(|| &self.out[self.at * BLOCK_SIZE..][..BLOCK_SIZE])
    }

    /// Takes the block just convolved, and does an eighth of the work of the
    /// next long block; with the last of the eight, what needs that block.
    pub(super) fn take(&mut self, block: &[f32; BLOCK_SIZE]) {
        self.input[LONG + self.at * BLOCK_SIZE..][..BLOCK_SIZE].copy_from_slice(block);
        let older = self.parts.len() - 1;
        for j in 1 + older * self.at / BLOCKS..1 + older * (self.at + 1) / BLOCKS {
            // At `newest` is the block before the one coming in.
            let slot = (self.newest + self.heard.len() + 1 - j) % self.heard.len();
            if let Some(x) = &self.heard[slot] {
                self.summed = true;
                add_product(&mut self.sum, x, &self.parts[j]);
            }
        }
        self.at += 1;
        if self.at < BLOCKS {
            return;
        }
        self.at = 0;
        self.newest = (self.newest + 1) % self.heard.len();
        let mut spectrum = self.heard[self.newest].take().or_else(|| self.spare.pop());
        // (The window has the long block before too.)
        if self.input.iter().any(|&s| s != 0.0) {
            let mut x = spectrum.take().unwrap_or_else(Bins::zero);
            spectrum_of(plan(), &self.input, &mut x);
            add_product(&mut self.sum, &x, &self.parts[0]);
            self.summed = true;
            self.heard[self.newest] = Some(x);
        }
        self.spare.extend(spectrum);
        self.sounds = self.summed;
        if self.summed {
            samples_of(plan(), &mut self.sum, &mut self.out);
            self.sum.re.fill(0.0);
            self.sum.im.fill(0.0);
            self.summed = false;
        }
        self.input.copy_within(LONG.., 0);
    }
}
