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

/// The Lab's engine tests (`ui/engine-tests.json`): `HLE_...` switches a test turns away from the
/// release's default. Chosen in the Lab, kept as the choice `LabEngine` (`NAME=value;...`) in the
/// launcher's choices file, and passed at Start by `launcher.ps1` under the extra settings (`More`),
/// which win for the same name. The release default is always one more choice: not passed.
pub(crate) const ENGINE: &str = include_str!("ui/engine-tests.json");

/// What some Lab settings did when they were tried here, with the run's log saying they ran
/// (`ui/lab-tried.json`, key → words): shown under the setting, launcher only (the F10 menu and the
/// game's settings file keep the setting's own words).
pub(crate) const TRIED: &str = include_str!("ui/lab-tried.json");

/// The engine tests: name and the values it takes (the release default is not one of them).
pub(crate) fn engine_tests() -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = ENGINE;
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

/// The engine tests in `NAME=value;...` (the `LabEngine` choice, or a start's extra settings) that are
/// set to one of their test values, as `NAME=value`, in the list's order; anything else is left out.
pub(crate) fn engine_changed(pairs: &str) -> Vec<String> {
    let set: Vec<(String, String)> = pairs
        .split(';')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().trim_matches(['"', '\'']).to_owned()))
        .collect();
    engine_tests()
        .into_iter()
        .filter_map(|(key, values)| {
            let v = set.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(&key)).map(|(_, v)| v.clone())?;
            values.contains(&v).then(|| format!("{key}={v}"))
        })
        .collect()
}

/// Whether `name` is one of the engine tests.
#[cfg(test)]
pub(crate) fn is_engine_test(name: &str) -> bool {
    engine_tests().iter().any(|(k, _)| k.eq_ignore_ascii_case(name.trim()))
}

/// The game's `[picture]` settings the Graphics tab sets: [`LIVE`]'s, and those that make its renderer again when changed in game (the `When::Reset` rows of
/// the `[picture]` section of crates/hle-game/src/settings.rs, but the upscaler's, which the
/// Graphics tab sets already): key, label, about, values. The F10 menu has them too, with a word
/// on the pause they bring; here they are chosen before Start, in the same file, so the last
/// change counts, made here or in game.
pub(crate) const PICTURE: &[(&str, &str, &str, &[&str])] = &[
    ("crowd_density", "Crowd", "Scales down the people on the streets, as a part of the game's own number (100%). Fewer are less work for the processor, the limit in the city. Counts for whoever appears from then on. Game build 1.0.2.1 only.", &["0%", "25%", "50%", "75%", "100%"]),
    ("traffic_density", "Traffic", "Scales down the vehicles, driven and parked, as a part of the game's own number (100%). Fewer are less work for the processor, the limit in the city. Counts for those that appear from then on. Game build 1.0.2.1 only.", &["0%", "25%", "50%", "75%", "100%"]),
    (
        "taa",
        "Temporal anti-aliasing",
        "The game's own temporal anti-aliasing: 0 turns it off, 1 or 2 on (the game itself sets 2). Under AMD FSR the game uses FSR's anti-aliasing instead. Tried here: 0, 1 and 2 did not change the grain in sunlit patches; lower looked a little worse.",
        &["0", "1", "2"],
    ),
    ("motion_blur", "Motion blur", "The game's motion blur.", &["off", "on"]),
    (
        "scaling_mode",
        "Render scale (game's own)",
        "The game's own render size as a part of the output size; while AMD FSR upscales, its size is used instead.",
        &["1/1", "1/2", "2/3", "3/4", "4/5", "5/6", "7/8", "9/10", "11/12", "14/15", "29/30"],
    ),
    (
        "sync_interval",
        "Sync interval",
        "Screen refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        &["1", "2", "3", "4"],
    ),
];

/// Those of [`PICTURE`] that count at once in game, with no pause (`When::Now`).
#[cfg(test)]
const LIVE: &[&str] = &["crowd_density", "traffic_density"];

/// The section [`PICTURE`]'s settings are in.
pub(crate) const PICTURE_SECTION: &str = "picture";

/// The `[untested]` section's values in a settings file's text: key → value, as written (the last
/// line of a key counts, as the engine reads it).
pub(crate) fn values(text: &str) -> BTreeMap<String, String> {
    values_in(text, "untested")
}

/// [`values`] of section `section`.
pub(crate) fn values_in(text: &str, section: &str) -> BTreeMap<String, String> {
    let header = format!("[{section}]");
    let mut out = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t.eq_ignore_ascii_case(&header);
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
    set_in(text, "untested", key, value)
}

/// [`set`] in section `section`.
pub(crate) fn set_in(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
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
            inside = t.eq_ignore_ascii_case(&header);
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
    } else if let Some(start) = lines.iter().position(|l| l.trim().eq_ignore_ascii_case(&header)) {
        let end = section_end.filter(|&e| e > start).unwrap_or(lines.len());
        // After the section's last line with something on it.
        let mut at = end;
        while at > start + 1 && lines[at - 1].trim().is_empty() {
            at -= 1;
        }
        lines.insert(at, line);
    } else {
        lines.push(String::new());
        lines.push(header);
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

/// Whether `value` is one [`PICTURE`]'s `key` takes (or `default`).
pub(crate) fn picture_allowed(key: &str, value: &str) -> bool {
    PICTURE.iter().any(|(k, _, _, vs)| *k == key && (value == "default" || vs.contains(&value)))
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

    /// Every [`PICTURE`] row is a setting of the `[picture]` page the title takes by making its
    /// renderer again, with the same values, and every such one but the upscaler's is a row.
    #[test]
    fn the_picture_rows_are_what_the_settings_say() {
        let code = include_str!("../../crates/hle-game/src/settings.rs");
        let block = |key: &str| -> &str {
            let at = code.find(&format!("key: \"{key}\"")).unwrap_or_else(|| panic!("{key} is not a setting"));
            let rest = &code[at..];
            &rest[..rest.find("    },").unwrap()]
        };
        // A setting's choices: written in its block, or the on/off ones it names (`choices: SWITCH`).
        let switch = code.lines().find(|l| l.starts_with("const SWITCH:")).expect("the on/off choices");
        let population = code.lines().find(|l| l.starts_with("const POPULATION:")).expect("the crowd and traffic choices");
        for (key, label, about, values) in PICTURE {
            let b = block(key);
            let when = if LIVE.contains(key) { "when: When::Now" } else { "when: When::Reset" };
            assert!(b.contains("page: Page::Picture") && b.contains(when), "{key} is not a [picture] setting with {when}");
            assert!(!label.is_empty() && !about.is_empty());
            let choices = if b.contains("choices: SWITCH") {
                switch
            } else if b.contains("choices: POPULATION") {
                population
            } else {
                b
            };
            if LIVE.contains(key) {
                assert!(b.contains(&format!("about: \"{about}\"")), "{key}: the words differ from the setting's");
            }
            for v in *values {
                assert!(choices.contains(&format!("c(\"{v}\"")), "{key}: {v} is not one of its values");
            }
            assert_eq!(choices.matches("c(\"").count(), values.len(), "{key}: values differ from the setting's");
        }
        let mut resets = 0;
        for part in code.split("Setting {").skip(1) {
            let part = &part[..part.find("    },").unwrap_or(part.len())];
            if part.contains("page: Page::Picture") && part.contains("when: When::Reset") && !part.contains("Target::Upscaler") {
                resets += 1;
            }
        }
        assert_eq!(resets + LIVE.len(), PICTURE.len(), "a [picture] reset setting is missing from PICTURE");
    }

    /// Every tried note is about a Lab setting, and says something.
    #[test]
    fn the_tried_notes_are_lab_settings() {
        let keys: Vec<String> = settings().into_iter().map(|(k, _)| k).collect();
        let mut n = 0;
        for line in TRIED.lines().filter(|l| l.trim_start().starts_with('"')) {
            let key = line.trim_start().trim_start_matches('"');
            let key = &key[..key.find('"').unwrap()];
            assert!(keys.iter().any(|k| k == key), "{key} is not a Lab setting");
            assert!(line.contains(": \"") && line.len() > key.len() + 12, "{key}: no words");
            n += 1;
        }
        assert!(n > 0);
    }

    /// The page's F10_KEYS are the Lab settings in the compact F10 menu's Shadows section.
    #[test]
    fn the_page_knows_the_f10_shadow_rows() {
        let compact = include_str!("../../crates/hle-system/src/settings/look/compact.rs");
        let at = compact.find("\"compact.tab.shadows\"").expect("the compact menu's Shadows section");
        let list = &compact[at..];
        let list = &list[list.find("&[").unwrap() + 2..list.find(']').unwrap()];
        let keys: Vec<String> = list.split(',').map(|k| k.trim().trim_matches('"').to_owned()).filter(|k| !k.is_empty()).collect();
        let lab: Vec<String> = settings().into_iter().map(|(k, _)| k).collect();
        assert!(keys.iter().all(|k| lab.contains(k)), "{keys:?}");
        let quoted = keys.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(", ");
        let page = include_str!("ui/index.html");
        assert!(page.contains(&format!("const F10_KEYS = [{quoted}];")), "F10_KEYS in ui/index.html differs from compact.rs");
    }

    /// The page lists the same rows, in the same order (its `PIC_KEYS`, ui/index.html).
    #[test]
    fn the_page_lists_the_picture_rows() {
        let page = include_str!("ui/index.html");
        let keys = PICTURE.iter().map(|(k, ..)| format!("'{k}'")).collect::<Vec<_>>().join(", ");
        assert!(page.contains(&format!("const PIC_KEYS = [{keys}];")), "PIC_KEYS in ui/index.html differs from PICTURE");
    }

    /// Every engine test is a switch the engine reads (its name, quoted, in the code under
    /// crates/), with values, a label, an about and what to look for; none twice.
    #[test]
    fn the_engine_tests_are_switches_the_engine_reads() {
        fn sources(dir: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(dir).expect("crates readable").flatten() {
                let p = e.path();
                if p.is_dir() {
                    sources(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
                }
            }
        }
        let mut code = String::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("crates"), &mut code);
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("apps"), &mut code);
        let tests = engine_tests();
        assert!(tests.len() >= 10, "engine-tests.json read: {}", tests.len());
        assert_eq!(tests[0].0, "HLE_LEGACY_MUL", "the ghosting test comes first");
        for (i, (key, values)) in tests.iter().enumerate() {
            assert!(key.starts_with("HLE_"), "{key}");
            assert!(code.contains(&format!("\"{key}\"")), "{key} is not read by the engine (crates/, apps/)");
            assert!(!values.is_empty(), "{key} has no values");
            assert!(!tests[..i].iter().any(|(k, _)| k == key), "{key} twice");
        }
        assert_eq!(ENGINE.matches("\"label\": \"").count(), tests.len());
        assert_eq!(ENGINE.matches("\"about\": \"").count(), tests.len());
        assert_eq!(ENGINE.matches("\"look\": \"").count(), tests.len());
        assert_eq!(ENGINE.matches("\"labels\": [").count(), tests.len());
        assert!(!ENGINE.to_ascii_lowercase().contains("</script"));
    }

    #[test]
    fn engine_changes_are_read_from_pairs() {
        assert_eq!(engine_changed(""), Vec::<String>::new());
        assert_eq!(
            engine_changed("HLE_D3D12_DRED=1; HLE_LEGACY_MUL=exact;HLE_OTHER=1;HLE_RETIRED_NULL=2"),
            ["HLE_LEGACY_MUL=exact", "HLE_D3D12_DRED=1"]
        );
        // The last of a name counts, as in the extra settings.
        assert_eq!(engine_changed("HLE_LEGACY_MUL=exact;HLE_LEGACY_MUL=data"), Vec::<String>::new());
        assert!(is_engine_test("hle_stream_aside") && !is_engine_test("HLE_OTHER"));
    }

    #[test]
    fn sets_a_picture_line_and_keeps_the_rest() {
        let text = "; head\r\n[picture]\r\n\r\n; Temporal anti-aliasing.\r\ntaa = default\r\nmotion_blur = on ; mine\r\n\r\n[untested]\r\nlighting_quality = high\r\n";
        let once = set_in(text, PICTURE_SECTION, "taa", "0");
        assert!(once.contains("taa = 0\r\n") && once.contains("; Temporal anti-aliasing."));
        assert_eq!(values_in(&once, PICTURE_SECTION).get("motion_blur").map(String::as_str), Some("on"));
        let twice = set_in(&once, PICTURE_SECTION, "motion_blur", "off");
        assert!(twice.contains("motion_blur = off ; mine"));
        // The Lab's section is left as it was.
        assert_eq!(values(&twice).get("lighting_quality").map(String::as_str), Some("high"));
        let added = set_in(&twice, PICTURE_SECTION, "sync_interval", "2");
        assert_eq!(values_in(&added, PICTURE_SECTION).get("sync_interval").map(String::as_str), Some("2"));
        assert!(!values(&added).contains_key("sync_interval"));
        let fresh = set_in("", PICTURE_SECTION, "taa", "1");
        assert_eq!(values_in(&fresh, PICTURE_SECTION).get("taa").map(String::as_str), Some("1"));
        assert!(picture_allowed("taa", "2") && picture_allowed("taa", "default") && !picture_allowed("taa", "3"));
        assert!(!picture_allowed("lighting_quality", "high"));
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
