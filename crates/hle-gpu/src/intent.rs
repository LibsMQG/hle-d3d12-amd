//! The memory by the title's intent. The title's allocator of resource
//! memory in its heaps 0 and 2 is told to the layer (`hle_loader::
//! intent_sites`): for every buffer and texture it places there, who uses
//! the memory, as the title declares it (its access, 0 to 3):
//!
//! - 0: the card only (after the title's first fill);
//! - 1: the CPU writes it and never reads it (constants, data for a frame);
//! - 2: the CPU reads it (read-back rings);
//! - 3: the CPU reads and writes it (a few, the water among them).
//!
//! Memory the allocator never told of (the windows by address, rings, the
//! descriptor heaps, all of the title's other memory) keeps the full method.
//!
//! Two switches, both off by default and never run in game here:
//!
//! - `HLE_INTENT_COUNT=1`: the hook and the registry, and counts by class of
//!   what the layer does for that memory (refreshes and their bytes, shader
//!   writes followed, textures copied back), in a line every 5 s. Nothing
//!   that is done changes. The line says too how many bytes the CPU still
//!   changed in card-only memory after it was synced, and how many of our
//!   copies on the CPU read card-only memory: if either is not 0,
//!   `HLE_INTENT=1` is not safe on that run;
//! - `HLE_INTENT=1`: the counting, and the community project's conservative
//!   mode. Card-only memory that sits on 4 KiB pages of its own and has been
//!   brought up whole once (synced) is not refreshed again: no step, no
//!   asking the kernel, no copy; what shaders write in it is not followed
//!   (no snapshot, no compare, no copy back); a picked view's writes in it
//!   are not declared; and a texture whose memory the CPU never reads
//!   (access 0 or 1) is not copied back. Synced is lost at every write of
//!   ours to title memory there (or at another address of the same pages),
//!   every remapping, unmapping or freeing,
//!   and every new allocation over it. The aggressive mode (all memory the CPU does not
//!   read, wherever it lies) is not here. The switch holds for the whole
//!   run: it does not change inside one (`HLE_AB`), because card-only memory
//!   the card wrote while it was on is right only on the card.
//!
//! Where it comes from: a community project measured, on its PC, 98.5 % of
//! the memory of heaps 0 and 2 (956 of 971 MB) never read by the CPU, copies
//! back from 8.8 to 0.5 ms a frame and compare passes from 42-44 to 1.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    /// `HLE_INTENT_COUNT=1`.
    Count,
    /// `HLE_INTENT=1`.
    Skip,
}

/// The mode from the two switches' values: `HLE_INTENT=1` skips (and
/// counts), else `HLE_INTENT_COUNT=1` counts, else off.
fn mode_of(count: Option<&str>, skip: Option<&str>) -> Mode {
    let one = |v: Option<&str>| v.is_some_and(|v| v.trim() == "1");
    if one(skip) {
        Mode::Skip
    } else if one(count) {
        Mode::Count
    } else {
        Mode::Off
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_of(std::env::var("HLE_INTENT_COUNT").ok().as_deref(), std::env::var("HLE_INTENT").ok().as_deref());
        if mode != Mode::Off {
            tracing::info!(?mode, "memory by intent (HLE_INTENT_COUNT, HLE_INTENT)");
        }
        mode
    })
}

/// Whether the title's allocator is to be hooked: either switch is on.
pub fn wanted() -> bool {
    mode() != Mode::Off
}

/// Whether what the module says is skipped is skipped (`HLE_INTENT=1`).
fn skipping() -> bool {
    mode() == Mode::Skip
}

/// The hook was set (`hooked`) or refused, and why.
pub fn hooked(result: Result<(), String>) {
    match result {
        Ok(()) => tracing::info!("memory by intent: the title's allocator of heaps 0 and 2 tells the layer"),
        Err(why) => tracing::warn!("memory by intent: the title's allocator is not hooked ({why}); nothing changes"),
    }
}

/// One live allocation of the title's in heap 0 or 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    start: u64,
    end: u64,
    access: u8,
    heap: u8,
    /// Brought up whole once since it was made, and nothing of ours wrote it
    /// since (card-only memory on pages of its own only).
    synced: bool,
    /// The frame the title made it in, and the frame it was last synced in.
    made: u64,
    synced_at: u64,
    /// The times bytes were copied into it while synced (the intent not kept).
    not_kept: u32,
}

impl Entry {
    /// On 4 KiB pages of its own: no other allocation's writes mark its pages.
    fn own_pages(self) -> bool {
        self.start & 0xfff == 0 && self.end & 0xfff == 0
    }

    /// Card-only memory on pages of its own: what `HLE_INTENT=1` leaves alone
    /// once synced.
    fn card_only_alone(self) -> bool {
        self.access == 0 && self.own_pages()
    }
}

static ALLOCS: RwLock<BTreeMap<u64, Entry>> = RwLock::new(BTreeMap::new());
/// Whether anything was told at all.
static ANY: AtomicBool = AtomicBool::new(false);
/// Moves at every change of the registry: the threads' caches go with it.
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// For a quick no: synced entries a MiB of addresses holds (the address's
/// bits 20-27; others share the count).
const BUCKETS: usize = 256;
static SYNCED_IN: [AtomicU32; BUCKETS] = [const { AtomicU32::new(0) }; BUCKETS];

fn buckets(start: u64, end: u64) -> impl Iterator<Item = usize> {
    let (first, last) = (start >> 20, end.saturating_sub(1) >> 20);
    (0..(last.saturating_sub(first) + 1).min(BUCKETS as u64)).map(move |k| ((first + k) as usize) & (BUCKETS - 1))
}

fn synced_count(e: &Entry, add: bool) {
    for b in buckets(e.start, e.end) {
        if add {
            SYNCED_IN[b].fetch_add(1, Release);
        } else {
            SYNCED_IN[b].fetch_sub(1, Release);
        }
    }
}

thread_local! {
    /// The last entries this thread looked up, of [`GENERATION`]'s value.
    static CACHE: Cell<(u64, usize, [Option<Entry>; 8])> = const { Cell::new((0, 0, [None; 8])) };
}

/// The live entry holding all of `[start, end)`, if one does.
fn covering(start: u64, end: u64) -> Option<Entry> {
    let generation = GENERATION.load(Acquire);
    let cached = CACHE
        .try_with(|c| {
            let (g, _, entries) = c.get();
            if g != generation {
                return None;
            }
            entries.into_iter().flatten().find(|e| e.start <= start && end <= e.end)
        })
        .ok()
        .flatten();
    if cached.is_some() {
        return cached;
    }
    let found = {
        let map = ALLOCS.read().unwrap_or_else(|e| e.into_inner());
        map.range(..=start).next_back().map(|(_, e)| *e).filter(|e| e.end >= end && e.end > start)
    };
    if let Some(e) = found {
        let _ = CACHE.try_with(|c| {
            let (g, next, entries) = c.get();
            let (next, mut entries) = if g == generation { (next, entries) } else { (0, [None; 8]) };
            entries[next & 7] = Some(e);
            c.set((generation, (next + 1) & 7, entries));
        });
    }
    found
}

/// Live allocations and their bytes by access, and their bytes by heap (0,
/// then 2); allocations and freeings told since the last line.
static LIVE: [[AtomicU64; 2]; 4] = [const { [const { AtomicU64::new(0) }; 2] }; 4];
static LIVE_HEAP: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TOLD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn live(e: &Entry, add: bool) {
    let at = &LIVE[usize::from(e.access & 3)];
    // (The title's allocator: heap 2 for 1 or less, heap 0 otherwise.)
    let heap = &LIVE_HEAP[usize::from(e.heap <= 1)];
    let bytes = e.end - e.start;
    if add {
        at[0].fetch_add(1, Relaxed);
        at[1].fetch_add(bytes, Relaxed);
        heap.fetch_add(bytes, Relaxed);
    } else {
        at[0].fetch_sub(1, Relaxed);
        at[1].fetch_sub(bytes, Relaxed);
        heap.fetch_sub(bytes, Relaxed);
    }
}

/// Takes out of `map` every entry overlapping `[start, end)`.
fn take_overlapping(map: &mut BTreeMap<u64, Entry>, start: u64, end: u64) {
    let mut gone: Vec<u64> = map.range(start..end).map(|(&k, _)| k).collect();
    if let Some((&k, e)) = map.range(..start).next_back()
        && e.end > start
    {
        gone.push(k);
    }
    for k in gone {
        if let Some(old) = map.remove(&k) {
            live(&old, false);
            if old.synced {
                synced_count(&old, false);
            }
        }
    }
}

/// The title allocated `[at, at + len)` with `access` in `heap` (called by the
/// hook on the title's thread). An older entry over it goes: one freed where
/// the hook did not see it.
pub extern "system" fn noted_alloc(at: u64, len: u64, access: u8, heap: u8) {
    let Some(end) = at.checked_add(len).filter(|_| at != 0 && len != 0) else {
        return;
    };
    let entry = Entry { start: at, end, access: access & 3, heap, synced: false, made: crate::frame::current(), synced_at: 0, not_kept: 0 };
    let mut map = ALLOCS.write().unwrap_or_else(|e| e.into_inner());
    take_overlapping(&mut map, at, end);
    map.insert(at, entry);
    live(&entry, true);
    GENERATION.fetch_add(1, Release);
    ANY.store(true, Release);
    TOLD[0].fetch_add(1, Relaxed);
}

/// The title frees the allocation at `at` (called by the hook on the title's
/// thread, before the freeing).
pub extern "system" fn noted_free(at: u64) {
    if at == 0 || !ANY.load(Acquire) {
        return;
    }
    let mut map = ALLOCS.write().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = map.remove(&at) {
        live(&old, false);
        if old.synced {
            synced_count(&old, false);
        }
        GENERATION.fetch_add(1, Release);
    }
    TOLD[1].fetch_add(1, Relaxed);
}

/// The classes counted: the four accesses, memory never told of, a range
/// over more than one of those.
const CLASSES: usize = 6;
const NOT_TOLD: usize = 4;
const MIXED: usize = 5;

/// The class of `[start, end)`: an access, [`NOT_TOLD`] or [`MIXED`].
fn class_of(start: u64, end: u64) -> usize {
    if let Some(e) = covering(start, end) {
        return usize::from(e.access);
    }
    let map = ALLOCS.read().unwrap_or_else(|e| e.into_inner());
    let at_start = map.range(..=start).next_back().is_some_and(|(_, e)| e.end > start);
    if at_start || map.range(start..end).next().is_some() { MIXED } else { NOT_TOLD }
}

/// What is counted by class ([`count`]), since the last line.
#[derive(Clone, Copy)]
enum What {
    /// Refreshes asked ([`crate::shadow::Shadow::refresh`]), and their bytes.
    Refresh = 0,
    /// Bytes copied from title memory ([`crate::shadow::Shadow::update`]).
    Copied = 2,
    /// Shader writes followed, and their bytes.
    GpuWrite = 4,
    /// Textures copied back into title memory, and their 1.
    TextureBack = 6,
    /// Bytes copied into card-only memory that was synced: the CPU changed
    /// it after all (the intent not kept), and counted.
    NotKept = 8,
    /// Our copies on the CPU (a title's buffer copy done at submission) that
    /// read card-only memory alone on its pages, and their bytes: with
    /// `HLE_INTENT=1` they would read bytes older than the card's.
    CopyRead = 10,
}
const WHATS: usize = 12;
static COUNTS: [[AtomicU64; WHATS]; CLASSES] = [const { [const { AtomicU64::new(0) }; WHATS] }; CLASSES];
/// What `HLE_INTENT=1` skipped: refreshes, copies, shader writes (and their
/// bytes), picked declarations, textures not copied back.
static SKIPPED: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

fn counting() -> bool {
    mode() != Mode::Off && ANY.load(Relaxed)
}

fn count(what: What, start: u64, len: u64) {
    if !counting() || len == 0 {
        return;
    }
    let class = class_of(start, start.saturating_add(len));
    let at = &COUNTS[class];
    at[what as usize].fetch_add(1, Relaxed);
    at[what as usize + 1].fetch_add(len, Relaxed);
}

/// A refresh of `[start, start + len)` is asked for: whether `HLE_INTENT=1`
/// skips it (card-only memory alone on its pages, synced). Counted.
pub(crate) fn refresh_skipped(start: u64, len: u64) -> bool {
    if !counting() || len == 0 {
        return false;
    }
    count(What::Refresh, start, len);
    let skip = skipping() && synced_card_only(start, len);
    if skip {
        SKIPPED[0].fetch_add(1, Relaxed);
    }
    skip
}

/// Whether `HLE_INTENT=1` copies nothing of `[start, start + len)`: card-only
/// memory alone on its pages, synced ([`crate::shadow::Shadow::update`],
/// `nothing_new`).
pub(crate) fn copy_skipped(start: u64, len: u64) -> bool {
    let skip = skipping() && synced_card_only(start, len);
    if skip {
        SKIPPED[1].fetch_add(1, Relaxed);
    }
    skip
}

/// [`copy_skipped`] not counted: for a question asked before the copy
/// (`nothing_new`).
pub(crate) fn unchanged(start: u64, len: u64) -> bool {
    skipping() && synced_card_only(start, len)
}

/// Whether `[start, start + len)` lies in one card-only allocation alone on
/// its pages that is synced.
fn synced_card_only(start: u64, len: u64) -> bool {
    if len == 0 || !ANY.load(Acquire) || SYNCED_IN[(start >> 20) as usize & (BUCKETS - 1)].load(Relaxed) == 0 {
        return false;
    }
    covering(start, start.saturating_add(len)).is_some_and(|e| e.synced && e.card_only_alone())
}

/// [`crate::shadow::Shadow::update`] copied `copied` bytes of `[from, to)`:
/// counted, and card-only memory alone on its pages wholly inside is synced
/// from now on. Bytes copied into memory already synced are counted as the
/// intent not kept.
pub(crate) fn updated(from: u64, to: u64, copied: u64) {
    if !counting() || from >= to {
        return;
    }
    if copied > 0 {
        let class = class_of(from, to);
        COUNTS[class][What::Copied as usize].fetch_add(1, Relaxed);
        COUNTS[class][What::Copied as usize + 1].fetch_add(copied, Relaxed);
        if synced_card_only(from, to - from) {
            COUNTS[0][What::NotKept as usize].fetch_add(1, Relaxed);
            COUNTS[0][What::NotKept as usize + 1].fetch_add(copied, Relaxed);
            not_kept(from, to, copied);
        }
    }
    mark_synced(from, to);
}

/// The intent not kept ([`What::NotKept`]) by where it fell, as
/// [`NOT_KEPT_WHERE`] names them: copies and bytes since the last line.
static NOT_KEPT_BY: [[AtomicU64; 2]; 5] = [const { [const { AtomicU64::new(0) }; 2] }; 5];
pub(crate) const NOT_KEPT_WHERE: [&str; 5] = [
    "after what shaders wrote went in there (4 frames)",
    "on pages shown at other addresses too",
    "neither, the first time in its allocation",
    "neither, again in its allocation",
    "not known (the views were being changed)",
];
/// The frames a landing of what shaders wrote is taken to explain a copy.
const LANDED_FRAMES: u64 = 4;

/// Bytes were copied into synced card-only memory `[from, to)`: where it
/// fell, counted, and the first 32 of a run and one in 1,024 after in a line
/// of their own (where, how much, the allocation, its age).
fn not_kept(from: u64, to: u64, copied: u64) {
    let entry = {
        let mut map = ALLOCS.write().unwrap_or_else(|e| e.into_inner());
        map.range_mut(..=from).next_back().filter(|(_, e)| e.end >= to).map(|(_, e)| {
            e.not_kept = e.not_kept.saturating_add(1);
            *e
        })
    };
    let times = entry.map_or(1, |e| e.not_kept);
    let cause = where_not_kept(from, to, times > 1);
    NOT_KEPT_BY[cause][0].fetch_add(1, Relaxed);
    NOT_KEPT_BY[cause][1].fetch_add(copied, Relaxed);
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 32 || n.is_multiple_of(1024) {
        let frame = crate::frame::current();
        let e = entry.unwrap_or(Entry { start: from, end: to, access: 0, heap: 0, synced: true, made: frame, synced_at: frame, not_kept: 1 });
        tracing::info!(
            n,
            at = format_args!("{from:#x}"),
            bytes = to - from,
            copied,
            allocation = format_args!("{:#x}", e.start),
            allocation_bytes = e.end - e.start,
            heap = e.heap,
            made_frames_ago = frame.saturating_sub(e.made),
            synced_frames_ago = frame.saturating_sub(e.synced_at),
            times,
            cause = NOT_KEPT_WHERE[cause],
            "memory by intent: copied into synced card-only memory"
        );
    }
}

/// Where a copy into synced card-only memory `[from, to)` fell, as an index
/// of [`NOT_KEPT_WHERE`]: after a landing of what shaders wrote (an echo of
/// ours still), on pages the title shows at other addresses too (bytes
/// written there), else the first time or `again`. Asks the views without
/// waiting on them.
fn where_not_kept(from: u64, to: u64, again: bool) -> usize {
    let (at, end) = (from as usize, to as usize);
    if crate::watch::landed_lately(at, end - at, LANDED_FRAMES) {
        return 0;
    }
    match crate::inplace::shown_elsewhere_now(at, end) {
        Some(true) => 1,
        Some(false) => 2 + usize::from(again),
        None => 4,
    }
}

/// Where a copy into `[from, to)` would fall as the intent not kept (an
/// index of [`NOT_KEPT_WHERE`]), asked before the copy and counting nothing;
/// `None` if the range is not synced card-only memory alone on its pages,
/// where a copy is no intent not kept. For `HLE_CHANGED_BYTES`
/// (`crate::changed::updating`).
#[cfg(feature = "diagnostics")]
pub(crate) fn not_kept_would_fall(from: u64, to: u64) -> Option<usize> {
    if from >= to || !synced_card_only(from, to - from) {
        return None;
    }
    // From the map: an entry's count is not kept in the threads' caches.
    let again = {
        let map = ALLOCS.read().unwrap_or_else(|e| e.into_inner());
        map.range(..=from).next_back().is_some_and(|(_, e)| e.end >= to && e.not_kept > 0)
    };
    Some(where_not_kept(from, to, again))
}

/// Card-only allocations alone on their pages wholly inside `[from, to)`,
/// just brought up, are synced.
fn mark_synced(from: u64, to: u64) {
    let unsynced = {
        let map = ALLOCS.read().unwrap_or_else(|e| e.into_inner());
        map.range(from..to).any(|(_, e)| e.end <= to && !e.synced && e.card_only_alone())
    };
    if !unsynced {
        return;
    }
    let mut map = ALLOCS.write().unwrap_or_else(|e| e.into_inner());
    let mut changed = false;
    let frame = crate::frame::current();
    for (_, e) in map.range_mut(from..to) {
        if e.end <= to && !e.synced && e.card_only_alone() {
            e.synced = true;
            e.synced_at = frame;
            synced_count(e, true);
            changed = true;
        }
    }
    if changed {
        GENERATION.fetch_add(1, Release);
    }
}

/// The layer copies `[src, src + len)` of title memory on the CPU (a title's
/// buffer copy done at submission): counted if that reads card-only memory
/// alone on its pages, whose shader writes `HLE_INTENT=1` leaves on the card.
/// Not 0 on a run: the switch is not safe on it.
pub(crate) fn copy_read(src: u64, len: u64) {
    if !counting() || len == 0 {
        return;
    }
    if covering(src, src.saturating_add(len)).is_some_and(Entry::card_only_alone) {
        COUNTS[0][What::CopyRead as usize].fetch_add(1, Relaxed);
        COUNTS[0][What::CopyRead as usize + 1].fetch_add(len, Relaxed);
    }
}

/// Whether the title told of any allocation (the hook is in and was used).
pub(crate) fn told() -> bool {
    ANY.load(Acquire)
}

/// Something wrote title memory `[at, at + len)` (our copies into it, a
/// remapping, an unmapping, a freeing): whatever was synced there is not.
pub(crate) fn written(at: u64, len: u64) {
    let_go(at, len);
}

/// Synced allocations let go, and their bytes, since the last line: by the
/// runtime's streaming ([`streamed`]), by what shaders wrote put into title
/// memory ([`echoed`]), by the same once it was in ([`echoed_again`]), at
/// the other addresses that show bytes written ([`written_elsewhere`]).
static LET_GO: [[AtomicU64; 2]; 4] = [const { [const { AtomicU64::new(0) }; 2] }; 4];

/// The runtime's streaming wrote title memory `[at, at + len)` (a file read
/// of DirectStorage, pages the title's mapping calls filled: the runtime's
/// `kernel_will_write`, `crate::watch::writing`): as [`written`], counted.
/// Not told, the bytes it brings to card-only memory brought up already
/// would be counted as the intent not kept, and with `HLE_INTENT=1` never
/// go up to the card.
pub(crate) fn streamed(at: u64, len: u64) {
    count_let_go(0, let_go(at, len));
}

/// What shaders wrote was put into title memory `[at, at + len)` by us (a
/// texture copied back, `crate::texback::land`; a landing,
/// `crate::watch::landed_beside`): as [`written`], counted. With
/// `HLE_INTENT=1` neither is done in synced card-only memory; told, the
/// echo of the counting mode is not taken for the title's own writes.
pub(crate) fn echoed(at: u64, len: u64) {
    count_let_go(1, let_go(at, len));
}

/// What shaders wrote is in title memory `[at, at + len)` now, told before
/// the write ([`echoed`]): told again, because a refresh in between may have
/// brought the allocation up whole and synced it before our bytes were in.
/// What this lets go is that case, counted.
pub(crate) fn echoed_again(at: u64, len: u64) {
    count_let_go(2, let_go(at, len));
}

/// Title memory `[at, at + len)` shows bytes written at another address
/// (the same physical pages; `crate::watch`'s `shown_also`): as
/// [`written`], counted.
pub(crate) fn written_elsewhere(at: u64, len: u64) {
    count_let_go(3, let_go(at, len));
}

fn count_let_go(who: usize, (allocations, bytes): (u64, u64)) {
    if allocations != 0 && counting() {
        LET_GO[who][0].fetch_add(allocations, Relaxed);
        LET_GO[who][1].fetch_add(bytes, Relaxed);
    }
}

/// Whatever was synced over `[at, at + len)` is not: the allocations let go
/// and their bytes.
fn let_go(at: u64, len: u64) -> (u64, u64) {
    if len == 0 || !ANY.load(Acquire) {
        return (0, 0);
    }
    let end = at.saturating_add(len);
    if !buckets(at, end).any(|b| SYNCED_IN[b].load(Relaxed) != 0) {
        return (0, 0);
    }
    let mut map = ALLOCS.write().unwrap_or_else(|e| e.into_inner());
    let (mut allocations, mut bytes) = (0, 0);
    let before = map.range(..at).next_back().filter(|(_, e)| e.end > at).map(|(&k, _)| k);
    let keys: Vec<u64> = before.into_iter().chain(map.range(at..end).map(|(&k, _)| k)).collect();
    for k in keys {
        if let Some(e) = map.get_mut(&k)
            && e.synced
        {
            e.synced = false;
            synced_count(e, false);
            allocations += 1;
            bytes += e.end - e.start;
        }
    }
    if allocations != 0 {
        GENERATION.fetch_add(1, Release);
    }
    (allocations, bytes)
}

/// Of shaders' writes to `[address, address + len)`: `None` if all of it is
/// still to be followed (snapshot, compare, copy back), or the pieces that
/// are. With `HLE_INTENT=1` card-only memory alone on its pages and synced
/// is cut out: its refreshes are skipped, so the card's copy is what holds.
/// Until it is synced, what shaders write there is followed as before, and
/// title memory stays what the card holds. Counted.
pub(crate) fn gpu_writes_cut(address: u64, len: u64) -> Option<Vec<(u64, u64)>> {
    if !counting() || len == 0 {
        return None;
    }
    count(What::GpuWrite, address, len);
    let end = address.saturating_add(len);
    if !skipping() || !buckets(address, end).any(|b| SYNCED_IN[b].load(Relaxed) != 0) {
        return None;
    }
    let kept = {
        let map = ALLOCS.read().unwrap_or_else(|e| e.into_inner());
        let first = map.range(..address).next_back().filter(|(_, e)| e.end > address).map_or(address, |(&k, _)| k);
        cut(map.range(first..end).map(|(_, e)| *e), address, end)
    };
    let skipped: u64 = len - kept.iter().map(|k| k.1).sum::<u64>();
    if skipped == 0 {
        return None;
    }
    SKIPPED[2].fetch_add(1, Relaxed);
    SKIPPED[3].fetch_add(skipped, Relaxed);
    Some(kept)
}

/// `[address, end)` less the synced card-only allocations alone on their
/// pages of `entries` (in address order), as (address, length) pieces.
fn cut(entries: impl Iterator<Item = Entry>, address: u64, end: u64) -> Vec<(u64, u64)> {
    let mut kept = Vec::new();
    let mut cursor = address;
    for e in entries {
        if e.end <= cursor || !e.synced || !e.card_only_alone() {
            continue;
        }
        if e.start >= end {
            break;
        }
        let (lo, hi) = (e.start.max(cursor), e.end.min(end));
        if lo > cursor {
            kept.push((cursor, lo - cursor));
        }
        cursor = hi;
    }
    if cursor < end {
        kept.push((cursor, end - cursor));
    }
    kept
}

/// A picked view's writes to `[start, start + len)` would be declared:
/// whether `HLE_INTENT=1` leaves them (card-only memory alone on its pages,
/// synced).
pub(crate) fn picked_skipped(start: u64, len: u64) -> bool {
    if !skipping() || len == 0 || !ANY.load(Acquire) {
        return false;
    }
    let skip = covering(start, start.saturating_add(len)).is_some_and(|e| e.synced && e.card_only_alone());
    if skip {
        SKIPPED[4].fetch_add(1, Relaxed);
    }
    skip
}

/// A texture at title address `at` would be copied back into title memory:
/// whether `HLE_INTENT=1` leaves it, because the CPU never reads its memory
/// (access 0 or 1). Counted.
pub(crate) fn texture_back_skipped(at: u64) -> bool {
    if !counting() || at == 0 {
        return false;
    }
    count(What::TextureBack, at, 1);
    let skip = skipping() && covering(at, at + 1).is_some_and(|e| e.access & 2 == 0);
    if skip {
        SKIPPED[5].fetch_add(1, Relaxed);
    }
    skip
}

/// Once a second (the sweep): every 5 s, the line.
pub(crate) fn sweep() {
    if mode() == Mode::Off {
        return;
    }
    static LAST: AtomicU64 = AtomicU64::new(0);
    static FRAME: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::coarse_ms();
    let last = LAST.load(Relaxed);
    if last == 0 {
        LAST.store(now, Relaxed);
        FRAME.store(crate::frame::current(), Relaxed);
        return;
    }
    if now < last + 5_000 {
        return;
    }
    LAST.store(now, Relaxed);
    let frame = crate::frame::current();
    let frames = frame.saturating_sub(FRAME.swap(frame, Relaxed)).max(1) as f64;
    let counts: Vec<[u64; WHATS]> = COUNTS.iter().map(|c| c.each_ref().map(|n| n.swap(0, Relaxed))).collect();
    let per = |class: usize, what: What| counts[class][what as usize] as f64 / frames;
    let mb = |class: usize, what: What| counts[class][what as usize + 1] as f64 / frames / f64::from(1 << 20);
    let by = |f: &dyn Fn(usize) -> String| (0..CLASSES).map(f).collect::<Vec<_>>().join(" / ");
    let skipped = SKIPPED.each_ref().map(|n| n.swap(0, Relaxed));
    let let_go = LET_GO.each_ref().map(|w| w.each_ref().map(|n| n.swap(0, Relaxed)));
    let live = LIVE.each_ref().map(|l| format!("{} ({} MB)", l[0].load(Relaxed), l[1].load(Relaxed) >> 20));
    let not_kept_by = NOT_KEPT_BY
        .iter()
        .zip(NOT_KEPT_WHERE)
        .map(|(n, name)| format!("{name} {} ({} bytes)", n[0].swap(0, Relaxed), n[1].swap(0, Relaxed)))
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!(
        "memory by intent ({}), a frame over {:.0} frames, by class card only / CPU writes / CPU reads / both / not told / mixed: \
         refreshes {} (over {} MB of ranges asked); copied {} ({} MB); shader writes followed {} ({} MB of ranges); \
         textures copied back {}; \
         copied into synced card-only memory (the intent not kept; 0 for HLE_INTENT=1 to be safe) {} ({} bytes) in 5 s; \
         copies on the CPU that read card-only memory (0 for HLE_INTENT=1 to be safe) {} ({} bytes) in 5 s; \
         the intent not kept by where it fell: {}; \
         synced memory let go in 5 s by the runtime's streaming {} ({} MB), by what shaders wrote put back {} ({} MB), \
         again once it was in {} ({} MB), at other addresses showing bytes written {} ({} MB). \
         Skipped in 5 s: {} refreshes, {} copies, {} shader writes ({} MB), {} picked declarations, {} textures not copied back. \
         Live allocations by class: {}; {} MB in heap 0, {} MB in heap 2; told {} allocations, {} freeings in 5 s",
        if skipping() { "HLE_INTENT=1" } else { "HLE_INTENT_COUNT=1" },
        frames,
        by(&|c| format!("{:.1}", per(c, What::Refresh))),
        by(&|c| format!("{:.2}", mb(c, What::Refresh))),
        by(&|c| format!("{:.1}", per(c, What::Copied))),
        by(&|c| format!("{:.2}", mb(c, What::Copied))),
        by(&|c| format!("{:.1}", per(c, What::GpuWrite))),
        by(&|c| format!("{:.2}", mb(c, What::GpuWrite))),
        by(&|c| format!("{:.2}", per(c, What::TextureBack))),
        counts[0][What::NotKept as usize],
        counts[0][What::NotKept as usize + 1],
        counts[0][What::CopyRead as usize],
        counts[0][What::CopyRead as usize + 1],
        not_kept_by,
        let_go[0][0],
        let_go[0][1] >> 20,
        let_go[1][0],
        let_go[1][1] >> 20,
        let_go[2][0],
        let_go[2][1] >> 20,
        let_go[3][0],
        let_go[3][1] >> 20,
        skipped[0],
        skipped[1],
        skipped[2],
        skipped[3] >> 20,
        skipped[4],
        skipped[5],
        live.join(" / "),
        LIVE_HEAP[0].load(Relaxed) >> 20,
        LIVE_HEAP[1].load(Relaxed) >> 20,
        TOLD[0].swap(0, Relaxed),
        TOLD[1].swap(0, Relaxed),
    );
}

/// For other modules' tests: `[from, to)` brought up whole, synced.
#[cfg(test)]
pub(crate) fn sync_for_test(from: u64, to: u64) {
    mark_synced(from, to);
}

/// For other modules' tests: whether `[at, at + len)` is synced card-only
/// memory alone on its pages.
#[cfg(test)]
pub(crate) fn synced_for_test(at: u64, len: u64) -> bool {
    synced_card_only(at, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switches_count_or_skip() {
        assert_eq!(mode_of(None, None), Mode::Off);
        assert_eq!(mode_of(Some("1"), None), Mode::Count);
        assert_eq!(mode_of(Some("0"), Some("0")), Mode::Off);
        assert_eq!(mode_of(None, Some(" 1 ")), Mode::Skip);
        assert_eq!(mode_of(Some("1"), Some("1")), Mode::Skip);
        assert_eq!(mode_of(Some("yes"), Some("on")), Mode::Off);
    }

    fn entry(start: u64, end: u64, access: u8) -> Entry {
        Entry { start, end, access, heap: 2, synced: false, made: 0, synced_at: 0, not_kept: 0 }
    }

    #[test]
    fn synced_card_only_memory_alone_on_its_pages_is_cut_out_of_shader_writes() {
        let page = 0x5_0000_0000u64;
        let synced = |start, end, access| Entry { synced: true, ..entry(start, end, access) };
        // Card only on its own pages; the CPU reads; card only sharing a page.
        let entries = [synced(page + 0x1000, page + 0x3000, 0), synced(page + 0x3000, page + 0x4000, 2), synced(page + 0x4000, page + 0x4800, 0)];
        assert_eq!(cut(entries.into_iter(), page, page + 0x5000), [(page, 0x1000), (page + 0x3000, 0x2000)]);
        // All of it card-only on its pages: nothing kept.
        assert_eq!(cut(entries.into_iter(), page + 0x1000, page + 0x3000), []);
        // A write inside a kept allocation: all of it.
        assert_eq!(cut(entries.into_iter(), page + 0x3100, page + 0x3200), [(page + 0x3100, 0x100)]);
        // Not synced yet: followed as before.
        assert_eq!(cut([entry(page + 0x1000, page + 0x3000, 0)].into_iter(), page + 0x1000, page + 0x3000), [(page + 0x1000, 0x2000)]);
    }

    #[test]
    fn only_card_only_memory_on_pages_of_its_own_is_left_alone() {
        assert!(entry(0x1000, 0x3000, 0).card_only_alone());
        assert!(!entry(0x1000, 0x3080, 0).card_only_alone());
        assert!(!entry(0x1080, 0x3000, 0).card_only_alone());
        assert!(!entry(0x1000, 0x3000, 1).card_only_alone());
        assert!(!entry(0x1000, 0x3000, 2).card_only_alone());
    }

    #[test]
    fn a_range_is_in_the_buckets_of_its_mib() {
        assert_eq!(buckets(0x5_0010_0000, 0x5_0010_0001).collect::<Vec<_>>(), [1]);
        assert_eq!(buckets(0x5_000f_ff00, 0x5_0010_0100).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(buckets(0, 1 << 40).count(), BUCKETS);
    }

    /// The registry: an allocation over another takes its place; synced is
    /// set by a whole copy and lost by a write; the classes of ranges.
    #[test]
    fn the_registry_follows_the_title() {
        let base = 0x7f_0000_0000u64;
        noted_alloc(base, 0x4000, 0, 2);
        noted_alloc(base + 0x4000, 0x100, 1, 1);
        assert_eq!(class_of(base + 0x10, base + 0x20), 0);
        assert_eq!(class_of(base + 0x4000, base + 0x4010), 1);
        assert_eq!(class_of(base + 0x3ff0, base + 0x4010), MIXED);
        assert_eq!(class_of(base + 0x10_0000, base + 0x10_0010), NOT_TOLD);
        // Not synced until a copy covers it whole.
        assert!(!synced_card_only(base, 0x100));
        mark_synced(base + 0x100, base + 0x4000);
        assert!(!synced_card_only(base, 0x100));
        mark_synced(base, base + 0x4000);
        assert!(synced_card_only(base + 0x100, 0x100));
        // A write of ours there: not synced.
        written(base + 0x2000, 8);
        assert!(!synced_card_only(base + 0x100, 0x100));
        mark_synced(base, base + 0x4000);
        assert!(synced_card_only(base, 0x4000));
        // An allocation over it takes its place; a freeing takes it out.
        noted_alloc(base + 0x1000, 0x1000, 3, 2);
        assert_eq!(class_of(base + 0x1000, base + 0x1100), 3);
        assert_eq!(class_of(base, base + 0x100), NOT_TOLD);
        assert!(!synced_card_only(base, 0x100));
        noted_free(base + 0x1000);
        noted_free(base + 0x4000);
        assert_eq!(class_of(base + 0x1000, base + 0x1100), NOT_TOLD);
    }

    /// The writes of ours that went by the registry before: the runtime's
    /// streaming, a landing of what shaders wrote (through the guards or
    /// beside them). Each lets synced card-only memory go, and says what.
    #[test]
    fn streaming_and_what_shaders_wrote_put_back_let_synced_memory_go() {
        let base = 0x7e_0000_0000u64;
        noted_alloc(base, 0x4000, 0, 2);
        let sync = || {
            mark_synced(base, base + 0x4000);
            assert!(synced_card_only(base, 0x4000));
        };
        sync();
        assert_eq!(let_go(base + 0x10_0000, 16), (0, 0), "nothing synced there");
        assert_eq!(let_go(base + 0x3ff0, 0x20), (1, 0x4000));
        assert!(!synced_card_only(base, 0x4000));
        sync();
        crate::watch::kernel_will_write((base + 0x1000) as usize, 0x100);
        assert!(!synced_card_only(base, 0x4000), "the runtime's streaming");
        sync();
        crate::watch::landing((base + 0x2000) as usize, 64);
        assert!(!synced_card_only(base, 0x4000), "a landing through the guards");
        sync();
        crate::watch::landed_beside(&[((base + 0x3000) / 4096) as usize], &[((base + 0x3000) as usize, 16)]);
        assert!(!synced_card_only(base, 0x4000), "a landing beside the guards");
        sync();
        crate::watch::landed((base + 0x2000) as usize, 64);
        assert!(!synced_card_only(base, 0x4000), "a landing through the guards, told again once in");
        noted_free(base);
    }

    /// A copy into synced card-only memory is told by where it fell: after
    /// a landing of what shaders wrote there, or neither (the first time in
    /// its allocation, or again); the allocation keeps its count.
    #[test]
    fn the_intent_not_kept_is_told_by_where_it_fell() {
        let base = 0x7d_0000_0000u64;
        assert_eq!(where_not_kept(base, base + 0x100, false), 2);
        assert_eq!(where_not_kept(base, base + 0x100, true), 3);
        crate::watch::landing((base + 0x1000) as usize, 0x100);
        assert_eq!(where_not_kept(base + 0x1000, base + 0x1100, true), 0);
        assert_eq!(where_not_kept(base + 0x10_0000, base + 0x10_0100, false), 2, "pages no landing went into");
        noted_alloc(base + 0x20_0000, 0x2000, 0, 2);
        not_kept(base + 0x20_0000, base + 0x20_0100, 0x100);
        not_kept(base + 0x20_0100, base + 0x20_0200, 0x100);
        let times = ALLOCS.read().unwrap().get(&(base + 0x20_0000)).map(|e| e.not_kept);
        assert_eq!(times, Some(2));
        noted_free(base + 0x20_0000);
    }

    /// Asked before a copy, where it would fall: nowhere outside synced
    /// card-only memory; the first time, then again once one was counted;
    /// the asking counts nothing.
    #[cfg(feature = "diagnostics")]
    #[test]
    fn where_a_copy_would_fall_is_told_before_it_and_counts_nothing() {
        let base = 0x7c_0000_0000u64;
        noted_alloc(base, 0x4000, 0, 2);
        assert_eq!(not_kept_would_fall(base, base + 0x4000), None, "not synced yet");
        mark_synced(base, base + 0x4000);
        assert_eq!(not_kept_would_fall(base, base + 0x4000), Some(2));
        assert_eq!(not_kept_would_fall(base + 0x1000, base + 0x2000), Some(2));
        assert_eq!(not_kept_would_fall(base, base + 0x5000), None, "past the allocation");
        assert_eq!(not_kept_would_fall(base + 0x1000, base + 0x1000), None, "nothing to copy");
        let times = || ALLOCS.read().unwrap().get(&base).map(|e| e.not_kept);
        assert_eq!(times(), Some(0), "the asking counts nothing");
        not_kept(base + 0x1000, base + 0x2000, 0x1000);
        assert_eq!(not_kept_would_fall(base + 0x1000, base + 0x2000), Some(3));
        assert_eq!(times(), Some(1));
        noted_free(base);
        assert_eq!(not_kept_would_fall(base, base + 0x4000), None, "freed");
    }
}
