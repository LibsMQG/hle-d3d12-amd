//! Large submissions sent in two groups (community work; on NVIDIA cards
//! `crate::nvidia` `Part::SplitSends`, on any other card only when asked with
//! `HLE_SPLIT_SENDS=1`, [`on`]): the title's lists of one submission go
//! to the card as two groups, the first as soon as it is prepared, so that the
//! card has work while the processor prepares the second.
//!
//! On a card that is not NVIDIA's only while that card has nothing to run but
//! the submission before, at most ([`worth`]): with more ahead of it the first
//! group starts no sooner, and the step from one submission to the next leaves
//! the card idle for 0.1 to 0.2 ms (measured on an RX 7900 XTX, where every
//! large submission was cut, 3 to 4 a frame, the card full or not, and only 0.2
//! to 2 of a frame's found it with under a millisecond of work).
//!
//! Both groups are planned and sent under one hold of the submission lock: no
//! other submission (what a queue held, the present's copy, the other host
//! queue's) comes between them, and the line of flights planned against stays
//! as it was read.
//!
//! A submission is cut before a list only where the lists after the cut
//! neither undo nor wait for what those before it are sent with:
//! - none of them runs work that may write title memory anywhere (`Step::Run`);
//! - none of their buffer copies writes a page the first group reads;
//! - none of them reads a page the first group writes (the shaders' writes, its
//!   read-backs, the copies done on the card), a host copy's own writes apart;
//! - no host copy that lies in the PC's memory is brought up to date by both:
//!   the card may be reading it for the first group still.
//!
//! Whatever is cut, the second group is prepared as any submission behind
//! flights in the air is (`super::late_blocked` waits where it must): the rules
//! above keep the cut from costing such a wait.

use std::sync::atomic::{AtomicU64, Ordering, Ordering::Relaxed};

use crate::object::This;

/// The least weight (lists, their steps, and 64 KiB of copied bytes, one
/// each) of a submission worth cutting.
const MIN_WEIGHT: u64 = 96;
/// Places looked at for a cut before the submission goes whole.
const MAX_TRIES: usize = 4;

/// Whether large submissions are sent in two groups here.
pub(crate) fn on() -> bool {
    crate::nvidia::on(crate::nvidia::Part::SplitSends) || crate::perf_flags::opt_split_sends()
}

/// Whether a submission is worth looking at for a cut: always where the part is
/// NVIDIA's, else only where the card has `done` all that was signalled ahead
/// (`ahead`) of the submission before: it is idle, or that submission is all it
/// has and may end while this one is prepared.
fn worth(nvidia: bool, done: u64, ahead: u64) -> bool {
    nvidia || done >= ahead
}

/// Per host queue, its fence's latest value when the latest submission sent from
/// here was begun (not kept where the part is NVIDIA's). A value a little old only
/// changes whether a submission is cut.
static AHEAD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The submissions looked at since the last report, those sent in two groups,
/// those heavy enough that had no place to cut, and those of more than one list
/// sent whole unlooked at, the card being busy ([`worth`]).
static LOOKED: AtomicU64 = AtomicU64::new(0);
static SPLIT: AtomicU64 = AtomicU64::new(0);
static NO_PLACE: AtomicU64 = AtomicU64::new(0);
static CARD_BUSY: AtomicU64 = AtomicU64::new(0);

/// What a step reads title memory for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Read {
    /// Bringing a host copy up to date.
    Refresh,
    /// Anything else: a buffer copy, a fill, work of the layer's.
    Other,
}

/// `[from, to)` out to whole pages, which is what the write watch and the host
/// copies' staleness go by.
fn pages(from: usize, to: usize) -> (usize, usize) {
    let mask = crate::watch::PAGE - 1;
    let a = from & !mask;
    let b = to.saturating_add(mask) & !mask;
    (a, b.max(a))
}

/// What the preparation of one title list reads and writes, in whole pages.
#[derive(Default)]
struct Summary {
    weight: u64,
    /// It has a step that may write title memory anywhere.
    run: bool,
    /// What its steps read: the host copy brought up to date (0: none), from,
    /// to, and what for.
    reads: Vec<(usize, usize, usize, Read)>,
    /// What it writes that a later preparation must see: the host copy it is
    /// written in (0: title memory), from, to.
    writes: Vec<(usize, usize, usize)>,
    /// What its buffer copies write of title memory.
    title_writes: Vec<(usize, usize)>,
    /// The host copies in the PC's memory it brings up to date.
    refreshed_here: Vec<usize>,
}

/// The summary of a title list's host lists, with what the flights in the air
/// write (joined, and by host copy).
fn summary(hosts: &[&super::HostList], written: &[(usize, usize)], by_copy: &[(usize, usize, usize)]) -> Summary {
    use super::Step;
    let mut s = Summary::default();
    for host in hosts {
        let deferred = host.deferred();
        s.weight += 1;
        for step in &deferred.copies {
            s.weight += 1;
            match step {
                &Step::Copy(dst, src, len, _) => {
                    s.weight += (len >> 16) as u64;
                    let (src_end, dst_end) = (src.saturating_add(len), dst.saturating_add(len));
                    let (from, to) = pages(src, src_end);
                    let (a, b) = pages(dst, dst_end);
                    s.reads.push((0, from, to, Read::Other));
                    s.reads.push((0, a, b, Read::Other));
                    s.title_writes.push((a, b));
                    // Done on the card behind the flights: its bytes are not
                    // there for a later preparation either.
                    if super::touches(written, src, src_end) || super::touches(written, dst, dst_end) {
                        s.writes.push((0, a, b));
                    }
                }
                &Step::Fill(_, src, len, _) => {
                    s.weight += (len >> 16) as u64;
                    let (from, to) = pages(src, src.saturating_add(len));
                    s.reads.push((0, from, to, Read::Other));
                }
                &Step::HostRead(src, len, _) => {
                    let (from, to) = pages(src, src.saturating_add(len));
                    s.reads.push((0, from, to, Read::Other));
                }
                Step::Refresh(copy, address, len, _) | Step::Exact(copy, address, len, _) => {
                    let (from, to) = (*address, address.saturating_add(*len));
                    let mine = std::sync::Arc::as_ptr(copy) as usize;
                    let (a, b) = pages(from, to);
                    s.reads.push((mine, a, b, Read::Refresh));
                    if !copy.carded() && !s.refreshed_here.contains(&mine) {
                        s.refreshed_here.push(mine);
                    }
                    // Refreshed on the card from another copy's bytes.
                    if matches!(step, Step::Refresh(..)) && super::touches_other(written, by_copy, mine, from, to) {
                        for &(owner, a, b) in by_copy.iter().filter(|w| w.0 != mine && w.1 < to && from < w.2) {
                            let (a, b) = pages(a.max(from), b.min(to));
                            s.writes.push((owner, a, b));
                        }
                    }
                }
                Step::GpuWrite(copy, address, len) => {
                    let (a, b) = pages(*address, address.saturating_add(*len));
                    s.writes.push((std::sync::Arc::as_ptr(copy) as usize, a, b));
                }
                Step::Run(_) => s.run = true,
                Step::Host(_) => {}
            }
        }
        for &(_, at, [row, rows, pitch]) in deferred.backs.iter() {
            if row > 0 && rows > 0 {
                let span = rows.saturating_sub(1).saturating_mul(pitch).saturating_add(row);
                let (a, b) = pages(at, at.saturating_add(span));
                s.writes.push((0, a, b));
            }
        }
    }
    s
}

/// The lists before a cut, together.
#[derive(Default)]
struct Before {
    written: Vec<(usize, usize)>,
    by_copy: Vec<(usize, usize, usize)>,
    read: Vec<(usize, usize)>,
    refreshed_here: Vec<usize>,
}

impl Before {
    fn take(&mut self, s: &Summary) {
        super::join_ranges(&mut self.written, s.writes.iter().map(|&(_, a, b)| (a, b)));
        super::join_copy_ranges(&mut self.by_copy, s.writes.iter().copied());
        super::join_ranges(&mut self.read, s.reads.iter().map(|&(_, a, b, _)| (a, b)));
        for &copy in &s.refreshed_here {
            if !self.refreshed_here.contains(&copy) {
                self.refreshed_here.push(copy);
            }
        }
    }
}

/// Whether the submission can be cut between `before` and `after`.
fn can_cut(before: &Before, after: &[Summary]) -> bool {
    if after.iter().any(|s| s.run) {
        return false;
    }
    if after.iter().flat_map(|s| &s.refreshed_here).any(|copy| before.refreshed_here.contains(copy)) {
        return false;
    }
    if after.iter().flat_map(|s| &s.title_writes).any(|&(a, b)| super::touches(&before.read, a, b)) {
        return false;
    }
    if before.written.is_empty() {
        return true;
    }
    // A submission brings a host copy up to date over one span, from the first
    // byte its lists ask for to the last (`super::Batch`): the span counts,
    // not the ranges. One over another copy's writes would wait for them; one
    // made of several ranges that goes over the copy's own writes would put the
    // title's older bytes between them over what the first group's shaders
    // write.
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::new();
    for &(copy, a, b, why) in after.iter().flat_map(|s| &s.reads) {
        if why != Read::Refresh {
            if super::touches(&before.written, a, b) {
                return false;
            }
            continue;
        }
        match spans.iter_mut().find(|s| s.0 == copy) {
            Some(span) => *span = (copy, span.1.min(a), span.2.max(b), span.3 + 1),
            None => spans.push((copy, a, b, 1)),
        }
    }
    spans.iter().all(|&(copy, a, b, ranges)| {
        let own = || before.by_copy.iter().any(|&(owner, from, to)| owner == copy && from < b && to > a);
        !super::touches_other(&before.written, &before.by_copy, copy, a, b) && (ranges == 1 || !own())
    })
}

/// Where a submission of these lists is cut: the first list of the second
/// group, near the half of its weight; `None` to send it whole.
fn cut(lists: &[Summary]) -> Option<usize> {
    let total: u64 = lists.iter().map(|s| s.weight).sum();
    if lists.len() < 2 || total < MIN_WEIGHT {
        return None;
    }
    let mut before = Before::default();
    let mut weight = 0;
    let mut tries = 0;
    for at in 1..lists.len() {
        weight += lists[at - 1].weight;
        before.take(&lists[at - 1]);
        if weight < total / 2 {
            continue;
        }
        if can_cut(&before, &lists[at..]) {
            return Some(at);
        }
        tries += 1;
        if tries == MAX_TRIES {
            break;
        }
    }
    None
}

/// Whether the lists weigh [`MIN_WEIGHT`]: told without a summary of any, so
/// that small submissions cost nothing more.
fn heavy(lists: &[Vec<&super::HostList>]) -> bool {
    let mut weight = 0;
    for host in lists.iter().flatten() {
        let deferred = host.deferred();
        weight += 1 + deferred.copies.len() as u64;
        if weight >= MIN_WEIGHT {
            return true;
        }
        for step in &deferred.copies {
            if let super::Step::Copy(_, _, len, _) | super::Step::Fill(_, _, len, _) = step {
                weight += (len >> 16) as u64;
            }
        }
        if weight >= MIN_WEIGHT {
            return true;
        }
    }
    false
}

/// Where `lists` are cut, if anywhere. Called with the submission lock held.
fn place(lists: &[This]) -> Option<usize> {
    // The same list named twice runs twice from one taking
    // (`crate::list::detach`): not cut.
    if lists.len() < 2 || (1..lists.len()).any(|i| !lists[i].is_null() && lists[..i].contains(&lists[i])) {
        return None;
    }
    let hosts: Vec<Vec<&super::HostList>> = lists.iter().map(|&l| crate::list::host_lists_of(l)).collect();
    if !heavy(&hosts) {
        return None;
    }
    LOOKED.fetch_add(1, Relaxed);
    let (written, by_copy) = {
        let line = super::line();
        (line.written.clone(), line.by_copy.clone())
    };
    let sums: Vec<Summary> = hosts.iter().map(|h| summary(h, &written, &by_copy)).collect();
    let at = cut(&sums);
    if at.is_some() { &SPLIT } else { &NO_PLACE }.fetch_add(1, Relaxed);
    at
}

/// Sends the title's lists `lists`, none of which waits for a memory value, to
/// host queue `queue` ahead ([`super::Host::execute_late`]), as two groups
/// where they can be cut.
pub(crate) fn execute(host: &super::Host, lists: &[This], queue: usize) {
    let nvidia = crate::nvidia::on(crate::nvidia::Part::SplitSends);
    if lists.len() < 2 {
        if !nvidia {
            AHEAD[queue].store(host.signalled[queue].load(Ordering::Acquire), Relaxed);
        }
        let (taken, order) = crate::list::detach(lists);
        host.execute_late(taken, order, queue, [0; 2]);
        return;
    }
    host.sweep(true);
    let submitted = host.submitted.lock().unwrap_or_else(|e| e.into_inner());
    let (done, ahead) = if nvidia {
        (0, 0)
    } else {
        // SAFETY: a plain query.
        (unsafe { host.fences[queue].GetCompletedValue() }, AHEAD[queue].swap(submitted[queue], Relaxed))
    };
    let at = if worth(nvidia, done, ahead) {
        place(lists)
    } else {
        CARD_BUSY.fetch_add(1, Relaxed);
        None
    };
    let groups = match at {
        Some(at) => [&lists[..at], &lists[at..]],
        None => [lists, &[]],
    };
    let mut submitted = Some(submitted);
    for group in groups.into_iter().filter(|g| !g.is_empty()) {
        let (taken, order) = crate::list::detach(group);
        submitted = host.execute_late_held(submitted, taken, order, queue, [0; 2]);
    }
}

/// Behind the submission stages' line (`crate::submitzones::report`): how many
/// submissions went in two groups since the last one, per frame.
pub(crate) fn report(frames: f64) {
    if !on() {
        return;
    }
    let per = |n: &AtomicU64| n.swap(0, Relaxed) as f64 / frames;
    tracing::info!(
        "large submissions, per frame: {:.2} looked at, {:.2} sent in two groups, {:.2} with no place to cut, {:.2} \
         sent whole behind work the card still had",
        per(&LOOKED),
        per(&SPLIT),
        per(&NO_PLACE),
        per(&CARD_BUSY)
    );
}

#[cfg(test)]
mod tests {
    use super::{Before, Read, Summary, can_cut, cut, pages, worth};

    fn lists(n: usize, weight: u64) -> Vec<Summary> {
        (0..n).map(|_| Summary { weight, ..Summary::default() }).collect()
    }

    #[test]
    fn a_busy_card_that_is_not_nvidias_gets_its_submissions_whole() {
        assert!(!worth(false, 6, 7), "the submission before has not begun");
        assert!(worth(false, 7, 7), "the submission before is all it has");
        assert!(worth(false, 9, 7), "idle");
        assert!(worth(false, 0, 0), "nothing sent yet");
        assert!(worth(true, 6, 7), "NVIDIA cards: as before");
    }

    #[test]
    fn lists_that_share_nothing_are_cut_at_half_the_weight() {
        assert_eq!(cut(&lists(8, 20)), Some(4));
        let mut uneven = lists(4, 10);
        uneven[0].weight = 200;
        assert_eq!(cut(&uneven), Some(1));
    }

    #[test]
    fn a_small_submission_or_a_single_list_goes_whole() {
        assert_eq!(cut(&lists(8, 2)), None);
        assert_eq!(cut(&lists(1, 1000)), None);
        assert_eq!(cut(&[]), None);
    }

    #[test]
    fn work_that_may_write_anywhere_stays_with_what_is_before_it() {
        let mut l = lists(8, 20);
        l[7].run = true;
        assert_eq!(cut(&l), None);
        // In the first group it does no harm.
        l[7].run = false;
        l[0].run = true;
        assert_eq!(cut(&l), Some(4));
    }

    #[test]
    fn a_later_copy_onto_a_page_read_before_keeps_the_submission_whole() {
        let mut l = lists(4, 32);
        let (a, b) = pages(0x10_0000, 0x10_0100);
        l[0].reads.push((0, a, b, Read::Other));
        // Other bytes of the same page.
        l[3].title_writes.push(pages(0x10_8000, 0x10_8100));
        assert_eq!(cut(&l), None);
        l[3].title_writes[0] = pages(0x20_0000, 0x20_0100);
        assert_eq!(cut(&l), Some(2));
    }

    #[test]
    fn a_later_read_of_what_is_written_before_keeps_the_submission_whole() {
        let mut l = lists(4, 32);
        l[0].writes.push((0xAAA, 0x4_0000, 0x5_0000));
        l[3].reads.push((0xBBB, 0x4_0000, 0x5_0000, Read::Refresh));
        assert_eq!(cut(&l), None, "another copy's refresh");
        l[3].reads[0] = (0xAAA, 0x4_0000, 0x5_0000, Read::Refresh);
        assert_eq!(cut(&l), Some(2), "the copy's own writes");
        l[3].reads[0] = (0, 0x4_0000, 0x5_0000, Read::Other);
        assert_eq!(cut(&l), None, "a fill or a copy of those bytes");
    }

    #[test]
    fn a_copy_in_the_pcs_memory_is_not_brought_up_to_date_by_both_groups() {
        let mut l = lists(4, 32);
        l[0].refreshed_here.push(0xCCC);
        l[3].refreshed_here.push(0xCCC);
        assert_eq!(cut(&l), None);
        l[3].refreshed_here[0] = 0xDDD;
        assert_eq!(cut(&l), Some(2));
    }

    #[test]
    fn a_refresh_counts_by_its_whole_span() {
        // Two ranges around what the first list's shaders write of the same
        // copy: their span goes over it.
        let mut l = lists(3, 32);
        l[0].writes.push((0xAAA, 0x4_0000, 0x5_0000));
        l[1].reads.push((0xAAA, 0x3_0000, 0x3_1000, Read::Refresh));
        l[2].reads.push((0xAAA, 0x3_0000, 0x3_1000, Read::Refresh));
        l[2].reads.push((0xAAA, 0x6_0000, 0x6_1000, Read::Refresh));
        let mut before = Before::default();
        before.take(&l[0]);
        assert!(!can_cut(&before, &l[1..]));
        before.take(&l[1]);
        assert!(!can_cut(&before, &l[2..]));
        assert_eq!(cut(&l), None);
        // The same around another copy's writes.
        let mut l = lists(2, 64);
        l[0].writes.push((0xAAA, 0x4_0000, 0x5_0000));
        l[1].reads.push((0xBBB, 0x3_0000, 0x3_1000, Read::Refresh));
        l[1].reads.push((0xBBB, 0x6_0000, 0x6_1000, Read::Refresh));
        assert_eq!(cut(&l), None);
    }

    #[test]
    fn a_few_places_are_looked_at_and_no_more() {
        // Nothing can be cut until the last list: the search gives up first.
        let mut l = lists(12, 20);
        for s in &mut l[..11] {
            s.refreshed_here.push(1);
        }
        assert_eq!(cut(&l), None);
        let mut l = lists(6, 20);
        for s in &mut l[..5] {
            s.refreshed_here.push(1);
        }
        assert_eq!(cut(&l), Some(5));
    }
}
