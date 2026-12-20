//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_on(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// Whether a flag's value leaves its optimization on: unset, or anything but
/// `0` / `off`. The value is trimmed first: `set HLE_OPT_COPY_BATCH=0 ` in a
/// `.cmd` keeps the space, and the switch must still turn the path off.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "HLE_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

/// Finished small and copy lists' allocator leases and held copies released on
/// `hle-reaper`, off the submit thread.
/// `HLE_REAP_SMALL_LISTS=0` drops them inline as before.
#[inline]
pub(crate) fn reap_small_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_REAP_SMALL_LISTS", "finished small/copy lists released on the reaper")
}

/// The card copies' sweep skips when no copy changed.
/// `HLE_CARD_SWEEP_HINTS=0`: every copy swept at every submission as before.
#[inline]
pub(crate) fn card_sweep_hints() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_CARD_SWEEP_HINTS", "card copies' sweep skipped when nothing changed")
}

/// The heap pass claims its frame before it waits for the whole pass:
/// sibling recording threads go on at once.
/// `HLE_HEAP_CLAIM_EARLY=0`: they wait for the pass as before.
#[inline]
pub(crate) fn heap_claim_early() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "HLE_HEAP_CLAIM_EARLY", "heap pass claimed before the whole-pass lock")
}

/// Whether to install the title's native fence wait detour on supported builds.
/// `HLE_FENCE_WAIT=0` turns it off; `HLE_OPT_FENCE_WAIT=0` too.
pub fn opt_fence_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = flag_on(std::env::var_os("HLE_FENCE_WAIT").as_deref())
            && flag_on(std::env::var_os("HLE_OPT_FENCE_WAIT").as_deref());
        tracing::info!(on, "perf: title fence wait (HLE_FENCE_WAIT)");
        on
    })
}

#[inline]
pub(crate) fn opt_skip_untouched_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "HLE_OPT_SKIP_UNTOUCHED_LISTS",
        "skip submitting untouched title command lists",
    )
}

/// `HLE_SPLIT_SENDS=1` (opt-in): large submissions go to the card in two
/// groups (`crate::host` `sendprep`) on a card that is not NVIDIA's, while that
/// card has nothing to run but the submission before; on NVIDIA's `HLE_NV_SPLIT_SENDS` says it. Said only
/// when on.
pub(crate) fn opt_split_sends() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = hle_core::switch::on("HLE_SPLIT_SENDS");
        if on {
            tracing::info!("perf: large submissions sent in two groups (HLE_SPLIT_SENDS)");
        }
        on
    })
}

/// `HLE_OPT_RECORD_PRIORITY` (opt-in, unlike the flags above): 1 (`1` or
/// `on`) raises the title's recording threads to `THREAD_PRIORITY_HIGHEST`
/// (`crate::list`'s `recording_priority`); 2 (`ab`) switches that at every
/// frame-rate line, for a measurement in one run; 0 (unset or anything
/// else) leaves them as the title made them.
///
/// Windows only, as the docs say: off Windows the setting is not read here
/// at all and every reader reports 0, so raising the threads and the `ab`
/// line are silent no-ops.
pub(crate) fn opt_record_priority() -> u8 {
    #[cfg(windows)]
    {
        *RECORD_PRIORITY.get_or_init(|| {
            let mode = record_priority_mode(std::env::var_os("HLE_OPT_RECORD_PRIORITY").as_deref());
            if mode != 0 {
                tracing::info!(mode, "perf: title recording threads at HIGHEST priority (HLE_OPT_RECORD_PRIORITY)");
            }
            mode
        })
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// [`opt_record_priority`]'s mode, read once.
#[cfg(windows)]
static RECORD_PRIORITY: OnceLock<u8> = OnceLock::new();

/// [`opt_record_priority`]'s mode if it has been read (at the first reset of
/// a title list), else 0, without reading it: a report line asks this and
/// says nothing of the setting before the title has recorded anything.
/// Off Windows this is 0 without reading, like [`opt_record_priority`].
pub(crate) fn record_priority_if_read() -> u8 {
    #[cfg(windows)]
    {
        RECORD_PRIORITY.get().copied().unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// The mode a value of `HLE_OPT_RECORD_PRIORITY` asks for, through the
/// shared switch parser (`hle_core::switch::word_in`): the listed words
/// (`0`, `off`, `1`, `on`, `ab`, case-insensitive, padding ignored) map to
/// 0/0/1/1/2; unset or empty is 0, and any other spelling warns and is 0.
/// See [`opt_record_priority`]. Compiled where it is used: Windows builds
/// read it; tests anywhere exercise the parser (off Windows no reader calls
/// it, so a non-Windows build without tests would leave it dead).
#[cfg(any(windows, test))]
fn record_priority_mode(value: Option<&std::ffi::OsStr>) -> u8 {
    match hle_core::switch::word_in(
        "HLE_OPT_RECORD_PRIORITY",
        value,
        &["0", "off", "1", "on", "ab"],
    ) {
        Some("1" | "on") => 1,
        Some("ab") => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::flag_on;
    use std::ffi::OsStr;

    #[test]
    fn unset_or_other_values_leave_the_optimization_on() {
        assert!(flag_on(None));
        assert!(flag_on(Some(OsStr::new("1"))));
        assert!(flag_on(Some(OsStr::new("on"))));
        assert!(flag_on(Some(OsStr::new(""))));
    }

    #[test]
    fn zero_or_off_turn_it_off_even_with_spaces() {
        for v in ["0", "off", "OFF", "Off", "0 ", " 0", "off ", "\t0\r\n"] {
            assert!(
                !flag_on(Some(OsStr::new(v))),
                "{v:?} should turn the flag off"
            );
        }
    }

    #[test]
    fn record_priority_is_opt_in() {
        use super::record_priority_mode;
        for (v, mode) in [
            (None, 0),
            (Some(""), 0),
            (Some("0"), 0),
            (Some("off"), 0),
            (Some("yes"), 0),
            (Some("1"), 1),
            (Some(" on "), 1),
            (Some("ON"), 1),
            (Some("ab"), 2),
            (Some("AB\r\n"), 2),
        ] {
            assert_eq!(record_priority_mode(v.map(std::ffi::OsStr::new)), mode, "{v:?}");
        }
    }
}
