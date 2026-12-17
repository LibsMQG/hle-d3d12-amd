//! The one place that says whether a change made for NVIDIA cards runs.
//!
//! Each [`Part`] runs on a discrete NVIDIA card only (DXGI `VendorId ==
//! 0x10de`, [`crate::host::Host::is_discrete_nvidia`]). On a card of any other
//! maker it does not, whatever its switch says: the callers then take the path
//! the layer had before the part was written, and nothing of the part is made
//! (no thread, no queue, no buffer).
//!
//! A diagnostics build, which is not what players get, runs the parts on any
//! card with `HLE_NVIDIA_PARTS=any`: so their code can be tried for faults on a
//! PC without an NVIDIA card before it goes to one that has it. What they gain
//! is not to be judged so.

use std::sync::OnceLock;

/// A change that runs on NVIDIA cards only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    /// A large submission goes to the card in two groups, the first while the
    /// second is prepared (`crate::host` `sendprep`).
    SplitSends,
    /// The title's submissions are prepared and sent on a thread of the
    /// layer's (`crate::submitahead`).
    SubmitAhead,
    /// One call at a time on the graphics queue and its swap chain, which two
    /// threads use with frame generation (`crate::host` `turns`).
    QueueTurns,
    /// With frame generation, the frame pacer's thread makes the swap chain's
    /// Present of the picture the title's thread recorded (`crate::dlssfg`).
    FgHandOff,
    /// With frame generation, shown pictures keep even steps when the card is
    /// a frame or more behind (`crate::dlssfg`). Off unless asked for.
    FgEvenSteps,
}

impl Part {
    const ALL: [Part; 5] =
        [Part::SplitSends, Part::SubmitAhead, Part::QueueTurns, Part::FgHandOff, Part::FgEvenSteps];

    fn switch(self) -> &'static str {
        match self {
            Part::SplitSends => "HLE_NV_SPLIT_SENDS",
            Part::SubmitAhead => "HLE_NV_SUBMIT_AHEAD",
            Part::QueueTurns => "HLE_NV_QUEUE_TURNS",
            Part::FgHandOff => "HLE_NV_FG_HAND_OFF",
            Part::FgEvenSteps => "HLE_NV_FG_EVEN_STEPS",
        }
    }

    /// Whether it runs on an NVIDIA card with its switch unset. The thread for
    /// the submissions does not: in community measurements it gained 5 % on an
    /// RTX 2060 SUPER with six cores and lost 7 % on an RTX 4070 SUPER. Nor
    /// does the pacer's present, to be tried first: the game may run up to a
    /// frame further ahead of what is shown, and with frame generation on a
    /// tester's RTX 3060 was already busy all the time, with no gap for it to fill.
    /// Nor do the even steps: on that card, busy all the time, the first generated
    /// picture is made a frame's work after the title's present; the even steps
    /// then stop waiting for it at half a step and send the title's own picture
    /// before it is made, so the card shows the two one right after the other
    /// (its runs of 2026-12-17: every wait ended unmade, the presents called
    /// 12-14 ms and 32-39 ms apart in turn). Waiting up to the cap, as before
    /// them, sends the title's picture as late as it can go (24 / 24 ms apart on
    /// the same card on 2026-12-13, before the even steps).
    fn by_default(self) -> bool {
        !matches!(self, Part::SubmitAhead | Part::FgHandOff | Part::FgEvenSteps)
    }

    fn what(self) -> &'static str {
        match self {
            Part::SplitSends => "large submissions sent in two groups",
            Part::SubmitAhead => "submissions prepared on a thread of their own",
            Part::QueueTurns => "one call at a time on the graphics queue and its swap chain",
            Part::FgHandOff => "frame generation: the title's picture presented by the frame pacer",
            Part::FgEvenSteps => "frame generation: even steps when the card is a frame behind",
        }
    }
}

/// Whether `part` runs: on an NVIDIA card only, and there as its switch says
/// (a word for on or off; anything else as unset).
fn runs(part: Part, nvidia: bool, switch: Option<&str>) -> bool {
    if !nvidia {
        return false;
    }
    match switch.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => part.by_default(),
    }
}

/// Whether the parts may run on this card.
fn card(nvidia: bool) -> bool {
    nvidia
        || cfg!(feature = "diagnostics")
            && std::env::var("HLE_NVIDIA_PARTS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("any"))
}

/// Whether `part` runs here. Settled at the first call with a host card made,
/// and the same for the rest of the run; no before that.
pub(crate) fn on(part: Part) -> bool {
    static ON: OnceLock<[bool; Part::ALL.len()]> = OnceLock::new();
    if let Some(on) = ON.get() {
        return on[part as usize];
    }
    let Some(host) = crate::host::host_if_initialized() else {
        return false;
    };
    ON.get_or_init(|| {
        let nvidia = card(host.is_discrete_nvidia());
        let on = Part::ALL.map(|p| runs(p, nvidia, std::env::var(p.switch()).ok().as_deref()));
        static SAY: OnceLock<bool> = OnceLock::new();
        if hle_core::logging::report_on(&SAY, "HLE_LOG_PARTS") {
            for (p, on) in Part::ALL.into_iter().zip(on) {
                tracing::info!(on, "NVIDIA only: {} ({})", p.what(), p.switch());
            }
        }
        on
    })[part as usize]
}

#[cfg(test)]
mod tests {
    use super::{Part, on, runs};

    #[test]
    fn no_part_runs_on_a_card_of_another_maker_whatever_its_switch_says() {
        for part in Part::ALL {
            for switch in [None, Some(""), Some("1"), Some("on"), Some("yes"), Some("0"), Some("2"), Some("any")] {
                assert!(!runs(part, false, switch), "{part:?} {switch:?}");
            }
        }
    }

    #[test]
    fn on_an_nvidia_card_each_part_goes_by_its_switch() {
        for part in Part::ALL {
            assert!(runs(part, true, Some("1")) && runs(part, true, Some(" On ")), "{part:?}");
            assert!(!runs(part, true, Some("0")) && !runs(part, true, Some("off")), "{part:?}");
            for unset in [None, Some(""), Some("2")] {
                assert_eq!(runs(part, true, unset), part.by_default(), "{part:?} {unset:?}");
            }
        }
        assert!(
            !Part::SubmitAhead.by_default() && !Part::FgHandOff.by_default() && !Part::FgEvenSteps.by_default(),
            "asked for, not given"
        );
    }

    #[test]
    fn each_part_has_its_place_and_a_switch_of_its_own() {
        for (i, part) in Part::ALL.into_iter().enumerate() {
            assert_eq!(part as usize, i);
            assert!(part.switch().starts_with("HLE_NV_"));
            assert!(Part::ALL.iter().filter(|p| p.switch() == part.switch()).count() == 1);
        }
    }

    /// On this PC's own card: the parts run only if it is an NVIDIA one.
    #[test]
    fn the_cards_maker_decides_here() {
        let nvidia = crate::host::host().is_some_and(|h| h.is_discrete_nvidia());
        if nvidia || std::env::var_os("HLE_NVIDIA_PARTS").is_some() {
            return;
        }
        for part in Part::ALL {
            assert!(!on(part), "{part:?}");
        }
    }
}
