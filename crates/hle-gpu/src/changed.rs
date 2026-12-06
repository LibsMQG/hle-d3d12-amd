//! `HLE_CHANGED_BYTES=1` (diagnostics builds; off by default): of the
//! title memory copied into host copies, how much differs from what the copy
//! already held. Counted per reservation of the title's (with the protection
//! it asked for), apart for copies whose shader side is in the card's memory.
//! Also what would be taken at finer units than a copy's: the bytes of the
//! 4 KiB and 256-byte blocks (of title addresses) that hold a difference.
//!
//! With the memory by intent counted (`HLE_INTENT_COUNT=1`), the copies into
//! synced card-only memory (the intent not kept, `crate::intent`) are also
//! counted by where they fell, and the first that took bytes that differ are
//! said one by one: whether what the counting mode calls not kept brought
//! anything new. `HLE_CHANGED_BYTES=intent` looks at those copies only, so
//! the run is about as fast as without.
//!
//! Measurement only: the copy itself is made as before. It reads both sides
//! once more, so frames are slower with it on. The title may write between
//! this look and the copy, and a copy's PC side may lag what shaders wrote on
//! the card until that is merged: "unchanged" here does not by itself make a
//! copy safe to leave out.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The copies looked at: none, every one (`1`), or those into synced
/// card-only memory only (`intent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Looks {
    Off,
    All,
    Intent,
}

fn looks_of(value: Option<&str>) -> Looks {
    match value.map(str::trim) {
        Some("1") => Looks::All,
        Some("intent") => Looks::Intent,
        _ => Looks::Off,
    }
}

fn looks() -> Looks {
    static LOOKS: OnceLock<Looks> = OnceLock::new();
    *LOOKS.get_or_init(|| looks_of(std::env::var("HLE_CHANGED_BYTES").ok().as_deref()))
}

pub(crate) fn on() -> bool {
    looks() != Looks::Off
}

/// Whether a copy is looked at: `cause` is where it falls as the intent not
/// kept, if it does.
fn looked_at(looks: Looks, cause: Option<usize>) -> bool {
    match looks {
        Looks::Off => false,
        Looks::All => true,
        Looks::Intent => cause.is_some(),
    }
}

/// The places the intent not kept falls in (`crate::intent::NOT_KEPT_WHERE`).
const CAUSES: usize = crate::intent::NOT_KEPT_WHERE.len();

thread_local! {
    /// Where a copy made now falls as the intent not kept (an index of
    /// `crate::intent::NOT_KEPT_WHERE`), set around an update ([`updating`]).
    static WOULD_FALL: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Runs `update`, the update of `[from, to)` (`Shadow::update`), with its
/// copies known as the intent not kept or not: asked once before them, of
/// the range the counting mode asks of after them (`crate::intent::updated`).
pub(crate) fn updating<R>(from: usize, to: usize, update: impl FnOnce() -> R) -> R {
    if !on() {
        return update();
    }
    with_cause(crate::intent::not_kept_would_fall(from as u64, to as u64), update)
}

/// Where a copy made now on this thread falls as the intent not kept, as
/// [`updating`] set it: for the parts of an update that other threads take
/// (`Shadow::take_all`), which hold it with [`with_cause`].
pub(crate) fn would_fall() -> Option<usize> {
    WOULD_FALL.get()
}

/// Runs `run` with the copies made on this thread known to fall at `cause`;
/// the thread's own is given back after.
pub(crate) fn with_cause<R>(cause: Option<usize>, run: impl FnOnce() -> R) -> R {
    let was = WOULD_FALL.replace(cause);
    let out = run();
    WOULD_FALL.set(was);
    out
}

/// What the title asked for a reservation: its bytes and protection.
static RESERVED: Mutex<BTreeMap<usize, (usize, u32)>> = Mutex::new(BTreeMap::new());

pub(crate) fn reserved(at: usize, size: usize, protect: u32) {
    RESERVED.lock().unwrap_or_else(|e| e.into_inner()).insert(at, (size, protect));
}

/// The reservation `[start, start + size)` that holds `address`, as
/// `(start, protect)`, among `reserved`.
fn holding(reserved: &BTreeMap<usize, (usize, u32)>, address: usize) -> Option<(usize, u32)> {
    let (&start, &(size, protect)) = reserved.range(..=address).next_back()?;
    (address - start < size).then_some((start, protect))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Difference {
    /// Bytes that differ.
    bytes: u64,
    /// Bytes (inside the range) of the 256-byte blocks holding one.
    small: u64,
    /// Bytes (inside the range) of the 4 KiB blocks holding one.
    page: u64,
}

const SMALL: usize = 256;
const KERNEL_PAGE: usize = 4096;

/// How `new` differs from `old`, both the bytes of title memory from `at` on:
/// blocks are cut at multiples of their size in title addresses.
fn difference(old: &[u8], new: &[u8], at: usize) -> Difference {
    let len = old.len().min(new.len());
    let mut out = Difference::default();
    let mut from = 0;
    while from < len {
        let page_end = (from + KERNEL_PAGE - (at + from) % KERNEL_PAGE).min(len);
        if old[from..page_end] != new[from..page_end] {
            out.page += (page_end - from) as u64;
            let mut small = from;
            while small < page_end {
                let end = (small + SMALL - (at + small) % SMALL).min(page_end);
                if old[small..end] != new[small..end] {
                    out.small += (end - small) as u64;
                    out.bytes += old[small..end].iter().zip(&new[small..end]).filter(|(a, b)| a != b).count() as u64;
                }
                small = end;
            }
        }
        from = page_end;
    }
    out
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Totals {
    protect: u32,
    copies: u64,
    copied: u64,
    difference: Difference,
    unread: u64,
}

impl Totals {
    fn add(&mut self, len: usize, d: Difference, unread: u64) {
        self.copies += 1;
        self.copied += len as u64;
        self.difference.bytes += d.bytes;
        self.difference.small += d.small;
        self.difference.page += d.page;
        self.unread += unread;
    }
}

struct Stats {
    /// By (reservation start, on the card).
    by: BTreeMap<(usize, bool), Totals>,
    /// The copies into synced card-only memory, by where they fell.
    not_kept: [Totals; CAUSES],
    since: Instant,
    frame: u64,
    looking_ns: u64,
}

impl Stats {
    fn new(frame: u64) -> Self {
        Stats { by: BTreeMap::new(), not_kept: [Totals::default(); CAUSES], since: Instant::now(), frame, looking_ns: 0 }
    }

    /// One copy of `len` bytes that found `d`: under its reservation
    /// (`(start, protect)`, when every copy is looked at) and under where it
    /// fell as the intent not kept, if it did.
    fn tally(&mut self, reservation: Option<(usize, u32)>, on_card: bool, cause: Option<usize>, len: usize, d: Difference, unread: u64) {
        if let Some((start, protect)) = reservation {
            let t = self.by.entry((start, on_card)).or_default();
            t.protect = protect;
            t.add(len, d, unread);
        }
        if let Some(t) = cause.and_then(|c| self.not_kept.get_mut(c)) {
            t.add(len, d, unread);
        }
    }
}

static STATS: Mutex<Option<Stats>> = Mutex::new(None);

/// Before title memory `[from, from + len)` is copied to `copy`, which holds
/// `len` mapped bytes.
pub(crate) fn before_copy(copy: *const u8, from: usize, len: usize, on_card: bool) {
    const CHUNK: usize = 64 << 10;
    thread_local! {
        static TITLE: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let (looks, cause) = (looks(), WOULD_FALL.get());
    if !looked_at(looks, cause) {
        return;
    }
    let started = Instant::now();
    let (mut total, mut unread) = (Difference::default(), 0u64);
    TITLE.with_borrow_mut(|title| {
        title.resize(CHUNK, 0);
        let mut done = 0;
        while done < len {
            // Chunks end on 64 KiB lines of title addresses, so no block is
            // counted twice.
            let n = (CHUNK - (from + done) % CHUNK).min(len - done);
            if crate::host::read_into((from + done) as *const u8, &mut title[..n]) {
                // SAFETY: the caller's mapping holds `len` bytes.
                let held = unsafe { std::slice::from_raw_parts(copy.add(done), n) };
                let d = difference(held, &title[..n], from + done);
                total.bytes += d.bytes;
                total.small += d.small;
                total.page += d.page;
            } else {
                unread += n as u64;
            }
            done += n;
        }
    });
    if let Some(c) = cause.filter(|_| total.bytes > 0) {
        differed(from, len, total, on_card, c);
    }
    let reservation = (looks == Looks::All).then(|| holding(&RESERVED.lock().unwrap_or_else(|e| e.into_inner()), from).unwrap_or((0, 0)));
    let frame = crate::frame::current();
    let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
    let stats = stats.get_or_insert_with(|| Stats::new(frame));
    stats.tally(reservation, on_card, cause, len, total, unread);
    stats.looking_ns += started.elapsed().as_nanos() as u64;
    let frames = frame.saturating_sub(stats.frame);
    if frames > 0 && stats.since.elapsed().as_secs() >= 5 {
        say(stats, frames);
        *stats = Stats::new(frame);
    }
}

/// A copy into synced card-only memory took bytes that differ: the first 32
/// and one in 1,024 after, in a line of their own.
fn differed(from: usize, len: usize, d: Difference, on_card: bool, cause: usize) {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 32 || n.is_multiple_of(1024) {
        tracing::info!(
            n,
            at = format_args!("{from:#x}"),
            bytes = len,
            differ = d.bytes,
            in_4k_blocks = d.page,
            to_card = on_card,
            cause = crate::intent::NOT_KEPT_WHERE.get(cause).copied().unwrap_or("?"),
            "changed bytes: a copy into synced card-only memory took bytes that differ"
        );
    }
}

fn say(stats: &Stats, frames: u64) {
    let mb = |v: u64| v as f64 / (1 << 20) as f64 / frames as f64;
    tracing::info!(
        "changed bytes over {frames} frames; looking took {:.1} ms a frame (all threads)",
        stats.looking_ns as f64 / 1e6 / frames as f64
    );
    for (&(start, on_card), t) in &stats.by {
        tracing::info!(
            "changed bytes: reservation {start:#x} protect {:#x} {}: per frame {:.1} copies, copied {:.2} MB, differ {:.3} MB, in 256 B blocks {:.3} MB, in 4 KiB blocks {:.3} MB, not read {:.2} MB",
            t.protect,
            if on_card { "to-card" } else { "pc-only" },
            t.copies as f64 / frames as f64,
            mb(t.copied),
            mb(t.difference.bytes),
            mb(t.difference.small),
            mb(t.difference.page),
            mb(t.unread),
        );
    }
    for (name, t) in crate::intent::NOT_KEPT_WHERE.iter().zip(&stats.not_kept) {
        if t.copies > 0 {
            tracing::info!(
                "changed bytes: into synced card-only memory (the intent not kept), {name}: {} copies, {} bytes copied, {} bytes differ, in 256 B blocks {} bytes, in 4 KiB blocks {} bytes, not read {} bytes, over {frames} frames",
                t.copies,
                t.copied,
                t.difference.bytes,
                t.difference.small,
                t.difference.page,
                t.unread,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Difference, Looks, Stats, Totals, WOULD_FALL, difference, holding, looked_at, looks_of, with_cause, would_fall};

    #[test]
    fn equal_bytes_differ_nowhere() {
        let a = vec![7u8; 10_000];
        assert_eq!(difference(&a, &a, 0x1_0010), Difference::default());
    }

    #[test]
    fn a_byte_costs_its_blocks() {
        let old = vec![0u8; 12_288];
        let mut new = old.clone();
        new[5_000] = 1;
        assert_eq!(difference(&old, &new, 0), Difference { bytes: 1, small: 256, page: 4096 });
    }

    #[test]
    fn blocks_follow_title_addresses_and_are_cut_to_the_range() {
        // From 100 bytes before a 4 KiB line: a change on each side of it.
        let old = vec![0u8; 1_000];
        let mut new = old.clone();
        (new[99], new[100]) = (1, 1);
        assert_eq!(difference(&old, &new, 0x1000 - 100), Difference { bytes: 2, small: 100 + 256, page: 1_000 });
    }

    #[test]
    fn an_address_is_held_by_the_reservation_around_it() {
        let reserved = [(0x1000, (0x1000, 4)), (0x4000, (0x100, 0x2404))].into_iter().collect();
        assert_eq!(holding(&reserved, 0x1fff), Some((0x1000, 4)));
        assert_eq!(holding(&reserved, 0x2000), None);
        assert_eq!(holding(&reserved, 0x4000), Some((0x4000, 0x2404)));
        assert_eq!(holding(&reserved, 0xfff), None);
    }

    /// `1` looks at every copy, `intent` at the intent not kept only.
    #[test]
    fn the_switch_looks_at_every_copy_or_at_the_intent_not_kept() {
        assert_eq!(looks_of(None), Looks::Off);
        assert_eq!(looks_of(Some("1")), Looks::All);
        assert_eq!(looks_of(Some(" intent ")), Looks::Intent);
        assert_eq!(looks_of(Some("0")), Looks::Off);
        assert_eq!(looks_of(Some("yes")), Looks::Off);
        assert!(looked_at(Looks::All, None));
        assert!(looked_at(Looks::All, Some(2)));
        assert!(!looked_at(Looks::Intent, None));
        assert!(looked_at(Looks::Intent, Some(0)));
        assert!(!looked_at(Looks::Off, Some(3)));
    }

    /// Where a copy falls is known inside the update only, and an update
    /// inside another gives the outer one back its own.
    #[test]
    fn where_a_copy_falls_holds_inside_its_update_only() {
        assert_eq!(WOULD_FALL.get(), None);
        let inside = with_cause(Some(3), || {
            let inner = with_cause(None, || WOULD_FALL.get());
            (WOULD_FALL.get(), inner)
        });
        assert_eq!(inside, (Some(3), None));
        assert_eq!(WOULD_FALL.get(), None);
    }

    /// The parts of an update taken on another thread fall where the update
    /// does when they are given its place, and only while they run: a thread
    /// has none of its own (a third counting drive looked at 46 % of what
    /// fell the first time in an allocation, the parts of the long copies
    /// that the updating thread took itself).
    #[test]
    fn where_a_copy_falls_goes_with_the_parts_other_threads_take() {
        let seen = with_cause(Some(2), || {
            let cause = would_fall();
            std::thread::spawn(move || {
                let own = WOULD_FALL.get();
                let given = with_cause(cause, || WOULD_FALL.get());
                (own, given, WOULD_FALL.get())
            })
            .join()
            .expect("the other thread")
        });
        assert_eq!(seen, (None, Some(2), None));
        assert_eq!(would_fall(), None);
    }

    /// A copy is counted under its reservation when there is one, and under
    /// where it fell as the intent not kept when it did.
    #[test]
    fn a_copy_is_counted_by_reservation_and_by_where_it_fell() {
        let mut stats = Stats::new(0);
        let d = Difference { bytes: 3, small: 256, page: 4096 };
        stats.tally(None, true, Some(3), 8192, d, 0);
        stats.tally(Some((0x1000, 4)), false, None, 100, Difference::default(), 50);
        stats.tally(Some((0x1000, 4)), false, Some(2), 4096, Difference::default(), 0);
        stats.tally(None, true, Some(99), 1, d, 0);
        let again = Totals { protect: 0, copies: 1, copied: 8192, difference: d, unread: 0 };
        let first = Totals { protect: 0, copies: 1, copied: 4096, difference: Difference::default(), unread: 0 };
        assert_eq!(stats.not_kept[3], again);
        assert_eq!(stats.not_kept[2], first);
        assert_eq!(stats.not_kept.iter().map(|t| t.copies).sum::<u64>(), 2, "a place that is none is not counted");
        let reserved = stats.by.get(&(0x1000, false)).copied();
        assert_eq!(reserved.map(|t| (t.protect, t.copies, t.copied, t.unread)), Some((4, 2, 4196, 50)));
        assert_eq!(stats.by.len(), 1);
    }
}
