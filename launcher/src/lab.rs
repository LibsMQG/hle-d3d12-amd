//! The Lab: the title's settings whose effect on this engine is not measured yet (the
//! `untested(...)` rows of crates/hle-game/src/settings.rs, listed in `ui/lab.json` by
//! `tools/lab-spec.py`). They live in the game's own `settings.ini` (beside its saves, section
//! `[untested]`), which the F10 menu writes too; the launcher reads it and, with the game closed,
//! changes one line at a time, keeping every other line and comment.
//!
//! What is changed goes with each game's report (`report.rs`), and so with the logs packed for us (logpack.rs, the Make the log pack button):
//! a tester's Lab choice and what it did arrive together, to study without testing here.

use std::collections::BTreeMap;

/// The Lab's settings, as the page has them too.
pub(crate) const LAB: &str = include_str!("ui/lab.json");

/// The Lab's settings: key and its values (`default` is always one more).
pub(crate) fn settings() -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = LAB;
    while let Some(at) = rest.find("\"key\": \"") {
        rest = &rest[at + 8..];
        let Some(end) = rest.find('"') else { break };
        let key = rest[..end].to_owned();
        let values = rest
            .find("\"values\": [")
            .and_then(|v| {
                let list = &rest[v + 11..];
                list.find(']').map(|e| &list[..e])
            })
            .map(|list| list.split(',').map(|s| s.trim().trim_matches('"').to_owned()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        out.push((key, values));
    }
    out
}

/// The `[untested]` section's values in a settings file's text: key → value, as written (the last
/// line of a key counts, as the engine reads it).
pub(crate) fn values(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t.eq_ignore_ascii_case("[untested]");
            continue;
        }
        if !inside || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let v = v.split([';', '#']).next().unwrap_or("").trim();
            out.insert(k.trim().to_owned(), v.to_owned());
        }
    }
    out
}

/// The Lab settings that are not at their default, as `key=value`.
pub(crate) fn changed(text: &str) -> Vec<String> {
    let known: Vec<String> = settings().into_iter().map(|(k, _)| k).collect();
    values(text)
        .into_iter()
        .filter(|(k, v)| known.contains(k) && !v.is_empty() && !v.eq_ignore_ascii_case("default"))
        .map(|(k, v)| format!("{k}={v}"))
        .collect()
}

/// `text` with `key` set to `value` in its `[untested]` section: the key's line changed in place
/// (its comment kept), else a line added at the section's end, else the section added at the end.
pub(crate) fn set(text: &str, key: &str, value: &str) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut inside = false;
    let mut section_end: Option<usize> = None;
    let mut found: Option<usize> = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with('[') {
            if inside {
                section_end = Some(i);
            }
            inside = t.eq_ignore_ascii_case("[untested]");
            continue;
        }
        if inside
            && !t.starts_with(';')
            && !t.starts_with('#')
            && t.split_once('=').is_some_and(|(k, _)| k.trim() == key)
        {
            found = Some(i);
        }
    }
    let line = format!("{key} = {value}");
    if let Some(i) = found {
        // Keep a comment after the value.
        let comment = lines[i].find([';', '#']).map(|c| format!(" {}", &lines[i][c..])).unwrap_or_default();
        lines[i] = format!("{line}{comment}");
    } else if let Some(start) = lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[untested]")) {
        let end = section_end.filter(|&e| e > start).unwrap_or(lines.len());
        // After the section's last line with something on it.
        let mut at = end;
        while at > start + 1 && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        lines.insert(at, line);
    } else {
        lines.push(String::new());
        lines.push("[untested]".to_owned());
        lines.push(line);
    }
    let mut out = lines.join(nl);
    out.push_str(nl);
    out
}

/// Whether `value` is one `key` takes (or `default`).
pub(crate) fn allowed(key: &str, value: &str) -> bool {
    value == "default" || settings().iter().any(|(k, vs)| k == key && vs.iter().any(|v| v == value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Lab row is one of the title's untested settings, and every one of those is a Lab row:
    /// `tools/lab-spec.py` writes `ui/lab.json` again after a change to them.
    #[test]
    fn the_lab_is_what_the_settings_say() {
        let code = include_str!("../../crates/hle-game/src/settings.rs");
        let rows = code.lines().filter(|l| l.trim_start().starts_with("untested(\"")).count();
        let lab = settings();
        assert_eq!(lab.len(), rows, "ui/lab.json is out of date: python -I tools/lab-spec.py");
        for (key, values) in &lab {
            assert!(code.contains(&format!("untested(\"{key}\"")), "{key} is not an untested setting");
            assert!(!values.is_empty(), "{key} has no values");
        }
    }

    #[test]
    fn reads_changes_and_sets_one_line() {
        let text = "; head\r\n[picture]\r\nresolution = default\r\n\r\n[untested]\r\n\r\n; Sun shadows.\r\ndirectional_shadow_quality = default\r\nlighting_quality = high ; mine\r\n\r\n[layer]\r\nx = 1\r\n";
        assert_eq!(changed(text), ["lighting_quality=high"]);
        let once = set(text, "directional_shadow_quality", "ultra");
        assert!(once.contains("directional_shadow_quality = ultra\r\n"));
        assert!(once.contains("; Sun shadows."));
        let twice = set(&once, "lighting_quality", "low");
        assert!(twice.contains("lighting_quality = low ; mine"));
        let added = set(&twice, "water_quality", "medium");
        assert_eq!(values(&added).get("water_quality").map(String::as_str), Some("medium"));
        assert!(added.contains("[layer]\r\nx = 1"));
        let fresh = set("", "water_quality", "low");
        assert_eq!(values(&fresh).get("water_quality").map(String::as_str), Some("low"));
        assert!(allowed("lighting_quality", "ultra") && allowed("lighting_quality", "default") && !allowed("lighting_quality", "x"));
    }
}
