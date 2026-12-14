//! The layer's settings for the title (`hle_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F10, [`input`]).
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`hle_game::settings::When::Reset`).

mod extra;
mod file;
mod look;
mod menu;
mod share;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

use hle_game::hooks::{FrameInterval, SettingsManager};
use hle_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Setting, Target, When, size, size_of};

pub use menu::{
    BACK, CONFIRM, DOWN, FIRST_PERSON, LEFT, NEXT_PAGE, PREV_PAGE, RESET, RESET_ALL, RIGHT, TOGGLE, UP, from_pad,
    input_with_state, is_open,
};
#[cfg(test)]
pub(crate) use menu::{SWALLOW_MAX, Swallow};

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
type Pick = Option<usize>;

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        match self.def.when {
            _ if matches!(self.def.target, Target::HudPlacement | Target::HudScale)
                && hle_gpu::hud_layout::virtual_hud() =>
            {
                if hle_gpu::hud_layout::live() {
                    When::Reset
                } else {
                    When::Start("the experimental HUD frame reset is unavailable")
                }
            }
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !hle_gpu::dlss::live() => {
                When::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// Whether choice `i` is one this run does not have, so the F10 menu does not show it: an
    /// upscaler found missing at the start (DittoSR with no folder, DLSS on a card without it),
    /// as the upscaler or as the frame generator ([`hidden_choice`]).
    fn hidden(&self, i: usize) -> bool {
        self.def.choices.get(i).is_some_and(|c| hidden_choice(self.def.target, c.value, hle_gpu::dlss::unavailable))
    }

    /// Display text for the F10 overlay menu (localised, unlike [`Self::text`]).
    fn display_text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => display_choice(self.def.target, self.def.choices[i].text),
            None if let Some(ours) = self.def.target.layer_default() => {
                let default_word = hle_core::i18n::text("menu.value.default");
                let ours_label = match self.def.target {
                    Target::Upscaler | Target::FrameGenerator => {
                        hle_core::i18n::text("menu.default.dlss_or_fsr").to_owned()
                    }
                    _ => display_choice(self.def.target, ours),
                };
                format!("{default_word} ({ours_label})")
            }
            None => {
                let title_word = hle_core::i18n::text("menu.value.title");
                match self.title {
                    Some(v) => format!("{title_word} ({})", self.number(v)),
                    None => title_word.to_owned(),
                }
            }
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Whether the choice of `value` for `target` needs an upscaler `missing` says this run lacks
/// (`hle_gpu::dlss::unavailable`): the upscaler's DLSS, FSR or DittoSR, or the frame generator's
/// dlss, fsr or ditto, each of which goes by its upscaler's runtime (MVFG by none). Asked for,
/// one left the title's own upscaler after a frame reset for nothing, or no frame generation
/// (2026-12-10, run 7: DittoSR with no folder and DLSS on an AMD card, 1.5 s each), so the F10
/// menu does not show it and a saved value of it goes back to the default ([`drop_hidden`]).
fn hidden_choice(target: Target, value: f64, missing: impl Fn(u32) -> bool) -> bool {
    use hle_gpu::dlss::{DITTO, DLSS, FSR};
    let upscaler = match (target, value as u32) {
        (Target::Upscaler, v @ (DLSS | FSR | DITTO)) => v,
        (Target::FrameGenerator, 1) => DLSS,
        (Target::FrameGenerator, 2) => FSR,
        (Target::FrameGenerator, 4) => DITTO,
        _ => return false,
    };
    missing(upscaler)
}

/// After the start looked for the upscalers (`hle run`'s `dlss`): an upscaler or frame generator
/// the settings file or a variable asks for and this run lacks ([`hidden_choice`]) goes back to
/// the default, with a warning; the file keeps its value for a run that has it.
pub fn drop_hidden() {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return;
    };
    for o in &mut s.opts {
        let fixed = o.env.as_ref().filter(|e| hidden_choice(o.def.target, e.1, hle_gpu::dlss::unavailable));
        let wanted = o.wanted.filter(|&i| o.hidden(i));
        let asked = match (fixed, wanted) {
            (Some(e), _) => format!("{}={}", o.def.env.unwrap_or_default(), e.0),
            (None, Some(i)) => format!("{} = {}", o.def.key, o.def.choices[i].text),
            (None, None) => continue,
        };
        tracing::warn!(
            "settings: {asked} asks for what this run does not have (its upscaler is not there, see the dlss lines), so {} is the default; the file keeps its value",
            o.def.key
        );
        o.env = None;
        o.wanted = None;
        o.running = None;
        o.queued = None;
        ours(o.def.target, None);
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);
/// The title's settings manager update's condition was hooked: a change
/// made while the title runs takes effect at once, and [`asking`] runs
/// every frame (the LOD scale's hold rides on it).
static LIVE: AtomicBool = AtomicBool::new(false);
/// The world LOD scale the `lod_scale` option asked for, as f32 bits (`0` =
/// nothing asked): the title's LOD start-up stores 1.0 over it and a
/// subsystem init 0.0, and its per-frame consumer divides by it, so
/// [`lod_scale_once`] puts the asked value back.
static LOD_WANT: AtomicU32 = AtomicU32::new(0);
/// Where the title keeps that scale in the image (the table's global; `0`
/// until `apps/hle` `hooks.rs` `lod_scale` installed it).
static LOD_SCALE_AT: AtomicUsize = AtomicUsize::new(0);
/// Where the title keeps its frame interval and the frames that carry it
/// (the table's; unset until `apps/hle` `hooks.rs` `settings` installed it).
static FRAME_INTERVAL: std::sync::OnceLock<IntervalPlaces> = std::sync::OnceLock::new();
/// Corrections said so far, to the log's sixteen lines a run.
static LOD_SAID: AtomicU8 = AtomicU8::new(0);
/// Whether the F10 settings menu overlay is currently open (lock-free read).
static MENU_OPEN: AtomicBool = AtomicBool::new(false);

pub(super) fn menu_open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed)
}

pub(super) fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, Ordering::Relaxed);
}

#[cfg(test)]
pub(crate) fn set_menu_open_for_test(open: bool) {
    set_menu_open(open);
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn output_size_alias(text: &str) -> &str {
    let t = text.trim();
    if t.eq_ignore_ascii_case("4k") || t.eq_ignore_ascii_case("2160p") {
        "3840x2160"
    } else if t.eq_ignore_ascii_case("1440p") {
        "2560x1440"
    } else if t.eq_ignore_ascii_case("1080p") {
        "1920x1080"
    } else if t.eq_ignore_ascii_case("936p") {
        "1664x936"
    } else if t.eq_ignore_ascii_case("720p") {
        "1280x720"
    } else {
        t
    }
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    let lookup = if matches!(s.target, Target::OutputSize { .. }) {
        output_size_alias(value)
    } else {
        value
    };
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(lookup))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// `HLE_ENV_LOCKS=1`: every variable fixes its option for the whole run (the
/// menu cannot change it). Unset or anything else: see [`env_start`].
fn env_locks() -> bool {
    std::env::var("HLE_ENV_LOCKS").is_ok_and(|v| v.trim() == "1")
}

/// The choice an environment value `e` of `def` starts at when the variable
/// does not fix the option: not with `locks`, not for an option the title
/// takes only at its start (the output size among them: its window and back
/// buffers are made once), and not for a value that is none of the option's
/// choices (the menu could not show it).
fn env_start(def: &Setting, e: &(String, f64), locks: bool) -> Option<usize> {
    if locks || matches!(def.when, When::Start(_)) || matches!(def.target, Target::OutputSize { .. }) {
        return None;
    }
    def.choices.iter().position(|c| (c.value - e.1).abs() < 1e-4)
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = if matches!(s.target, Target::OutputSize { .. }) {
        ["HLE_NATIVE_OUTPUT", "HLE_NATIVE_SIZE", var]
            .into_iter()
            .find_map(|name| std::env::var(name).ok())?
    } else {
        std::env::var(var).ok()?
    };
    let value = match s.target {
        // One of the option's own values, by its text (as `settings.ini`
        // takes it), or a part of the output's size.
        Target::UpscalerScale => {
            let t = text.trim();
            s.choices
                .iter()
                .find(|c| c.text.eq_ignore_ascii_case(t))
                .map(|c| c.value)
                .or_else(|| t.parse::<f64>().ok().filter(|v| (0.33..=1.0).contains(v)))
        }
        // A whole number, or one of the option's own values by its text
        // (`unlimited` for the frame-rate cap).
        Target::Field { .. } => {
            let t = text.trim();
            s.choices
                .iter()
                .find(|c| c.text.eq_ignore_ascii_case(t))
                .map(|c| c.value)
                .or_else(|| t.parse::<u32>().ok().filter(|r| (1..=1000).contains(r)).map(f64::from))
        }
        // One of the option's own values, by its text, or its number; off
        // (`off` or `0`) also leaves the title's upscaler unhooked
        // (`hle_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            "4" if s.target == Target::FrameGenerator => Some(4.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        Target::Exposure => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (-2.0..=2.0).contains(v)),
        },
        // One of the option's own values, by its text.
        Target::HudPlacement | Target::HudScale | Target::Reflex => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // Also the switch's old numbers, which the documented variable
        // takes: 0 off, 1 on.
        Target::AntiLag2 | Target::SkipEmptyLists => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three, 5 four, 6 five.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            "5" => Some(4.0),
            "6" => Some(5.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`) or shorthand (`1440p`).
        Target::OutputSize { .. } => {
            let key = output_size_alias(&text);
            s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(key)).map(|c| c.value)
        }
        // The levels down, 0 to 2 (0 or 1 for a switch), or one of the
        // option's own values.
        Target::TextureDetail | Target::FirstPerson => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" if s.target == Target::TextureDetail => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the option's own values, with or without the percent sign.
        Target::CrowdDensity | Target::TrafficDensity => {
            let t = text.trim().trim_end_matches('%');
            s.choices.iter().find(|c| c.text.trim_end_matches('%') == t).map(|c| c.value)
        }
        Target::NvapiCvv => match text.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" => Some(0.0),
            "1" | "on" | "true" | "yes" => Some(1.0),
            _ => None,
        },
        Target::Language => {
            let trimmed = text.trim();
            if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("system") {
                Some(-1.0)
            } else {
                hle_core::i18n::language_tag(trimmed)
                    .and_then(|tag| s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(tag)))
                    .map(|c| c.value)
            }
        }
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        // Blank (cmd keeps the space of `set HLE_UPSCALER= && ...`): unset,
        // as the start options' variables take it (`extra::env_chooses`).
        None if text.trim().is_empty() => None,
        None => {
            tracing::warn!(
                "settings: {var}={text} is not a value this option takes ({}), not used",
                env_values(s)
            );
            None
        }
    }
}

/// What [`env`] takes for `s`, for its warning: `settings.ini`'s warning
/// lists the file's values, and a variable takes some the file does not
/// (numbers, ranges, shorthands).
fn env_values(s: &Setting) -> String {
    let names = || {
        s.choices
            .iter()
            .map(|c| c.text)
            .collect::<Vec<_>>()
            .join(", ")
    };
    match s.target {
        Target::UpscalerScale => format!("{}, or a number from 0.33 to 1", names()),
        Target::Field { .. } => format!("a whole number from 1 to 1000, or {}", names()),
        Target::Upscaler => format!("{}, or 0 to 3", names()),
        Target::FrameGenerator => format!("{}, or 1 to 4", names()),
        Target::Sharpening => "off, or a number from 0 to 1".to_owned(),
        Target::Exposure => "off, or a number from -2 to 2".to_owned(),
        Target::HudPlacement | Target::HudScale | Target::Reflex | Target::CrowdDensity | Target::TrafficDensity => names(),
        Target::AntiLag2 | Target::SkipEmptyLists => format!("{}, or 0 or 1", names()),
        Target::FrameGeneration => format!("{}, or 0 to 6", names()),
        Target::OutputSize { .. } => {
            format!("{}, 4k, 2160p, 1440p, 1080p, 936p, 720p", names())
        }
        Target::TextureDetail => format!("{}, or 0 to 2", names()),
        Target::FirstPerson => format!("{}, or 0 or 1", names()),
        Target::NvapiCvv => "on, off, 1, 0, true, false, yes, no".to_owned(),
        Target::Language => format!("auto, system, {}", names()),
    }
}

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use hle_gpu::reflex::{self, Mode};
    match target {
        Target::Reflex => reflex::set(match value {
            Some(0.0) => Mode::Off,
            Some(2.0) => Mode::Boost,
            _ => Mode::On,
        }),
        Target::AntiLag2 => hle_gpu::antilag::set(value == Some(1.0)),
        Target::SkipEmptyLists => hle_gpu::emptylists::set(value.map(|v| v == 1.0)),
        Target::FrameGeneration => {
            hle_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => hle_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => hle_gpu::dlss::ask_scale(value.unwrap_or(0.5)),
        Target::Sharpening => hle_gpu::sharpen::ask(value.unwrap_or(0.0)),
        Target::Exposure => hle_gpu::planes::ask_exposure(value.unwrap_or(0.0)),
        Target::HudPlacement => hle_gpu::hud_layout::ask_placement(value.unwrap_or(0.0)),
        Target::HudScale => hle_gpu::hud_layout::ask_scale(value.unwrap_or(1.0)),
        Target::FrameGenerator => hle_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::TextureDetail => hle_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::NvapiCvv => hle_gpu::nvapi::ask(value.is_some_and(|v| v >= 0.5)),
        Target::FirstPerson => crate::firstperson::set(value == Some(1.0)),
        Target::CrowdDensity => crate::population::ask_crowd(value),
        Target::TrafficDensity => crate::population::ask_traffic(value),
        Target::Language => {
            const LANG_TAGS: [&str; 11] =
                ["en", "de", "fr", "pl", "tr", "zh-CN", "zh-TW", "es", "pt-BR", "ru", "it"];
            let tag = match value {
                Some(v) if v >= 0.0 => LANG_TAGS.get(v as usize).copied(),
                _ => None,
            };
            hle_core::i18n::set_language(tag);
        }
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

fn display_choice(target: Target, text: &str) -> String {
    if target == Target::Language {
        return hle_core::i18n::language_name(text).unwrap_or(text).to_owned();
    }
    let key = match text {
        "off" => Some("menu.choice.off"),
        "on" => Some("menu.choice.on"),
        "low" => Some("menu.choice.low"),
        "medium" => Some("menu.choice.medium"),
        "high" => Some("menu.choice.high"),
        "ultra" => Some("menu.choice.ultra"),
        "native" => Some("menu.choice.native"),
        "ultra quality" => Some("menu.choice.ultra_quality"),
        "quality" => Some("menu.choice.quality"),
        "balanced" => Some("menu.choice.balanced"),
        "performance" => Some("menu.choice.performance"),
        "ultra performance" => Some("menu.choice.ultra_performance"),
        "boost" => Some("menu.choice.boost"),
        "full" => Some("menu.choice.full"),
        "1 level down" => Some("menu.choice.1_level_down"),
        "2 levels down" => Some("menu.choice.2_levels_down"),
        "auto" => Some("menu.choice.auto"),
        "unlimited" => Some("menu.choice.unlimited"),
        _ => None,
    };
    key.map_or_else(|| text.to_owned(), |k| hle_core::i18n::text(k).to_owned())
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn ours_status(target: Target) -> String {
    match target {
        Target::Reflex => hle_gpu::reflex::status(),
        Target::AntiLag2 => hle_gpu::antilag::status(),
        Target::SkipEmptyLists => hle_gpu::emptylists::status(),
        Target::FrameGeneration => hle_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => hle_gpu::dlss::status(),
        Target::Sharpening => hle_gpu::sharpen::status(),
        Target::Exposure => hle_gpu::planes::exposure_status(),
        Target::HudPlacement | Target::HudScale => String::new(),
        Target::FrameGenerator => hle_gpu::dlssfg::status(),
        Target::TextureDetail => hle_gpu::cardmem::texture_drop_status(),
        Target::NvapiCvv => hle_gpu::nvapi::status(),
        Target::CrowdDensity => crate::population::crowd_status(),
        Target::TrafficDensity => crate::population::traffic_status(),
        Target::Language | Target::FirstPerson | Target::Field { .. } | Target::OutputSize { .. } => String::new(),
    }
}

pub use extra::{set_by_menu, shader_heap_is};

/// The menu's own file beside the settings file (`menu::menu_file`).
fn menu_path(settings: &Path) -> PathBuf {
    settings.with_file_name("menu_style.ini")
}

/// A settings file's text, decoded as `controls.ini` is
/// (`mouse::decode_controls`): UTF-16 by its byte order mark, else UTF-8
/// with any byte that is not (a code page's accented letter in a comment)
/// replaced, and without a leading byte order mark. Read as strict UTF-8,
/// such a file was refused whole: none of its values was used, and the
/// menu's next change wrote it anew from what it had, nothing.
fn read_text(path: &Path) -> std::io::Result<String> {
    let text = crate::modules::gameinput::mouse::decode_controls(&std::fs::read(path)?);
    Ok(match text.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

/// The menu's own file as key and value.
fn menu_values(settings: &Path) -> std::collections::BTreeMap<String, String> {
    let text = read_text(&menu_path(settings)).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_owned(), v.trim().to_owned()))
        })
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect()
}

/// A value of the menu's own file beside `settings`.
pub fn menu_value(settings: &Path, key: &str) -> Option<String> {
    menu_values(settings).remove(key)
}

/// The settings file's keys that are the layer's own and no option of the
/// menu: `hle run` reads them before the title starts ([`layer_value`]).
pub const LAYER_KEYS: &[&str] = &["pipeline_cache_dir", "keep_graphics_pipelines"];

/// The value of one of the layer's own keys ([`LAYER_KEYS`]) in the
/// settings file at `settings`, as written (its last line); none without
/// the file or the key.
pub fn layer_value(settings: &Path, key: &str) -> Option<String> {
    let text = read_text(settings).ok()?;
    // A value with a replaced byte (a folder named in a code page) names
    // no folder that is there: as if the key were not written.
    let value = layer_value_in(&text, key)?;
    if value.contains('\u{FFFD}') {
        tracing::warn!(
            "settings: {} `{key}` has a byte that is not text in UTF-8 or UTF-16, so it is not used",
            settings.display()
        );
        return None;
    }
    Some(value)
}

fn layer_value_in(text: &str, key: &str) -> Option<String> {
    let file = file::File::parse(text);
    let mut value = None;
    for e in file.entries() {
        if e.key == key {
            value = Some(e.value.to_owned());
        }
    }
    value
}

#[cfg(test)]
mod frame_interval_tests {
    use super::{
        BLOCK_SIZE, IntervalPlaces, SETTINGS, frame_interval_ahead, put, restamp_begun,
        title_interval_us,
    };

    #[test]
    fn the_interval_is_the_titles_own_for_every_cap() {
        // As the title's apply makes it: 1000000 / cap in f32, cut.
        assert_eq!(title_interval_us(30), 33_333);
        assert_eq!(title_interval_us(40), 25_000);
        assert_eq!(title_interval_us(60), 16_666);
        // No cap and caps above 1000 are 1000 frames a second.
        assert_eq!(title_interval_us(0), 1_000);
        assert_eq!(title_interval_us(5_000), 1_000);
    }

    #[test]
    fn the_global_and_the_frames_in_flight_hold_the_blocks_cap_before_the_apply() {
        let target = SETTINGS
            .iter()
            .find(|d| d.key == "frame_rate")
            .unwrap()
            .target;
        let mut block = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = block.as_mut_ptr().cast::<u8>();
        // A ring of 4 records of 8 u32, the interval third in each; frame 6
        // begun (record 2), frame 5 in flight (record 1), 7 next.
        let mut global = 33_333u32;
        let mut ring = [[33_333u32; 8]; 4];
        let mut ids = [6u64, 5u64, 7u64];
        let at = IntervalPlaces {
            global: &raw mut global as usize,
            ring: ring.as_mut_ptr() as usize,
            ring_len: 4,
            record_size: 32,
            interval_in_record: 8,
            ids: [&raw mut ids[0] as usize, &raw mut ids[1] as usize],
            next_id: &raw mut ids[2] as usize,
        };
        // SAFETY: a block of BLOCK_SIZE bytes, and memory laid out as `at`.
        unsafe {
            put(block, target, 60.0);
            frame_interval_ahead(block, target, &at);
        }
        assert_eq!(global, 16_666);
        assert_eq!(ring[2][2], 16_666);
        assert_eq!(ring[1][2], 16_666);
        // Other records and fields are left as they were.
        assert_eq!(ring[0][2], 33_333);
        assert_eq!(ring[3][2], 33_333);
        assert_eq!(ring[2][1], 33_333);
        // Frame 7 bumped the next id but has not published itself as
        // begun (the title's begin does that last), and frame 4 is still in
        // flight: 4 to 7 all take the new cap, records 0 to 3.
        // SAFETY: as above.
        unsafe {
            (at.ids[1] as *mut u64).write(4);
            (at.next_id as *mut u64).write(8);
            put(block, target, 40.0);
            frame_interval_ahead(block, target, &at);
        }
        assert_eq!(global, 25_000);
        assert!(ring.iter().all(|r| r[2] == 25_000));
        // Never more than the ring holds: frame 1 in flight with 9 next
        // stamps only 5 to 8 (all four records, each once).
        // SAFETY: as above.
        unsafe {
            (at.ids[1] as *mut u64).write(1);
            (at.next_id as *mut u64).write(9);
            put(block, target, 60.0);
            frame_interval_ahead(block, target, &at);
        }
        assert!(ring.iter().all(|r| r[2] == 16_666));
        // No frames yet (all ones, next 0): only the global; the records stay.
        // SAFETY: as above.
        unsafe {
            for id in at.ids {
                (id as *mut u64).write(u64::MAX);
            }
            (at.next_id as *mut u64).write(0);
            put(block, target, 30.0);
            frame_interval_ahead(block, target, &at);
        }
        assert_eq!(global, 33_333);
        assert_eq!(ring[2][2], 16_666);
    }

    /// The interleaving the apply's scan alone cannot see: the title's begin
    /// of frame 3 reads the old global and is paused before it bumps the next
    /// id; the apply writes the new global and scans (the next id is still 3,
    /// so frame 3 is not among the records); the begin resumes, bumps the id
    /// and stamps the old interval. Its detour then reads the new global and
    /// puts the record right. Also the begin paused after the bump: the scan
    /// stamps the record, the begin overwrites it, its detour restores it.
    #[test]
    fn a_begin_paused_across_the_apply_is_put_right_by_its_own_detour() {
        let target = SETTINGS
            .iter()
            .find(|d| d.key == "frame_rate")
            .unwrap()
            .target;
        let mut block = vec![0u128; BLOCK_SIZE.div_ceil(16)];
        let block = block.as_mut_ptr().cast::<u8>();
        let mut global = 33_333u32;
        let mut ring = [[33_333u32; 8]; 4];
        let mut ids = [2u64, 2u64, 3u64];
        let at = IntervalPlaces {
            global: &raw mut global as usize,
            ring: ring.as_mut_ptr() as usize,
            ring_len: 4,
            record_size: 32,
            interval_in_record: 8,
            ids: [&raw mut ids[0] as usize, &raw mut ids[1] as usize],
            next_id: &raw mut ids[2] as usize,
        };
        let record3 = at.record_interval(3).unwrap() as *mut u32;
        // SAFETY: a block of BLOCK_SIZE bytes, and memory laid out as `at`;
        // the writes below are the title's begin's.
        unsafe {
            // Paused before the bump: the begin holds the old global.
            let cached = (at.global as *const u32).read();
            put(block, target, 60.0);
            frame_interval_ahead(block, target, &at);
            assert_eq!(ring[2][2], 16_666, "the scan stamps frame 2");
            (at.next_id as *mut u64).write(4);
            record3.write(cached);
            assert_eq!(record3.read(), 33_333, "the begin stamped the old interval");
            restamp_begun(&at, 3);
            assert_eq!(record3.read(), 16_666, "its detour put it right");

            // Paused after the bump (frame 4, next id 5 already): the scan
            // stamps it, the begin overwrites it, its detour restores it.
            let record4 = at.record_interval(4).unwrap() as *mut u32;
            let cached = (at.global as *const u32).read();
            (at.next_id as *mut u64).write(5);
            put(block, target, 40.0);
            frame_interval_ahead(block, target, &at);
            assert_eq!(record4.read(), 25_000, "the scan stamps frame 4");
            record4.write(cached);
            restamp_begun(&at, 4);
            assert_eq!(record4.read(), 25_000, "its detour put it right");

            // No frame begun (all ones): nothing written.
            restamp_begun(&at, u64::MAX);
        }
    }
}

#[cfg(test)]
mod hidden_tests {
    use super::{SETTINGS, hidden_choice};
    use hle_gpu::dlss::{DITTO, DLSS};

    /// The texts of `key`'s choices the F10 menu shows where `missing` says what this run lacks.
    fn shown(key: &str, missing: &[u32]) -> Vec<&'static str> {
        let def = SETTINGS.iter().find(|s| s.key == key).expect(key);
        def.choices.iter().filter(|c| !hidden_choice(def.target, c.value, |u| missing.contains(&u))).map(|c| c.text).collect()
    }

    /// 2026-12-10, run 7 (AMD card, no DittoSR folder): DLSS and DittoSR are not shown, as the
    /// upscaler nor as the frame generator; with everything there, every choice is.
    #[test]
    fn the_choices_this_run_lacks_are_not_shown() {
        let upscaler = SETTINGS.iter().find(|s| s.key == "upscaler").expect("upscaler");
        let all: Vec<&str> = upscaler.choices.iter().map(|c| c.text).collect();
        assert_eq!(shown("upscaler", &[]), all);
        let run7 = shown("upscaler", &[DLSS, DITTO]);
        assert!(run7.iter().all(|t| !t.eq_ignore_ascii_case("dlss") && !t.eq_ignore_ascii_case("dittosr")), "{run7:?}");
        assert!(run7.iter().any(|t| t.eq_ignore_ascii_case("fsr")), "{run7:?}");
        assert!(run7.iter().any(|t| t.eq_ignore_ascii_case("off")), "{run7:?}");
        assert_eq!(shown("frame_generator", &[]), ["dlss", "fsr", "mvfg", "ditto"]);
        assert_eq!(shown("frame_generator", &[DLSS, DITTO]), ["fsr", "mvfg"]);
        // No other option hides anything.
        for def in SETTINGS.iter().filter(|s| !matches!(s.key, "upscaler" | "frame_generator")) {
            assert!(def.choices.iter().all(|c| !hidden_choice(def.target, c.value, |_| true)), "{}", def.key);
        }
    }
}

#[cfg(test)]
mod layer_tests {
    use super::{LAYER_KEYS, SETTINGS, file, layer_value, layer_value_in, menu_value};

    #[test]
    fn a_layer_key_is_read_as_written_whatever_its_section() {
        let text = "[picture]\nresolution = default\n\n[layer]\npipeline_cache_dir = D:\\hle cache\\pipelines ; mine\n";
        assert_eq!(layer_value_in(text, "pipeline_cache_dir").as_deref(), Some(r"D:\hle cache\pipelines"));
    }

    #[test]
    fn the_last_line_of_a_layer_key_counts_and_a_missing_key_is_none() {
        let text = "pipeline_cache_dir = D:\\a\npipeline_cache_dir = default\n";
        assert_eq!(layer_value_in(text, "pipeline_cache_dir").as_deref(), Some("default"));
        assert_eq!(layer_value_in("[picture]\n", "pipeline_cache_dir"), None);
    }

    /// A settings file saved as UTF-16 (PowerShell 5's `>` and `Out-File`,
    /// Notepad's "Unicode") or with one code-page byte (an accented comment
    /// saved as ANSI) is read, as `controls.ini` is; a value with a byte
    /// that is not UTF-8 is taken as not written.
    #[test]
    fn a_settings_file_that_is_not_utf8_is_read() {
        let dir = std::env::temp_dir().join(format!("hle-settings-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let settings = dir.join("settings.ini");
        let utf16 = |text: &str| {
            let mut bytes = vec![0xFF, 0xFE];
            bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            bytes
        };

        let text = "keep_graphics_pipelines = 0\r\npipeline_cache_dir = D:\\cache\r\n";
        std::fs::write(&settings, utf16(text)).unwrap();
        let from_utf16 = (
            layer_value(&settings, "keep_graphics_pipelines"),
            layer_value(&settings, "pipeline_cache_dir"),
        );

        std::fs::write(&settings, b"; r\xE9glages\npipeline_cache_dir = D:\\cache\n").unwrap();
        let beside_a_code_page_comment = layer_value(&settings, "pipeline_cache_dir");

        std::fs::write(&settings, b"pipeline_cache_dir = D:\\cach\xE9\n").unwrap();
        let a_code_page_path = layer_value(&settings, "pipeline_cache_dir");

        std::fs::write(dir.join("menu_style.ini"), utf16("console = series-s\n")).unwrap();
        let menu = menu_value(&settings, "console");

        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(from_utf16, (Some("0".to_owned()), Some(r"D:\cache".to_owned())));
        assert_eq!(beside_a_code_page_comment.as_deref(), Some(r"D:\cache"));
        assert_eq!(a_code_page_path, None);
        assert_eq!(menu.as_deref(), Some("series-s"));
    }

    #[test]
    fn layer_keys_are_no_menu_options_and_the_default_file_has_each() {
        let text = file::default_text();
        for key in LAYER_KEYS {
            assert!(SETTINGS.iter().all(|s| s.key != *key), "{key} is also an option");
            assert_eq!(layer_value_in(&text, key).as_deref(), Some("default"), "{key}");
        }
    }
}

/// The console chosen in the settings menu for the next start: true for
/// Series S, false for Series X, none if not chosen.
pub fn chosen_console(settings: &Path) -> Option<bool> {
    match menu_value(settings, "console")?.as_str() {
        "series-s" => Some(true),
        "series-x" => Some(false),
        _ => None,
    }
}

static CONSOLE_FROM_COMMAND_LINE: AtomicBool = AtomicBool::new(false);

/// Whether the command line chose the console (the menu's choice is then
/// not used).
pub fn console_from_command_line(given: bool) {
    CONSOLE_FROM_COMMAND_LINE.store(given, Ordering::Relaxed);
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
/// Returns the explicitly requested output resolution `(width, height)` from
/// `HLE_RESOLUTION` or `settings.ini`, or `None` when left at default.
pub fn requested_resolution() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    for o in &s.opts {
        if matches!(o.def.target, Target::OutputSize { .. }) {
            let val = o
                .env
                .as_ref()
                .map(|(_, v)| *v)
                .or_else(|| o.running.map(|i| o.def.choices[i].value));
            if let Some(v) = val {
                return Some(size_of(v));
            }
        }
    }
    None
}

pub fn load(path: PathBuf) {
    let text = match read_text(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    // Read lossily: a menu change saves the file as UTF-8, and such a byte
    // stays U+FFFD from then on, so say where it is while it can be fixed.
    for (i, line) in text.lines().enumerate() {
        if line.contains('\u{FFFD}') {
            tracing::warn!(
                "settings: {} line {}: a byte that is not text in UTF-8 or UTF-16, read as U+FFFD (a change in the menu saves it that way)",
                path.display(),
                i + 1
            );
        }
    }
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        // Read by `hle run` before the title starts.
        if LAYER_KEYS.contains(&e.key) {
            continue;
        }
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    // A variable on an option the title takes while it runs gives only its
    // starting value: the F10 menu may change it (and saves that change as
    // any other). `HLE_ENV_LOCKS=1` keeps every variable fixed, as before.
    let locks = env_locks();
    let mut seeded = Vec::new();
    for o in &mut opts {
        if let Some(e) = &o.env
            && let Some(i) = env_start(o.def, e, locks)
        {
            seeded.push(format!("{}={} ({})", o.def.key, e.0, o.def.env.unwrap_or_default()));
            o.wanted = Some(i);
            o.env = None;
        }
    }
    if !seeded.is_empty() {
        println!(
            "settings       starting values from the environment, the menu can change them: {} (HLE_ENV_LOCKS=1 fixes them)",
            seeded.join(", ")
        );
    }
    for o in &mut opts {
        o.running = o.wanted;
        if o.def.target != Target::Language || o.written().is_some() {
            ours(o.def.target, o.written());
        }
    }
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.len(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        if let Some(value) = o.written() {
            let (width, height) = size_of(value);
            hle_gpu::set_present_size(width, height);
        }
        let given = match (&o.env, o.running) {
            (Some((_, v)), _) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            (None, Some(i)) => format!("{} from {}", o.def.choices[i].text, path.display()),
            (None, None) => "the title's own, its saved setting".to_owned(),
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
    });
    hle_gpu::on_alt_enter(alt_enter_switched);
    #[cfg(windows)]
    {
        hle_gpu::on_presenter_message(Some(
            crate::modules::gameinput::mouse::handle_window_message,
        ));
    }
}

/// Alt+Enter switched the window, on the window's thread (`hle_gpu::on_alt_enter`).
fn alt_enter_switched(borderless: bool) {
    if let Some(s) = state().as_mut() {
        extra::alt_enter_switched(s, borderless);
    }
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    LIVE.store(live, Ordering::Relaxed);
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        hle_gpu::on_report(count::report);
    }
}

/// Whether the title's update's condition is hooked: a change made while
/// the title runs takes effect at once, and [`asking`] (with the LOD
/// scale's hold in it) runs every frame.
pub fn live() -> bool {
    LIVE.load(Ordering::Relaxed)
}

/// Where the title keeps its frame interval and the frames that carry it, in
/// the image mapped at `base` (`hle_game::hooks::FrameInterval`).
pub fn frame_interval_at(base: usize, f: &FrameInterval) {
    let _ = FRAME_INTERVAL.set(IntervalPlaces {
        global: base + f.global,
        ring: base + f.ring,
        ring_len: f.ring_len,
        record_size: f.record_size,
        interval_in_record: f.interval_in_record,
        ids: [base + f.begun_id, base + f.shown_id],
        next_id: base + f.next_id,
    });
}

/// [`FrameInterval`]'s places as addresses in the running image.
#[derive(Debug, Clone, Copy)]
struct IntervalPlaces {
    global: usize,
    ring: usize,
    ring_len: usize,
    record_size: usize,
    interval_in_record: usize,
    ids: [usize; 2],
    next_id: usize,
}

impl IntervalPlaces {
    /// Where the interval stamped into frame `id`'s record is; `None` for no
    /// frame (all ones) or an empty ring.
    fn record_interval(&self, id: u64) -> Option<usize> {
        if id == u64::MAX || self.ring_len == 0 {
            return None;
        }
        let slot = (id % self.ring_len as u64) as usize;
        Some(self.ring + slot * self.record_size + self.interval_in_record)
    }

    /// Stamps `want` into the record of every frame begun before `next` (the
    /// title's next frame id) that can still be in flight: from the oldest of
    /// the frame begun last and the frame in flight, up to `next - 1`, which
    /// may be a frame whose begin has not published its id yet, and never
    /// more than the ring holds. Whether every one held `want` already.
    ///
    /// # Safety
    /// `self` must be the places of the running title (or of memory laid out
    /// as them).
    unsafe fn stamp_in_flight(&self, next: u64, want: u32) -> bool {
        if next == 0 || next == u64::MAX {
            return true;
        }
        let newest = next - 1;
        // SAFETY: the title's frame ids (u64), by contract.
        let oldest = self
            .ids
            .iter()
            .map(|&at| unsafe { (at as *const u64).read_volatile() })
            .filter(|&id| id <= newest)
            .fold(newest, u64::min)
            .max(next.saturating_sub(self.ring_len as u64));
        let mut held = true;
        for id in oldest..=newest {
            let Some(p) = self.record_interval(id) else { continue };
            let p = p as *mut u32;
            // SAFETY: an aligned u32 in the title's ring, by contract.
            unsafe {
                if p.read_volatile() != want {
                    p.write_volatile(want);
                    held = false;
                }
            }
        }
        held
    }
}

/// The frame interval in microseconds the title's settings apply makes of a
/// frame-rate cap: the cap at most 1000 and 0 read as 1000, 1000000 divided
/// by it in f32 and cut to a whole number, as its code does.
fn title_interval_us(cap: u32) -> u32 {
    let cap = if cap == 0 { 1000 } else { cap.min(1000) };
    (1_000_000.0f32 / cap as f32) as u32
}

/// Before the title applies `block`: the interval made from the block's
/// frame-rate cap put in the title's global and in the records of the frames
/// that can be in flight. At the apply the present side asks the device once
/// for the interval of the frame in flight, whose record was stamped with the
/// global when it began, before the apply; so without this a cap changed
/// while the title runs reached the device only with the next change (#3556).
///
/// The apply of a change made in F10 runs on another thread than the title's
/// frame begin (+0x1df4dc0), which takes no lock: it reads the global, bumps
/// the next frame id, stamps the record, and only then publishes the id as
/// begun. A begin can read the old global before the write here and stamp
/// it after any scan, so the two sides meet in a store-then-load handshake:
/// this writes the global, fences, then reads the next id and stamps every
/// record before it; the begin's detour ([`frame_begun`]) lets the title's
/// begin finish, fences, then reads the global and stamps the frame it just
/// began. With a full fence on both sides at least one of them sees the
/// other's store: either this sees the begin's next id (and stamps its
/// record), or the begin's detour sees the new global (and stamps it
/// itself). The present side reads the record only after the title's apply
/// raises its flag, which is after this returns.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes, and
/// `at` the places of the running title (or of memory laid out as them).
unsafe fn frame_interval_ahead(block: *const u8, cap_target: Target, at: &IntervalPlaces) {
    // SAFETY: the caller's block.
    let Some(cap) = (unsafe { get(block, cap_target) }) else {
        return;
    };
    let want = title_interval_us(cap as u32);
    // SAFETY: the title's u32 global and next frame id (u64); the records
    // are in the title's ring. By the caller's contract.
    unsafe {
        let global = at.global as *mut u32;
        if global.read_volatile() != want {
            global.write_volatile(want);
        }
        // The handshake's fence: the global's store before the next id's load.
        std::sync::atomic::fence(Ordering::SeqCst);
        let next = (at.next_id as *const u64).read_volatile();
        at.stamp_in_flight(next, want);
    }
}

/// After the title's frame begin returned `id` (all ones when it began
/// none), on its own thread: the frame's record restamped with the global
/// as it is now, the other half of [`frame_interval_ahead`]'s handshake. The
/// begin read the global before it bumped the next id; if an apply wrote a
/// new one in between, after its own scan, the record holds the old interval
/// and is put right here. Nothing is written while they agree.
pub fn frame_begun(id: u64) {
    if let Some(at) = FRAME_INTERVAL.get() {
        // SAFETY: the running title's places, set from its image.
        unsafe { restamp_begun(at, id) };
    }
}

/// [`frame_begun`] for the places `at`.
///
/// # Safety
/// `at` must be the places of the running title (or of memory laid out as
/// them).
unsafe fn restamp_begun(at: &IntervalPlaces, id: u64) {
    let Some(record) = at.record_interval(id) else { return };
    // The handshake's fence: the begin's stores before the global's load.
    std::sync::atomic::fence(Ordering::SeqCst);
    // SAFETY: the title's u32 global and an aligned u32 in its ring.
    unsafe {
        let now = (at.global as *const u32).read_volatile();
        let record = record as *mut u32;
        if record.read_volatile() != now {
            record.write_volatile(now);
        }
    }
}

/// Where the title keeps its world LOD scale, in the image
/// (`hle_game::hooks::LodScale`).
pub fn lod_scale_at(at: usize) {
    LOD_SCALE_AT.store(at, Ordering::Relaxed);
}

/// The value the `lod_scale` option asks this run for, `None` for the
/// title's own: as much of it as the hold needs (`0` = nothing asked).
fn lod_want(want: Option<f64>) {
    LOD_WANT.store(want.map_or(0, |v| (v as f32).to_bits()), Ordering::Relaxed);
}

/// One look at the title's world LOD scale and its correction: the value
/// found before the write, when it wrote. Nothing is touched while nothing
/// is asked for, and an equal value is not written again.
fn lod_hold(want: u32, at: usize) -> Option<u32> {
    if want == 0 || at == 0 {
        return None;
    }
    // SAFETY: the global the table names, in the image at `at` (the caller
    // stored the table's RVA plus the base, before the title ran): a f32,
    // read and written here as the u32 the title's own store makes it.
    let was = unsafe { (at as *const u32).read_volatile() };
    if was == want {
        return None;
    }
    // SAFETY: as above; the same width and alignment the title stores it
    // with.
    unsafe { (at as *mut u32).write_volatile(want) };
    Some(was)
}

/// Whether a correction may be said: sixteen lines a run, then silence.
fn lod_say(said: &AtomicU8) -> bool {
    let n = said.load(Ordering::Relaxed);
    if n >= 16 {
        return false;
    }
    said.store(n + 1, Ordering::Relaxed);
    true
}

/// One hold of the title's world LOD scale: what the `lod_scale` option
/// asked for is put back whenever the title has replaced it (its LOD
/// start-up stores 1.0 at +0x1df504d, a subsystem init 0.0 at +0x5c7c855,
/// and the per-frame consumer divides by it, so 0.0 is worse than 1.0).
///
/// Called at the entry of the settings manager update's condition, which
/// the title asks every frame in the world, so the correction lands before
/// the next frame; from a thread's loop when that condition is not watched
/// (no hook of it in this build).
pub fn lod_scale_once() {
    let want = LOD_WANT.load(Ordering::Relaxed);
    let Some(was) = lod_hold(want, LOD_SCALE_AT.load(Ordering::Relaxed)) else {
        return;
    };
    if lod_say(&LOD_SAID) {
        tracing::info!(
            "settings: object detail distance put back to {} (the title's LOD start-up stored {})",
            f32::from_bits(want),
            f32::from_bits(was)
        );
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use hle_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::AntiLag2
            | Target::SkipEmptyLists
            | Target::Upscaler
            | Target::Sharpening
            | Target::HudPlacement
            | Target::HudScale
            | Target::Exposure
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::NvapiCvv
            | Target::FirstPerson
            | Target::CrowdDensity
            | Target::TrafficDensity
            | Target::Language => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
                // When rendering below 4K (e.g. 2560x1440 or 1920x1080 on Series X), enable
                // the title's legacy 4K UI layout flag (+0x638) and size (+0x63C/+0x640) so
                // HUD/menus scale properly and match the patched UI memory pool (Issues #7, #14).
                if (w, h) != (3840, 2160) {
                    write(block, 0x638, Kind::Bool, 1.0);
                    let active = if hle_gpu::hud_layout::virtual_hud() {
                        hle_gpu::hud_layout::active_virtual_size()
                    } else {
                        None
                    };
                    let legacy = legacy_ui_size(active);
                    write(block, 0x63C, Kind::U32, f64::from(legacy.0));
                    write(block, 0x640, Kind::U32, f64::from(legacy.1));
                }
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::AntiLag2
            | Target::SkipEmptyLists
            | Target::Upscaler
            | Target::Sharpening
            | Target::HudPlacement
            | Target::HudScale
            | Target::Exposure
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::NvapiCvv
            | Target::FirstPerson
            | Target::CrowdDensity
            | Target::TrafficDensity
            | Target::Language => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let mut ours = Vec::new();
    for o in &mut s.opts {
        if o.def.key == "lod_scale" {
            lod_want(o.written());
        }
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        let effective = o.written();
        if o.def.key == "frame_rate" {
            // The cap the block takes: the frame clock follows it (120 and
            // 240 need a faster clock than the 60 Hz the title asks for).
            hle_gpu::frame::setting_rate(effective.unwrap_or(was) as u32);
        }
        match effective {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("HLE_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (HLE_FRAME_RATE)"
                    );
                }
            }
        }
    }
    let cap = s.opts.iter().find(|o| o.def.key == "frame_rate");
    if let (Some(o), Some(at)) = (cap, FRAME_INTERVAL.get()) {
        // SAFETY: the caller's block; the table's places in the running title.
        unsafe { frame_interval_ahead(block, o.def.target, at) };
    }
    if first {
        write_title_values(s);
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

/// The title's own values, read at its first apply, written beside `settings.ini` as
/// `title-values-<console>.ini` (`key = value`, one a line): the launcher shows each option's
/// default as the value it comes to (the Lab's and the picture rows' "Game's own"). They depend
/// on the console the title runs as, hence one file each. Written once a run; a failure is said
/// and changes nothing else.
fn write_title_values(s: &State) {
    let console = if crate::console::current() == crate::console::Console::SeriesS { "series-s" } else { "series-x" };
    let mut text = format!("# The title's own values as {console}, written by the engine at its first settings apply.
");
    for o in &s.opts {
        if let Some(v) = o.title {
            text.push_str(&format!("{} = {}
", o.def.key, o.number(v)));
        }
    }
    let Some(dir) = s.path.parent() else { return };
    if let Err(e) = std::fs::write(dir.join(format!("title-values-{console}.ini")), text) {
        println!("settings       title-values-{console}.ini not written ({e})");
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`hle_game::settings::When::Reset`).
///
/// The frame's ask is also where the world LOD scale is held
/// ([`lod_scale_once`]): before any return, so a frame that hands nothing
/// over still corrects the scale the title's LOD start-up or its
/// subsystem init has replaced.
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    lod_scale_once();
    #[cfg(feature = "diagnostics")]
    count::asked();
    if !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = pick.map(|i| o.def.choices[i].value).or(o.title)
        {
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// Resolves the legacy UI surface size (`+0x63C/+0x640`) for sub-4K outputs.
/// Only uses a virtual HUD layout when `ultrawide_output` actually installed one;
/// standard sub-4K Series X/S outputs (`2560x1440`, `1920x1080`, `1664x936`, `1280x720`)
/// use `(3840, 2160)` to match the patched UI memory pool.
fn legacy_ui_size(active_virtual: Option<(u32, u32)>) -> (u32, u32) {
    active_virtual.unwrap_or((3840, 2160))
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    use hle_game::settings::{BLOCK_SIZE, SETTINGS, Setting, Target, size_of};

    use super::{
        Opt, Pick, State, applying, env, env_values, file, get, legacy_ui_size, lod_hold, lod_say,
        menu, parse, put, state,
    };

    #[test]
    fn output_size_parses_exact_and_shorthand_presets() {
        let res = SETTINGS
            .iter()
            .find(|s| matches!(s.target, Target::OutputSize { .. }))
            .expect("resolution setting exists");
        let parsed_dims = |raw: &str| {
            parse(res, raw)
                .flatten()
                .map(|idx| size_of(res.choices[idx].value))
        };
        assert_eq!(parsed_dims("2560x1440"), Some((2560, 1440)));
        assert_eq!(parsed_dims("1440p"), Some((2560, 1440)));
        assert_eq!(parsed_dims("1080P"), Some((1920, 1080)));
        assert_eq!(parsed_dims("936p"), Some((1664, 936)));
        assert_eq!(parsed_dims("720p"), Some((1280, 720)));
        assert_eq!(parsed_dims("4k"), Some((3840, 2160)));
        assert_eq!(parsed_dims("2160p"), Some((3840, 2160)));
        assert_eq!(parse(res, "default"), Some(None));
        assert_eq!(parse(res, "800x600"), None);
    }

    /// A launcher's variable is the starting value of an option the title
    /// takes while it runs, unless `HLE_ENV_LOCKS=1`; the output size, an
    /// option taken at the start and a value outside the choices stay fixed.
    #[test]
    fn env_values_start_an_option_unless_locked_taken_at_start_or_unlisted() {
        let def = |key: &str| SETTINGS.iter().find(|s| s.key == key).expect(key);
        let at = |key: &str, text: &str| {
            let d = def(key);
            let i = d.choices.iter().position(|c| c.text.eq_ignore_ascii_case(text)).expect(text);
            (i, (text.to_owned(), d.choices[i].value))
        };
        for (key, text) in [("upscaler", "fsr"), ("frame_generation", "2x"), ("frame_rate", "unlimited"), ("antilag2", "on")] {
            let (i, e) = at(key, text);
            assert_eq!(super::env_start(def(key), &e, false), Some(i), "{key}");
            assert_eq!(super::env_start(def(key), &e, true), None, "{key} locked");
        }
        let scale = def("upscaler_mode");
        let quality = scale.choices.iter().find(|c| c.text.eq_ignore_ascii_case("quality")).expect("quality");
        assert!(super::env_start(scale, &("quality".to_owned(), quality.value), false).is_some());
        // Not one of the choices: 144 frames a second, a scale of 0.75.
        assert_eq!(super::env_start(def("frame_rate"), &("144".to_owned(), 144.0), false), None);
        assert_eq!(super::env_start(scale, &("0.75".to_owned(), 0.75), false), None);
        // Taken at the start: the output size and the host upload buffers.
        let (_, e) = at("resolution", "3440x1440");
        assert_eq!(super::env_start(def("resolution"), &e, false), None);
        let cvv = def("nvapi_cvv");
        assert_eq!(super::env_start(cvv, &("1".to_owned(), cvv.choices[0].value), false), None);
    }

    #[test]
    fn legacy_ui_size_only_uses_active_virtual_hud() {
        assert_eq!(legacy_ui_size(None), (3840, 2160));
        assert_eq!(legacy_ui_size(Some((5160, 2160))), (5160, 2160));
    }

    /// The hold writes only when the title's value differs from what was
    /// asked for: a correction says its line once, an equal value and a run
    /// with nothing asked for are silent, and the log stops at sixteen.
    #[test]
    fn the_lod_hold_corrects_only_a_differing_value_and_says_it_sixteen_times() {
        let mut cell = 1.0f32.to_bits();
        let at = std::ptr::addr_of_mut!(cell) as usize;
        let read = || unsafe { (at as *const u32).read_volatile() };
        // The title's LOD start-up stored 1.0: the asked 2.0 goes back, once.
        assert_eq!(lod_hold(2.0f32.to_bits(), at), Some(1.0f32.to_bits()));
        assert_eq!(f32::from_bits(read()), 2.0);
        // Already the asked value: nothing written, nothing said.
        assert_eq!(lod_hold(2.0f32.to_bits(), at), None);
        // Nothing asked for: the title's own value stays as it is.
        assert_eq!(lod_hold(0, at), None);
        assert_eq!(f32::from_bits(read()), 2.0);
        // No global installed yet: nothing.
        assert_eq!(lod_hold(2.0f32.to_bits(), 0), None);
        let said = std::sync::atomic::AtomicU8::new(0);
        for i in 0..16 {
            assert!(lod_say(&said), "line {i}");
        }
        assert_eq!(said.load(Ordering::Relaxed), 16);
        assert!(!lod_say(&said), "sixteen lines a run");
        assert_eq!(said.load(Ordering::Relaxed), 16);
    }

    /// The title's first [`applying`] of a block holding its own `taa`:
    /// with `taa` at default the block keeps the title's value (nothing of
    /// ours goes in); an explicit 0, 1 or 2 is written over it. Either way
    /// the title's value is read first. The only test of this module that
    /// sets [`super::STATE`].
    #[test]
    fn taa_at_default_leaves_the_titles_value_untouched() {
        let taa = SETTINGS
            .iter()
            .find(|s| s.key == "taa")
            .expect("setting exists");
        let values: Vec<f64> = taa.choices.iter().map(|c| c.value).collect();
        assert_eq!(values, [0.0, 1.0, 2.0]);
        // Non-zero title value (`1` or `2` depending on profile).
        const TITLE: f64 = 2.0;
        // With `taa` at `pick`: the block's `taa` after the apply, and the
        // title's value as read.
        let apply = |pick: Pick| {
            *state() = Some(State {
                path: PathBuf::new(),
                file: file::File::parse(""),
                opts: vec![Opt {
                    def: taa,
                    wanted: pick,
                    running: pick,
                    queued: None,
                    title: None,
                    env: None,
                }],
                menu: menu::Menu::default(),
                manager: None,
                live: false,
                applied: false,
            });
            let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
            let block = copy.as_mut_ptr().cast::<u8>();
            // SAFETY: our copy, BLOCK_SIZE bytes, on this thread only.
            let after = unsafe {
                put(block, taa.target, TITLE);
                applying(block);
                get(block, taa.target)
            };
            let title = state().take().and_then(|s| s.opts[0].title);
            (after, title)
        };
        assert_eq!(apply(None), (Some(TITLE), Some(TITLE)));
        for (i, c) in taa.choices.iter().enumerate() {
            assert_eq!(apply(Some(i)), (Some(c.value), Some(TITLE)), "taa {}", c.text);
        }
    }

    #[test]
    fn antilag2_takes_its_two_values_by_text_or_number() {
        let s = SETTINGS.iter().find(|s| s.key == "antilag2").expect("the anti-lag option");
        assert_eq!(parse(s, "off"), Some(Some(0)));
        assert_eq!(parse(s, "on"), Some(Some(1)));
        assert_eq!(parse(s, "0"), Some(Some(0)));
        assert_eq!(parse(s, "1"), Some(Some(1)));
        assert_eq!(parse(s, "boost"), None);
    }

    /// `upscaler_mode` read from a variable of its own, so no other test
    /// or the user's environment can race it.
    fn scale_from_env(value: &str) -> Option<(String, f64)> {
        const VAR: &str = "HLE_TEST_663_UPSCALER_SCALE";
        let def = SETTINGS
            .iter()
            .find(|s| s.target == Target::UpscalerScale)
            .unwrap();
        let s = Setting {
            env: Some(VAR),
            ..*def
        };
        // SAFETY: only this test reads or writes this variable.
        unsafe { std::env::set_var(VAR, value) };
        let got = env(&s);
        // SAFETY: as above.
        unsafe { std::env::remove_var(VAR) };
        got
    }

    #[test]
    fn upscaler_scale_env_takes_the_choice_names() {
        assert_eq!(
            scale_from_env("quality"),
            Some(("quality".to_owned(), 2.0 / 3.0))
        );
        assert_eq!(
            scale_from_env(" Ultra Performance "),
            Some(("Ultra Performance".to_owned(), 1.0 / 3.0))
        );
        assert_eq!(scale_from_env("NATIVE"), Some(("NATIVE".to_owned(), 1.0)));
        // A number still works, in range only.
        assert_eq!(scale_from_env("0.75"), Some(("0.75".to_owned(), 0.75)));
        assert_eq!(scale_from_env("0.2"), None);
        assert_eq!(scale_from_env("junk"), None);
    }

    /// `s` read from a variable of its own (`HLE_TEST_ENV_<key>`), so no
    /// other test or the user's environment can race it.
    fn own_env(def: &Setting, value: &str) -> Option<(String, f64)> {
        let var: &'static str =
            Box::leak(format!("HLE_TEST_ENV_{}", def.key.to_ascii_uppercase()).into_boxed_str());
        let s = Setting {
            env: Some(var),
            ..*def
        };
        // SAFETY: only this test reads or writes this variable.
        unsafe { std::env::set_var(var, value) };
        let got = env(&s);
        // SAFETY: as above.
        unsafe { std::env::remove_var(var) };
        got
    }

    /// Every value a variable's warning lists by name is one the variable
    /// takes, and a blank variable counts as unset.
    #[test]
    fn env_warning_lists_values_the_variable_takes() {
        // `resolution` also reads HLE_NATIVE_OUTPUT/HLE_NATIVE_SIZE first.
        for def in SETTINGS
            .iter()
            .filter(|s| s.env.is_some() && !matches!(s.target, Target::OutputSize { .. }))
        {
            let listed = env_values(def);
            for c in def.choices {
                assert!(
                    own_env(def, c.text).is_some(),
                    "{}: {} not taken",
                    def.key,
                    c.text
                );
                let named = !matches!(
                    def.target,
                    Target::Field { .. } | Target::Sharpening | Target::Exposure
                );
                if named {
                    assert!(
                        listed.split(", ").any(|v| v == c.text),
                        "{}: {} not listed in `{listed}`",
                        def.key,
                        c.text
                    );
                }
            }
            assert_eq!(own_env(def, " "), None, "{}", def.key);
        }
        let by_key = |k: &str| SETTINGS.iter().find(|s| s.key == k).unwrap();
        assert_eq!(
            env_values(by_key("upscaler_mode")),
            "native, ultra quality, quality, balanced, performance, ultra performance, or a number from 0.33 to 1"
        );
        assert_eq!(
            env_values(by_key("upscaler")),
            "off, dlss, fsr, dittosr, or 0 to 3"
        );
        assert_eq!(own_env(by_key("upscaler_mode"), "perf"), None);
        assert_eq!(own_env(by_key("upscaler"), "dlss3"), None);
        // The numbers the lists name are taken too.
        assert_eq!(
            own_env(by_key("upscaler"), "3"),
            Some(("3".to_owned(), 3.0))
        );
        assert_eq!(
            own_env(by_key("frame_generator"), "4"),
            Some(("4".to_owned(), 4.0))
        );
        assert_eq!(
            own_env(by_key("frame_generation"), "6"),
            Some(("6".to_owned(), 5.0))
        );
        assert_eq!(
            own_env(by_key("texture_detail"), "2"),
            Some(("2".to_owned(), 2.0))
        );
        assert_eq!(
            own_env(by_key("crowd_density"), "50"),
            Some(("50".to_owned(), 0.5))
        );
        assert_eq!(
            own_env(by_key("traffic_density"), "100%"),
            Some(("100%".to_owned(), 1.0))
        );
        assert_eq!(own_env(by_key("traffic_density"), "150%"), None);
        assert_eq!(
            own_env(by_key("language"), "auto"),
            Some(("auto".to_owned(), -1.0))
        );
    }
}
