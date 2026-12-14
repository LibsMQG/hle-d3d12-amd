//! Decoded sound kept for the next time it is played (`HLE_SOUND_STORE`).
//!
//! In the city the title decodes about 7,000 Opus packets a second (a third
//! of a processor), and 80 to 90 % of them are packets it has decoded
//! before: the same tyre, engine and crowd sounds, over and over. The store
//! keeps the samples of what was decoded twice and hands them out again.
//!
//! An Opus packet alone does not say its samples: they follow from the
//! decoder's state too, so from the packets before it. The decoder has two
//! parts, one for voice (SILK, also in the hybrid packets most of the
//! title's are) and one for the rest (CELT), and a stream may change from
//! one to the other and back. Each forgets its own past: after [`WINDOW`]
//! packets of a part what came before leaves no trace
//! (`a_decoder_forgets_what_lies_before_the_window`), but a part that did
//! not run keeps what it had. So the key is the packet and those before it,
//! back to where each part used since the reset has run for [`WINDOW`].
//!
//! A stream served from the store leaves its decoder standing. When a
//! packet comes that the store does not know, the decoder is reset and
//! decodes the window again, then goes on as if it had never stopped.

use super::{MAX_FRAMES, OpusDecoder};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The packets after which a part of the decoder has forgotten its past.
const WINDOW: usize = 40;

/// The most packets a key is made of: a stream that needs more (one that
/// changed its part once, long ago) is decoded as without the store.
const MOST: usize = 256;

/// The part of the decoder a packet goes through: 0 SILK (or both), 1 CELT.
fn part(packet: &[u8]) -> usize {
    usize::from(packet.first().is_some_and(|toc| toc >> 3 >= 16))
}

type Key = [u8; 16];

/// Packets served from the store, and decoded again to catch up, since
/// [`tally`] was last asked.
static SERVED: AtomicU64 = AtomicU64::new(0);
static AGAIN: AtomicU64 = AtomicU64::new(0);

pub(super) fn tally() -> (u64, u64) {
    (SERVED.swap(0, Ordering::Relaxed), AGAIN.swap(0, Ordering::Relaxed))
}

/// Two generations of `T`: what is asked for moves to the young one, and
/// what was not asked for while a generation filled is let go.
struct Store {
    /// The most bytes of samples a generation holds.
    half: usize,
    bytes: usize,
    young: HashMap<Key, Arc<[f32]>>,
    old: HashMap<Key, Arc<[f32]>>,
    /// What was decoded once.
    once: HashSet<Key>,
    once_old: HashSet<Key>,
}

impl Store {
    fn new(bytes: usize) -> Store {
        Store {
            half: bytes / 2,
            bytes: 0,
            young: HashMap::new(),
            old: HashMap::new(),
            once: HashSet::new(),
            once_old: HashSet::new(),
        }
    }

    fn insert(&mut self, key: Key, pcm: Arc<[f32]>) {
        let size = pcm.len() * 4;
        if self.bytes + size > self.half {
            self.old = std::mem::take(&mut self.young);
            self.bytes = 0;
        }
        self.bytes += size;
        self.young.insert(key, pcm);
    }

    fn get(&mut self, key: &Key) -> Option<Arc<[f32]>> {
        if let Some(pcm) = self.young.get(key) {
            return Some(pcm.clone());
        }
        let pcm = self.old.remove(key)?;
        self.insert(*key, pcm.clone());
        Some(pcm)
    }

    /// A packet was decoded: kept if it was decoded once before.
    fn decoded(&mut self, key: Key, pcm: &[f32]) {
        if self.young.contains_key(&key) {
            return;
        }
        if self.once.contains(&key) || self.once_old.contains(&key) {
            self.insert(key, pcm.into());
            return;
        }
        if self.once.len() >= 100_000 {
            self.once_old = std::mem::take(&mut self.once);
        }
        self.once.insert(key);
    }
}

fn store() -> Option<&'static Mutex<Store>> {
    static STORE: OnceLock<Option<Mutex<Store>>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let mb = std::env::var("HLE_SOUND_STORE").ok()?.trim().parse::<usize>().ok().filter(|&mb| mb > 0)?.clamp(16, 1024);
            tracing::info!(mb, "audio: decoded sound is kept for the next time it is played (HLE_SOUND_STORE)");
            Some(Mutex::new(Store::new(mb << 20)))
        })
        .as_ref()
}

/// A stream's Opus decoder, with the store in front of it.
pub(super) struct Decoder {
    inner: OpusDecoder,
    store: Option<&'static Mutex<Store>>,
    /// The last packets of the stream, as many as its samples follow from,
    /// and their hashes; how many of them go through each [`part`].
    recent: VecDeque<(Vec<u8>, Key)>,
    parts: [usize; 2],
    /// `inner` has not decoded all of `recent`.
    behind: bool,
    /// Known packets in a row still to be decoded before the decoder may
    /// stand again: as many as it decoded to catch up, so that a sound only
    /// now and then known costs at most twice its decoding.
    wait: usize,
    /// A packet was refused, so that what the decoder made of it is not in
    /// the key, or the key grew past [`MOST`]: no store until the reset.
    alone: bool,
}

impl Decoder {
    pub(super) fn new(channels: usize) -> Option<Decoder> {
        Decoder::with(channels, store())
    }

    fn with(channels: usize, store: Option<&'static Mutex<Store>>) -> Option<Decoder> {
        let inner = OpusDecoder::new(48_000, channels).ok()?;
        Some(Decoder { inner, store, recent: VecDeque::new(), parts: [0; 2], behind: false, wait: 0, alone: false })
    }

    pub(super) fn channels(&self) -> usize {
        self.inner.channels()
    }

    pub(super) fn reset(&mut self) {
        let _ = self.inner.reset_state();
        self.recent.clear();
        (self.parts, self.behind, self.wait, self.alone) = ([0; 2], false, 0, false);
    }

    /// The packet's samples into `pcm` (room for [`MAX_FRAMES`]); its
    /// frames, or `None` for a bad packet.
    pub(super) fn decode(&mut self, packet: &[u8], pcm: &mut [f32]) -> Option<usize> {
        let Some(store) = self.store.filter(|_| !self.alone) else {
            return self.inner.decode(packet, MAX_FRAMES, pcm).ok();
        };
        let key = self.follow(packet);
        let lock = || store.lock().unwrap_or_else(|e| e.into_inner());
        // (Too long a past: the decoder catches up below, for the last time.)
        self.alone = self.recent.len() > MOST;
        let known = if self.alone { None } else { lock().get(&key) };
        if let Some(known) = known {
            if self.wait == 0 {
                self.behind = true;
                SERVED.fetch_add(1, Ordering::Relaxed);
                pcm[..known.len()].copy_from_slice(&known);
                return Some(known.len() / self.channels());
            }
            self.wait -= 1;
        }
        if self.behind {
            self.behind = false;
            let _ = self.inner.reset_state();
            let before = self.recent.len() - 1;
            self.wait = before;
            AGAIN.fetch_add(before as u64, Ordering::Relaxed);
            for (packet, _) in self.recent.iter().take(before) {
                let _ = self.inner.decode(packet, MAX_FRAMES, pcm);
            }
        }
        let Ok(frames) = self.inner.decode(packet, MAX_FRAMES, pcm) else {
            self.alone = true;
            return None;
        };
        if self.alone {
            self.recent.clear();
        } else {
            lock().decoded(key, &pcm[..frames * self.channels()]);
        }
        Some(frames)
    }

    /// Takes the packet into `recent`; the key of its samples.
    fn follow(&mut self, packet: &[u8]) -> Key {
        let hash = short(&blake3::hash(packet));
        self.parts[part(packet)] += 1;
        let mut bytes = Vec::new();
        while let Some(of) = self.recent.front().map(|(first, _)| part(first))
            && self.parts[of] > WINDOW
        {
            self.parts[of] -= 1;
            bytes = self.recent.pop_front().map(|(bytes, _)| bytes).unwrap_or_default();
        }
        bytes.clear();
        bytes.extend_from_slice(packet);
        self.recent.push_back((bytes, hash));
        let mut all = blake3::Hasher::new();
        all.update(&[self.channels() as u8]);
        for (_, hash) in &self.recent {
            all.update(hash);
        }
        short(&all.finalize())
    }
}

fn short(hash: &blake3::Hash) -> Key {
    let mut key = Key::default();
    key.copy_from_slice(&hash.as_bytes()[..16]);
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus_pure::{Application, OpusEncoder};

    fn packets(channels: usize, voice: bool, seed: u32, count: usize) -> Vec<Vec<u8>> {
        let kind = if voice { Application::Voip } else { Application::Audio };
        let mut encoder = OpusEncoder::new(48_000, channels, kind).unwrap();
        // (What the title's packets come to: 86 bytes for 20 ms.)
        encoder.bitrate_bps = if voice && channels == 2 { 18_000 } else { 34_000 };
        encoder.signal_type = Some(if voice { opus_pure::Signal::Voice } else { opus_pure::Signal::Music });
        let mut noise = seed | 1;
        let mut at = 0f32;
        (0..count)
            .map(|n| {
                let loud = if (n / 7) % 3 == 0 { 0.05 } else { 0.6 };
                let tone: Vec<f32> = (0..960 * channels)
                    .map(|_| {
                        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        at += (180.0 + seed as f32 * 70.0 + (n % 11) as f32 * 35.0) / 48_000.0 / channels as f32;
                        loud * ((at * std::f32::consts::TAU).sin() * 0.6 + (noise >> 8) as f32 / 8_388_608.0 * 0.3 - 0.3)
                    })
                    .collect();
                let mut out = vec![0u8; 1500];
                let size = encoder.encode(&tone, 960, &mut out).unwrap();
                out.truncate(size);
                out
            })
            .collect()
    }

    /// Packets that change between the two parts every few of them.
    fn mixed(channels: usize, seed: u32, count: usize) -> Vec<Vec<u8>> {
        let (voice, rest) = (packets(channels, true, seed, count), packets(channels, false, seed + 1, count));
        voice.into_iter().zip(rest).enumerate().map(|(n, (v, r))| if n / 9 % 2 == 0 { v } else { r }).collect()
    }

    /// Two decoders with different pasts, given the same packets from a
    /// point on: from [`WINDOW`] packets on, the same samples.
    #[test]
    fn a_decoder_forgets_what_lies_before_the_window() {
        for channels in [1, 2] {
            for voice in [false, true] {
                let mut a = OpusDecoder::new(48_000, channels).unwrap();
                let mut b = OpusDecoder::new(48_000, channels).unwrap();
                let mut ran = [0; 2];
                let mut pcm = vec![0f32; MAX_FRAMES * channels];
                for p in mixed(channels, 3, 60) {
                    a.decode(&p, MAX_FRAMES, &mut pcm).unwrap();
                }
                let mut other = vec![0f32; MAX_FRAMES * channels];
                let mut worst = Vec::new();
                // (Joined in the middle: its first packet may lean on those before.)
                let of = if voice { mixed(channels, 8, 340) } else { packets(channels, voice, 8, 340) };
                for p in &of[40..] {
                    ran[part(p)] += 1;
                    let n = a.decode(p, MAX_FRAMES, &mut pcm).unwrap() * channels;
                    b.decode(p, MAX_FRAMES, &mut other).unwrap();
                    let off = pcm[..n].iter().zip(&other).map(|(x, y)| (x - y).abs()).fold(0f32, f32::max);
                    worst.push((ran, off));
                }
                // (A part that never ran here still holds its past in `a`.)
                let left = worst.iter().filter(|(ran, _)| ran.iter().all(|&n| n > WINDOW || !voice && n == 0));
                let left = left.map(|w| w.1).fold(0f32, f32::max);
                println!("channels {channels} voice {voice}: {ran:?} packets, {left} left");
                assert!(left <= 1.0 / 8_388_608.0, "channels {channels} voice {voice}: {left} left, {worst:?}");
            }
        }
    }

    /// Streams that repeat, part, meet and start again hear what a decoder
    /// of their own gives them.
    #[test]
    fn what_is_served_is_what_would_be_decoded() {
        for channels in [1, 2] {
            let store: &'static Mutex<Store> = Box::leak(Box::new(Mutex::new(Store::new(64 << 20))));
            let (one, two) = (mixed(channels, 2, 80), packets(channels, true, 5, 80));
            assert!(two.iter().all(|p| part(p) == 0) && one.iter().any(|p| part(p) == 1));
            let mut served = Decoder::with(channels, Some(store)).unwrap();
            let mut plain = Decoder::with(channels, None).unwrap();
            let (mut a, mut b) = (vec![0f32; MAX_FRAMES * channels], vec![0f32; MAX_FRAMES * channels]);
            let mut worst = 0f32;
            for round in 0..24 {
                if round % 4 == 3 {
                    served.reset();
                    plain.reset();
                }
                let cut = [80, 33, 57][round % 3];
                for p in one[..cut].iter().chain(&two[round % 3..60]) {
                    let n = served.decode(p, &mut a).unwrap();
                    assert_eq!(plain.decode(p, &mut b), Some(n));
                    worst = a[..n * channels].iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(worst, f32::max);
                }
            }
            let served_now = SERVED.load(Ordering::Relaxed);
            println!("channels {channels}: {served_now} served, {} again, {worst} off", AGAIN.load(Ordering::Relaxed));
            assert!(served_now > 300);
            assert_eq!(worst, 0.0, "channels {channels}");
            assert!(served.decode(&[0xff], &mut a).is_none() && served.alone);
        }
    }

    #[test]
    fn the_store_stays_within_its_size() {
        let mut s = Store::new(80_000);
        for i in 0..100u8 {
            let key = [i; 16];
            s.decoded(key, &[0.5; 960]);
            assert!(s.get(&key).is_none());
            s.decoded(key, &[0.5; 960]);
            assert!(s.get(&key).is_some() && s.get(&[0; 16]).is_some());
            assert!((s.young.len() + s.old.len()) * 3840 <= 80_000);
        }
    }

    /// `cargo test --release -- --ignored --nocapture what_a_served`
    #[test]
    #[ignore]
    fn what_a_served_packet_costs() {
        let store: &'static Mutex<Store> = Box::leak(Box::new(Mutex::new(Store::new(256 << 20))));
        let streams: Vec<_> = (0..40).map(|s| packets(1, false, s, 200)).collect();
        println!("{} bytes a packet", streams.iter().flatten().map(Vec::len).sum::<usize>() / 8000);
        let mut pcm = vec![0f32; MAX_FRAMES];
        for round in 0..4 {
            let mut decoders: Vec<_> = streams.iter().map(|_| Decoder::with(1, Some(store)).unwrap()).collect();
            let start = std::time::Instant::now();
            for n in 0..200 {
                for (d, s) in decoders.iter_mut().zip(&streams) {
                    d.decode(&s[n], &mut pcm).unwrap();
                }
            }
            println!("round {round}: {:.1} us a packet", start.elapsed().as_secs_f64() * 1e6 / 8000.0);
        }
    }
}
