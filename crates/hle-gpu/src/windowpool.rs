//! Buffers of windows that went, kept for the next window of their kind and size
//! (`HLE_WINDOW_POOL_MB`; not set or 0, the default: none, as before).
//!
//! A window of title memory outside buffers (`crate::shadow`) that nothing has named for a
//! while is let go, and the next ask for memory there makes a window anew. Each window that
//! went freed its buffer and each new one made its own: a driver allocation, made resident
//! and waited for while the windows' table is held for writing, so every thread that
//! translates the title's lists and asks for a window waits behind it. While driving the
//! layer makes and frees 130-160 buffers a second (229 GB in a drive, all kinds together),
//! with 7,700-18,400 new pages of the PC's memory and 23,000-28,000 of the card's a second,
//! and the frames that take long are the memory's stalls rather than more work.
//!
//! With the switch, the buffer of a window that goes is kept by its [`Kind`] (card memory the
//! CPU maps, `HLE_WINDOWS_BAR_MB`, where the presets put the windows; or the PC's memory) and
//! its size, and the next window of that kind and size takes it, zeroed as a new one is,
//! instead of making one.
//!
//! - Only a buffer nothing else holds (a descriptor slot keeps the buffer it shows), of a
//!   window that went once the submissions that could read it had run (`crate::host::retire`).
//!   Not those of windows with a card side of their own (`HLE_CARD_WINDOWS_MB`,
//!   `HLE_WINDOWS_OWN`) nor windows in place, which have none.
//! - At most `HLE_WINDOW_POOL_MB` MB is kept, of both kinds (4096 at most); a buffer that
//!   does not fit is freed as before. One that no window took for [`IDLE_MS`] goes at the
//!   next sweep (once a second), through `crate::host::retire_resource` as a window's buffer
//!   went.
//! - Those in the PC's memory go, and none is kept, while `crate::residency` says that
//!   memory is short (pressure, the memory shared with the card near its budget, an
//!   allocation refused, little left to commit). Those in card memory go, and none is kept,
//!   when no window could go there (`crate::shadow::windows_could_go_on_card`: the card past
//!   the 92 % of its budget windows stop at, the kept ones counted free; windows there off
//!   now) or little is left to commit. A window decides whether it goes to card memory with
//!   the kept ones counted free (`crate::shadow` `windows_fit`): it takes one of them instead
//!   of adding to the card's use, so with none kept the decision is as before.
//!
//! The zeroing is done when a window takes the buffer, while the table is held, as the
//! buffer was made there before: a window that goes costs its thread a lock and a push,
//! and windows go together after each sweep, on the thread that lands what submissions
//! wrote, where zeroing them all at once would hold up the title's fences. A buffer given
//! back unused was never zeroed for nothing. A line every 5 s says, by kind, what was
//! reused, made, kept and given back, and how long the zeroing took.
//!
//! Ported from a community change (GPL-3.0-or-later, as this): exact sizes, zeroed when
//! taken, only a buffer nothing else holds, for windows in the PC's memory. Here also: card
//! memory the CPU maps, the give-back under pressure and after an idle time, a full pool
//! refusing rather than letting older buffers go, and the line. Diagnostics builds can turn
//! it on and off while the title runs (`HLE_AB=<s>,HLE_WINDOW_POOL_MB`; 256 MB unless it is
//! set).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

/// The setting, as `HLE_AB` names it too.
const SWITCH: &str = "HLE_WINDOW_POOL_MB";

/// The most the setting may ask for, in MB.
const MOST_MB: u64 = 4096;

/// What the in-run A/B keeps when the setting is not there, in MB.
const AB_MB: u64 = 256;

/// How long a kept buffer that no window took stays, in milliseconds (the line says how
/// many went so). Windows go after the sweep, once a second, and new ones are made all the
/// while.
const IDLE_MS: u64 = 3_000;

/// What memory a kept buffer is in: a window takes only one of the memory it goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// The PC's memory (`Host::shared_buffer`): a window with one side there.
    Ram = 0,
    /// Card memory the CPU maps (`Host::mapped_card_buffer`, `HLE_WINDOWS_BAR_MB`).
    Card = 1,
}

/// The most bytes kept for a setting of `asked` (its text; `None`: not set), with `ab`
/// when the in-run A/B names it: the MB asked, up to [`MOST_MB`]; [`AB_MB`] for the A/B
/// when not set; else 0, none.
fn most_for(asked: Option<&str>, ab: bool) -> u64 {
    let mb = asked.and_then(|v| v.trim().parse::<u64>().ok());
    mb.unwrap_or(if ab { AB_MB } else { 0 }).min(MOST_MB) << 20
}

/// [`most_for`] for this run, read once.
fn most() -> u64 {
    static MOST: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| {
        let asked = std::env::var(SWITCH).ok();
        most_for(asked.as_deref(), ab_bit().is_some())
    })
}

/// The switch's number in the in-run A/B (diagnostics builds, `crate::ab`).
fn ab_bit() -> Option<u32> {
    #[cfg(feature = "diagnostics")]
    {
        static BIT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
        *BIT.get_or_init(|| crate::ab::bit(SWITCH))
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        None
    }
}

/// Whether the setting is there at all: windows made then are marked for the pool, and the
/// buffers made for them are counted, in both phases of an A/B.
pub(crate) fn set() -> bool {
    most() != 0
}

/// Whether buffers are kept and taken now: set, and on in this phase of an A/B naming it.
fn on() -> bool {
    if !set() {
        return false;
    }
    #[cfg(feature = "diagnostics")]
    {
        if let Some(bit) = ab_bit() {
            return crate::ab::on(bit);
        }
    }
    true
}

/// Whether the PC's memory is short now, as `crate::residency` says: under pressure, the
/// memory shared with the card near its budget, or an allocation refused lately. (The
/// sweep also asks [`crate::residency::critical_commit`], which may look at the system.)
fn memory_short() -> bool {
    crate::residency::pressured() || crate::residency::shared_tight() || crate::residency::upload_refused()
}

/// What a buffer of `kind` and `len` bytes is kept under, and taken by.
fn key(kind: Kind, len: u64) -> (Kind, u64) {
    (kind, len)
}

/// Whether buffers of `kind` stay kept, and are kept, as the sweep found the PC's memory
/// (`ram`: not short) and the card's (`card`: a window could go there).
fn keeps(kind: Kind, ram: bool, card: bool) -> bool {
    match kind {
        Kind::Ram => ram,
        Kind::Card => card,
    }
}

/// A buffer kept, with its mapping, its bytes and when it was kept (`crate::host::coarse_ms`).
struct Kept<B> {
    buffer: B,
    data: usize,
    bytes: u64,
    at: u64,
}

/// Buffers kept by `K`, which says what may take them (here their kind and size): the
/// newest of each last.
struct Pool<K, B> {
    kept: BTreeMap<K, Vec<Kept<B>>>,
    /// The bytes kept.
    bytes: u64,
}

impl<K: Ord + Copy, B> Pool<K, B> {
    const fn new() -> Self {
        Pool { kept: BTreeMap::new(), bytes: 0 }
    }

    /// Keeps `buffer` of `bytes`, mapped at `data`, under `key` if there is room for it with
    /// no more than `most` kept; gives it back if not.
    ///
    /// # Safety
    ///
    /// `data` maps `bytes` bytes of `buffer` for as long as the buffer lives, and nothing
    /// else uses that memory while it is kept ([`take_zeroed`] writes it).
    unsafe fn put(&mut self, key: K, buffer: B, data: usize, bytes: u64, most: u64, at: u64) -> Result<(), B> {
        if bytes == 0 || data == 0 || self.bytes + bytes > most {
            return Err(buffer);
        }
        self.bytes += bytes;
        self.kept.entry(key).or_default().push(Kept { buffer, data, bytes, at });
        Ok(())
    }

    /// The newest buffer kept under `key`, out of the pool, its mapping and its bytes.
    fn take(&mut self, key: &K) -> Option<(B, usize, u64)> {
        let all = self.kept.get_mut(key)?;
        let kept = all.pop()?;
        if all.is_empty() {
            self.kept.remove(key);
        }
        self.bytes -= kept.bytes;
        Some((kept.buffer, kept.data, kept.bytes))
    }

    /// Takes out and returns those that `keep` says go (by their key), and those kept at
    /// least `idle_ms` before `now`.
    fn trim(&mut self, now: u64, idle_ms: u64, keep: impl Fn(&K) -> bool) -> Vec<(K, Kept<B>)> {
        let mut gone = Vec::new();
        self.kept.retain(|key, all| {
            let stays = keep(key);
            let (old, young): (Vec<Kept<B>>, Vec<Kept<B>>) =
                std::mem::take(all).into_iter().partition(|k| !stays || now.saturating_sub(k.at) >= idle_ms);
            *all = young;
            gone.extend(old.into_iter().map(|k| (*key, k)));
            !all.is_empty()
        });
        self.bytes -= gone.iter().map(|(_, k)| k.bytes).sum::<u64>();
        gone
    }

    /// The buffers kept.
    fn buffers(&self) -> usize {
        self.kept.values().map(Vec::len).sum()
    }

    /// The bytes kept under the keys in `range`.
    fn bytes_in(&self, range: impl std::ops::RangeBounds<K>) -> u64 {
        self.kept.range(range).map(|(_, all)| all.iter().map(|k| k.bytes).sum::<u64>()).sum()
    }
}

/// [`Pool::take`] from `pool` (its lock held only for that), the buffer's memory then zeroed,
/// as a new buffer's is, before anything that follows sees it: the buffer, its mapping and
/// the microseconds the zeroing took.
fn take_zeroed<K: Ord + Copy, B>(pool: &Mutex<Pool<K, B>>, key: &K) -> Option<(B, *mut u8, u64)> {
    let (buffer, data, bytes) = held(pool).take(key)?;
    let began = std::time::Instant::now();
    // SAFETY: `Pool::put`'s contract: `bytes` of the buffer's mapping, which nothing else
    // uses while the buffer is out of the pool and not yet given to anyone.
    unsafe { std::ptr::write_bytes(data as *mut u8, 0, bytes as usize) };
    // The zeros before what is written next, in write-combined memory too.
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    Some((buffer, data as *mut u8, began.elapsed().as_micros() as u64))
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A window's buffer while it is kept.
struct Buffer(ID3D12Resource);
// SAFETY: a D3D12 resource is free-threaded; its mapping is plain memory that nothing uses
// while the buffer is kept.
unsafe impl Send for Buffer {}

/// The buffers kept, by kind and size.
static POOL: Mutex<Pool<(Kind, u64), Buffer>> = Mutex::new(Pool::new());

/// Whether buffers in card memory are kept, as the last sweep found the card ([`keeps`]);
/// so until the first.
static CARD_ROOM: AtomicBool = AtomicBool::new(true);

/// Words of [`STATS`] for each kind: a count and bytes for each of [`STAT_PAIRS`] things,
/// then the microseconds spent zeroing.
const STAT_WORDS: usize = 2 * STAT_PAIRS + 1;
/// Since the last line, by kind and by what happened.
static STATS: [[AtomicU64; STAT_WORDS]; 2] = [const { [const { AtomicU64::new(0) }; STAT_WORDS] }; 2];
/// A window took a kept buffer.
const TAKEN: usize = 0;
/// A window made its buffer (none of its kind and size was kept).
const MADE: usize = 1;
/// A window that went had its buffer kept.
const KEPT: usize = 2;
/// ...not kept: the pool was full, or the buffer bigger than it.
const FULL: usize = 3;
/// ...not kept: the PC's memory was short, or (in card memory) no window could go there.
const SHORT: usize = 4;
/// ...not kept: something else held it.
const HELD: usize = 5;
/// A kept buffer went: no window took it in time.
const IDLE: usize = 6;
/// A kept buffer went: as [`SHORT`], or the switch off now.
const BACK: usize = 7;
const STAT_PAIRS: usize = 8;
const ZERO_US: usize = 2 * STAT_PAIRS;

fn count(kind: Kind, what: usize, bytes: u64) {
    let stats = &STATS[kind as usize];
    stats[2 * what].fetch_add(1, Relaxed);
    stats[2 * what + 1].fetch_add(bytes, Relaxed);
}

/// A kept buffer of `kind` and exactly `len` bytes, and its mapping, zeroed, for a new
/// window. Called while the windows' table is held, where the buffer was made before.
pub(crate) fn take(kind: Kind, len: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if !on() {
        return None;
    }
    let (Buffer(buffer), data, us) = take_zeroed(&POOL, &key(kind, len))?;
    count(kind, TAKEN, len);
    STATS[kind as usize][ZERO_US].fetch_add(us, Relaxed);
    Some((buffer, data))
}

/// A new window made its buffer of `kind` and `len` bytes: none was kept.
pub(crate) fn made(kind: Kind, len: u64) {
    if set() {
        count(kind, MADE, len);
    }
}

/// The bytes kept in card memory, which a window counts as free there; none while the
/// switch is off (not set, or off in this phase of an A/B: none is taken then).
pub(crate) fn card_bytes() -> u64 {
    if !on() {
        return 0;
    }
    held(&POOL).bytes_in((Kind::Card, 0)..=(Kind::Card, u64::MAX))
}

/// A window marked for the pool goes: its buffer of `kind` and `len` bytes, mapped at
/// `data`, is kept if it is to be. Called as the window drops, which is after the
/// submissions that could read it have run (`crate::host::retire`).
pub(crate) fn put(kind: Kind, len: u64, buffer: &ID3D12Resource, data: *mut u8) {
    if !on() || len == 0 || data.is_null() {
        return;
    }
    let ram = !memory_short();
    let card = CARD_ROOM.load(Relaxed) && !crate::residency::upload_refused();
    if !keeps(kind, ram, card) {
        count(kind, SHORT, len);
        return;
    }
    // A descriptor slot that shows it keeps it, and it stays that slot's.
    if crate::host::references(buffer) != 1 {
        count(kind, HELD, len);
        return;
    }
    let kept = Buffer(buffer.clone());
    // SAFETY: the window's own buffer, mapped at `data` for its `len` bytes as long as it
    // lives (it is never unmapped); the window is going, and nothing else holds the buffer
    // (above), so nothing uses the memory while it is kept.
    let put = unsafe { held(&POOL).put(key(kind, len), kept, data as usize, len, most(), crate::host::coarse_ms()) };
    count(kind, if put.is_ok() { KEPT } else { FULL }, len);
}

/// From the sweep, once a second: the kept buffers no window took for [`IDLE_MS`] go, and
/// all those of a kind that is not to be kept now ([`keeps`]) or with the switch off now;
/// every 5 s, the line.
pub(crate) fn sweep() {
    if !set() {
        return;
    }
    let now_on = on();
    let critical = crate::residency::critical_commit();
    let ram = now_on && !critical && !memory_short();
    let card = now_on && !critical && crate::shadow::windows_could_go_on_card(card_bytes());
    CARD_ROOM.store(card, Relaxed);
    let now = crate::host::coarse_ms();
    let gone = held(&POOL).trim(now, IDLE_MS, |&(kind, _)| keeps(kind, ram, card));
    for ((kind, _), kept) in gone {
        count(kind, if keeps(kind, ram, card) { IDLE } else { BACK }, kept.bytes);
        crate::host::retire_resource(kept.buffer.0);
    }
    line(now);
}

/// Every 5 s: what the pool did since the last line, by kind, and what it keeps now.
fn line(now: u64) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let last = LAST.load(Relaxed);
    if now < last + 5_000 || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
        return;
    }
    let s: [[u64; STAT_WORDS]; 2] = std::array::from_fn(|k| std::array::from_fn(|i| STATS[k][i].swap(0, Relaxed)));
    let (kept, card_mib, ram_mib) = {
        let pool = held(&POOL);
        let card = pool.bytes_in((Kind::Card, 0)..=(Kind::Card, u64::MAX));
        (pool.buffers(), card >> 20, (pool.bytes - card) >> 20)
    };
    let side = |kind: Kind, short: &str| {
        let s = &s[kind as usize];
        let n = |what: usize| s[2 * what];
        let mib = |what: usize| s[2 * what + 1] >> 20;
        format!(
            "{} reused ({} MiB, zeroed in {:.1} ms), {} made ({} MiB); of the windows that went {} kept ({} MiB), not kept {} \
             with the pool full ({} MiB), {} {short}, {} held elsewhere; given back {} not taken for {} s ({} MiB), {} \
             {short} or with the switch off now ({} MiB)",
            n(TAKEN),
            mib(TAKEN),
            s[ZERO_US] as f64 / 1000.0,
            n(MADE),
            mib(MADE),
            n(KEPT),
            mib(KEPT),
            n(FULL),
            mib(FULL),
            n(SHORT),
            n(HELD),
            n(IDLE),
            IDLE_MS / 1000,
            mib(IDLE),
            n(BACK),
            mib(BACK),
        )
    };
    tracing::info!(
        "window buffers (HLE_WINDOW_POOL_MB={}, {}), {:.1} s: in card memory the CPU maps {}; in the PC's memory {}; {} kept \
         now ({} MiB in card memory, {} MiB in the PC's)",
        most() >> 20,
        if on() { "on" } else { "off now" },
        now.saturating_sub(last) as f64 / 1000.0,
        side(Kind::Card, "with no window able to go to card memory"),
        side(Kind::Ram, "with the PC's memory short"),
        kept,
        card_mib,
        ram_mib,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    /// A buffer for the pool's tests, named by a number.
    #[derive(Debug, PartialEq)]
    struct Fake(u32);

    /// Puts `Fake(n)` of `bytes` at `data` under `key` into `pool`, with no more than `most`
    /// kept.
    fn put<K: Ord + Copy>(pool: &mut Pool<K, Fake>, key: K, n: u32, data: usize, bytes: u64, most: u64, at: u64) -> bool {
        // SAFETY: nothing here writes the memory of a buffer but `take_zeroed`, and the tests
        // that call it give memory of theirs.
        unsafe { pool.put(key, Fake(n), data, bytes, most, at) }.is_ok()
    }

    #[test]
    fn a_buffer_is_taken_again_only_by_a_window_of_its_size() {
        let mut pool: Pool<u64, Fake> = Pool::new();
        for (n, bytes) in [(1, MIB), (2, 2 * MIB), (3, MIB), (4, 12 * MIB)] {
            assert!(put(&mut pool, bytes, n, n as usize * 0x1000, bytes, 64 * MIB, 0));
        }
        assert_eq!((pool.bytes, pool.buffers()), (16 * MIB, 4));
        // None of a size not kept, however near.
        assert_eq!(pool.take(&(3 * MIB)), None);
        assert_eq!(pool.take(&(4 * MIB)), None);
        assert_eq!(pool.take(&(MIB + 4096)), None);
        // The newest of a size first, with its own mapping.
        assert_eq!(pool.take(&MIB), Some((Fake(3), 0x3000, MIB)));
        assert_eq!(pool.take(&MIB), Some((Fake(1), 0x1000, MIB)));
        assert_eq!(pool.take(&MIB), None);
        assert_eq!(pool.take(&(12 * MIB)), Some((Fake(4), 0x4000, 12 * MIB)));
        assert_eq!((pool.bytes, pool.buffers()), (2 * MIB, 1));
    }

    #[test]
    fn a_buffer_is_taken_only_for_a_window_in_its_own_memory() {
        let mut pool: Pool<(Kind, u64), Fake> = Pool::new();
        assert!(put(&mut pool, key(Kind::Card, MIB), 1, 0x1000, MIB, 64 * MIB, 0));
        assert!(put(&mut pool, key(Kind::Ram, MIB), 2, 0x2000, MIB, 64 * MIB, 0));
        assert!(put(&mut pool, key(Kind::Card, 4 * MIB), 3, 0x3000, 4 * MIB, 64 * MIB, 0));
        assert_eq!(pool.bytes_in((Kind::Card, 0)..=(Kind::Card, u64::MAX)), 5 * MIB);
        assert_eq!(pool.bytes_in((Kind::Ram, 0)..=(Kind::Ram, u64::MAX)), MIB);
        assert_eq!(pool.take(&key(Kind::Ram, MIB)), Some((Fake(2), 0x2000, MIB)));
        // The one of the same size in card memory is none for the PC's memory.
        assert_eq!(pool.take(&key(Kind::Ram, MIB)), None);
        assert_eq!(pool.take(&key(Kind::Ram, 4 * MIB)), None);
        assert_eq!(pool.take(&key(Kind::Card, MIB)), Some((Fake(1), 0x1000, MIB)));
        assert_eq!((pool.bytes, pool.buffers()), (4 * MIB, 1));
        assert_eq!(pool.bytes_in((Kind::Card, 0)..=(Kind::Card, u64::MAX)), 4 * MIB);
    }

    #[test]
    fn the_pool_keeps_no_more_than_its_most() {
        let mut pool: Pool<u64, Fake> = Pool::new();
        assert!(put(&mut pool, MIB, 1, 0x1000, MIB, 3 * MIB, 0));
        assert!(put(&mut pool, 2 * MIB, 2, 0x2000, 2 * MIB, 3 * MIB, 0));
        // Full: 3 MiB kept of at most 3, and the buffer is given back.
        // SAFETY: as in `put`.
        assert_eq!(unsafe { pool.put(MIB, Fake(3), 0x3000, MIB, 3 * MIB, 0) }, Err(Fake(3)));
        // Bigger than all of it.
        assert!(!put(&mut pool, 4 * MIB, 4, 0x4000, 4 * MIB, 3 * MIB, 0));
        assert_eq!((pool.bytes, pool.buffers()), (3 * MIB, 2));
        // One taken leaves room for one of its size, and no more.
        assert_eq!(pool.take(&MIB), Some((Fake(1), 0x1000, MIB)));
        assert!(!put(&mut pool, 2 * MIB, 5, 0x5000, 2 * MIB, 3 * MIB, 0));
        assert!(put(&mut pool, MIB, 6, 0x6000, MIB, 3 * MIB, 0));
        assert_eq!((pool.bytes, pool.buffers()), (3 * MIB, 2));
        // With no room at all (the switch not set), none; nor one of no bytes or no mapping.
        assert!(pool.take(&MIB).is_some());
        assert!(!put(&mut pool, MIB, 7, 0x7000, MIB, 0, 0));
        assert!(!put(&mut pool, 0, 8, 0x8000, 0, 3 * MIB, 0));
        assert!(!put(&mut pool, MIB, 9, 0, MIB, 3 * MIB, 0));
        assert_eq!((pool.bytes, pool.buffers()), (2 * MIB, 1));
    }

    #[test]
    fn a_buffer_taken_is_zeroed_and_one_left_is_not_touched() {
        let pool: Mutex<Pool<u64, Fake>> = Mutex::new(Pool::new());
        let mut memory = vec![0xabu8; (3 * MIB) as usize];
        let at = memory.as_mut_ptr() as usize;
        {
            let mut p = held(&pool);
            assert!(put(&mut p, MIB, 1, at, MIB, 8 * MIB, 0));
            assert!(put(&mut p, 2 * MIB, 2, at + MIB as usize, 2 * MIB, 8 * MIB, 0));
        }
        // Kept, they are as they were.
        assert!(memory.iter().all(|&b| b == 0xab));
        let (buffer, data, _) = take_zeroed(&pool, &MIB).unwrap();
        assert_eq!((buffer, data as usize), (Fake(1), at));
        assert!(memory[..MIB as usize].iter().all(|&b| b == 0));
        // The other is still as it was, and kept.
        assert!(memory[MIB as usize..].iter().all(|&b| b == 0xab));
        assert!(take_zeroed(&pool, &MIB).is_none());
        assert_eq!(held(&pool).buffers(), 1);
    }

    #[test]
    fn short_memory_and_the_idle_time_give_buffers_back() {
        let mut pool: Pool<u64, Fake> = Pool::new();
        for (n, at) in [(1u32, 1_000u64), (2, 2_500), (3, 3_900)] {
            assert!(put(&mut pool, MIB, n, 0x1000, MIB, 64 * MIB, at));
        }
        // At 4.5 s the one kept at 1 s has waited 3.5 s: it goes, the others stay.
        let gone: Vec<u32> = pool.trim(4_500, IDLE_MS, |_| true).into_iter().map(|(_, k)| k.buffer.0).collect();
        assert_eq!(gone, [1]);
        assert_eq!((pool.bytes, pool.buffers()), (2 * MIB, 2));
        // Memory short: all go at once, however young.
        let gone: Vec<u32> = pool.trim(4_600, IDLE_MS, |_| false).into_iter().map(|(_, k)| k.buffer.0).collect();
        assert_eq!(gone, [2, 3]);
        assert_eq!((pool.bytes, pool.buffers()), (0, 0));
        assert_eq!(pool.take(&MIB), None);
    }

    #[test]
    fn each_kind_goes_back_by_its_own_memory() {
        let mut pool: Pool<(Kind, u64), Fake> = Pool::new();
        assert!(put(&mut pool, (Kind::Card, MIB), 1, 0x1000, MIB, 64 * MIB, 1_000));
        assert!(put(&mut pool, (Kind::Ram, MIB), 2, 0x2000, MIB, 64 * MIB, 1_000));
        let trim = |pool: &mut Pool<(Kind, u64), Fake>, ram: bool, card: bool| -> Vec<u32> {
            pool.trim(1_500, IDLE_MS, |&(kind, _)| keeps(kind, ram, card)).into_iter().map(|(_, k)| k.buffer.0).collect()
        };
        // Both memories with room: both stay.
        assert!(trim(&mut pool, true, true).is_empty());
        // The PC's memory short, the card with room: only the PC's goes.
        assert_eq!(trim(&mut pool, false, true), [2]);
        // No window able to go to the card: the card's goes.
        assert_eq!(trim(&mut pool, true, false), [1]);
        assert_eq!((pool.bytes, pool.buffers()), (0, 0));
    }

    #[test]
    fn not_set_keeps_nothing() {
        assert_eq!(most_for(None, false), 0);
        assert_eq!(most_for(Some("0"), false), 0);
        assert_eq!(most_for(Some("0"), true), 0);
        assert_eq!(most_for(Some("no"), false), 0);
        assert_eq!(most_for(Some(" 256 "), false), 256 * MIB);
        assert_eq!(most_for(Some("100000"), false), MOST_MB * MIB);
        // The in-run A/B without the setting: 256 MB.
        assert_eq!(most_for(None, true), AB_MB * MIB);
        // As the layer runs here, without the setting: nothing taken, kept or counted free.
        if std::env::var_os(SWITCH).is_none() {
            assert!(!set() && !on());
            assert!(take(Kind::Ram, MIB).is_none());
            assert!(take(Kind::Card, MIB).is_none());
            assert_eq!(card_bytes(), 0);
        }
    }
}
