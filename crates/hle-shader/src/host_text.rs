//! The translator's source text as a host's shader cache key takes it.
//!
//! The key of every kept translation holds the text of the translator's sources
//! (`crate::sources`), so any edit there makes every card translate (and its driver compile)
//! everything again. Code that only an NVIDIA host runs changes no translation on the others,
//! so it stands between two marker lines, and the key of a host that is not NVIDIA's is made
//! of the text without those blocks:
//!
//! ```text
//! // NVIDIA-ONLY BEGIN
//! (lines only an NVIDIA host runs)
//! // NVIDIA-ONLY WAS|    a line these lines stand for, as it is without them
//! // NVIDIA-ONLY END
//! ```
//!
//! A `WAS|` line keeps in the other hosts' text the line the block takes the place of: the block
//! must then do on those hosts exactly what that line did. `tests/host_text.rs` holds the other
//! hosts' text to a fixed digest; the proof that the code follows the text is `hle translate`
//! over the game's shaders, the same bytes before and after.
//!
//! Not itself among the translator's sources: it makes no translation.

use std::borrow::Cow;

const BEGIN: &str = "// NVIDIA-ONLY BEGIN";
const END: &str = "// NVIDIA-ONLY END";
const WAS: &str = "// NVIDIA-ONLY WAS|";

/// `source` without its NVIDIA-only blocks. `None` where the marker lines do not pair up.
pub fn without_nvidia(source: &str) -> Option<Cow<'_, str>> {
    if !source.contains(BEGIN) && !source.contains(END) && !source.contains(WAS) {
        return Some(Cow::Borrowed(source));
    }
    let mut out = String::with_capacity(source.len());
    let mut inside = false;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        if text == BEGIN {
            if inside {
                return None;
            }
            inside = true;
        } else if text == END {
            if !inside {
                return None;
            }
            inside = false;
        } else if let Some(was) = line.trim_start().strip_prefix(WAS) {
            if !inside {
                return None;
            }
            out.push_str(was);
        } else if !inside {
            out.push_str(line);
        }
    }
    (!inside).then_some(Cow::Owned(out))
}

/// `source` as the key of a host takes it: all of it on NVIDIA, without the NVIDIA-only blocks
/// on any other. Where the markers do not pair up, all of it: one translation too many, never
/// a stale one.
pub fn for_host(source: &str, nvidia: bool) -> Cow<'_, str> {
    if nvidia {
        return Cow::Borrowed(source);
    }
    without_nvidia(source).unwrap_or(Cow::Borrowed(source))
}

#[cfg(test)]
mod tests {
    use super::{for_host, without_nvidia};

    #[test]
    fn blocks_go_and_the_lines_they_stand_for_stay() {
        let text = "a\n    // NVIDIA-ONLY BEGIN\n    new\n    // NVIDIA-ONLY WAS|    old  x\n    // NVIDIA-ONLY END\nb";
        assert_eq!(without_nvidia(text).unwrap(), "a\n    old  x\nb");
        assert_eq!(for_host(text, true), text);
        assert_eq!(for_host("plain\r\n", false), "plain\r\n");
    }

    #[test]
    fn markers_that_do_not_pair_up_leave_the_whole_text() {
        for text in [
            "// NVIDIA-ONLY BEGIN\nx",
            "x\n// NVIDIA-ONLY END\n",
            "// NVIDIA-ONLY WAS|x\n",
            "// NVIDIA-ONLY BEGIN\n// NVIDIA-ONLY BEGIN\n// NVIDIA-ONLY END\n",
        ] {
            assert!(without_nvidia(text).is_none(), "{text}");
            assert_eq!(for_host(text, false), text);
        }
    }
}
