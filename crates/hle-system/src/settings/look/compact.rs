//! The settings menu, compact (the default): a solid panel at the right edge of the picture,
//! halfway down, in two levels. First the six sections alone (Smoothness, Image, Shadows,
//! Controls, Screen, Game); A (Enter) opens one and shows only its rows; B (Esc) goes back, and from the
//! sections closes the menu. Under the row picked, a line says what it does and when a change
//! shows ("You see it right away" / "Applies from the next start"); at the foot, the keys of the
//! device in use.
//!
//! The rows are the ones a player needs in the game (study of 2026-12-09, chosen by the user);
//! the rest is the launcher's. Rows that do nothing as the others stand are not listed: the
//! render scale with an upscaler on, the upscaler's mode and sharpening with it off, the frame
//! generator with frame generation off, Reflex on a card not NVIDIA's, Anti-Lag 2 on one not
//! AMD's, the DualSense rows with no PlayStation pad.
//!
//! Switches: `HLE_MENU=look` gives back the full menu in the new look, `HLE_MENU=classic` (or
//! `HLE_UI=classic`) the menu as the file's style has it (the classic panel by default).

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use hle_game::settings::{Page, When};

use super::super::State;
use super::super::menu::{self, BACK, CONFIRM, DOWN, RIGHT, UP};
use super::{Canvas, Font, Item, Line, Rgb, Section, Tab, rows, t, unused};

/// The sections and their rows, as `look`'s layout writes them: an option's key, `+` one of the
/// layer's (`extra::STARTS`), `*` one of the menu's own.
const LAYOUT: &[(&str, &[&str])] = &[
    (
        "compact.tab.smooth",
        &["upscaler", "upscaler_mode", "+fsr_version", "frame_generation", "frame_generator", "frame_rate", "antilag2", "reflex", "sync_interval"],
    ),
    (
        "compact.tab.image",
        &["upscaler_sharpening", "exposure", "gamma", "motion_blur", "motion_blur_scale", "texture_detail", "crowd_density", "traffic_density", "taa", "scaling_mode"],
    ),
    // (Read by the title, their effect on this host not measured: the user tries them live.)
    (
        "compact.tab.shadows",
        &[
            "directional_shadow_quality",
            "shadow_soft_shadows",
            "rt_directional_shadows",
            "directional_screen_space_shadow_quality",
            "rt_local_shadows",
            "shadow_alpha_shadow_quality",
            "shadow_grass_shadows",
        ],
    ),
    (
        "compact.tab.controls",
        &[
            "first_person",
            "+controls",
            "+sensitivity",
            "+invert_y",
            "+wheel_invert",
            "+ds_triggers",
            "+ds_trigger_strength",
            "+ds_lightbar",
            "+ds_haptics",
            "+haptics_gain",
        ],
    ),
    ("compact.tab.screen", &["+panel_shown", "+panel_corner", "+display_mode"]),
    ("compact.tab.game", &["*restart", "*quit"]),
];

/// Rows past this many scroll.
const VISIBLE: usize = 7;

static SWITCH: AtomicU8 = AtomicU8::new(0);

/// Whether the menu is the compact one: not when `HLE_MENU` is `look` or `classic`, or `HLE_UI`
/// is `classic`.
pub(in crate::settings) fn on() -> bool {
    match SWITCH.load(Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let var = |k: &str| std::env::var(k).unwrap_or_default().trim().to_ascii_lowercase();
            let menu = var("HLE_MENU");
            let on = !matches!(menu.as_str(), "look" | "classic" | "full") && var("HLE_UI") != "classic";
            SWITCH.store(if on { 2 } else { 1 }, Relaxed);
            tracing::info!(on, "settings: the compact F10 menu (HLE_MENU=look or classic for the full one)");
            on
        }
    }
}

/// The compact menu's sections, with the rows there are as the others stand.
pub(super) fn tabs(s: &State) -> Vec<Tab> {
    let find = |key: &str| s.opts.iter().position(|o| o.def.key == key);
    LAYOUT
        .iter()
        .map(|&(name, keys)| Tab {
            name,
            sections: vec![Section {
                title: name,
                items: keys
                    .iter()
                    .filter(|&&k| !(k.starts_with("+ds_") || k == "+haptics_gain") || pad_kind() == Pad::PlayStation)
                    .filter_map(|&k| match k {
                        "*restart" => Some(Item::Restart),
                        "*quit" => Some(Item::Quit),
                        _ => match k.strip_prefix('+') {
                            Some(key) => super::super::extra::start(key).map(Item::Start),
                            None => find(k)
                                .filter(|&o| {
                                    matches!(s.opts[o].def.page, Page::Picture | Page::Untested)
                                        && !unused(s, &s.opts[o]) && !idle(s, k)
                                })
                                .map(Item::Opt),
                        },
                    })
                    .collect(),
            }],
        })
        // (A section with no row is not listed: moving in it would have nowhere to go.)
        .filter(|tab| !tab.sections[0].items.is_empty())
        .collect()
}

/// The card's maker, read once (DXGI, a few milliseconds): `AMD`, `NVIDIA`, `Intel` or `other`.
fn maker() -> &'static str {
    static MAKER: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    MAKER.get_or_init(|| hle_gpu::cardscan::first_card().map_or("other", |c| c.vendor_name()))
}

/// The value an option has as it stands (the environment's, else the one chosen), if any.
fn value(s: &State, key: &str) -> Option<f64> {
    s.opts.iter().find(|o| o.def.key == key).and_then(super::value_of)
}

/// Whether the option `key` does nothing on this PC or as the others stand (beyond `unused`).
fn idle(s: &State, key: &str) -> bool {
    match key {
        "reflex" => maker() != "NVIDIA",
        "antilag2" => maker() != "AMD",
        // (No value: the layer's default, which is on.)
        "frame_generator" => value(s, "frame_generation").is_some_and(|v| v == 0.0),
        "upscaler_sharpening" => !super::upscaler_on(s),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pad {
    Xbox,
    PlayStation,
}

/// The kind of pad: the one used last (`gameinput::last_used`), else the one connected. Asking
/// which is connected walks the HID devices, so that answer is kept for 2 s: the menu asks at
/// every press.
fn pad_kind() -> Pad {
    use crate::modules::gameinput::last_used::{self, Device};
    use std::time::{Duration, Instant};
    match last_used::last() {
        Some(Device::PlayStation) => return Pad::PlayStation,
        Some(Device::Xbox) => return Pad::Xbox,
        Some(Device::Keys) | None => {}
    }
    static KNOWN: std::sync::Mutex<Option<(Instant, Pad)>> = std::sync::Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, pad)) = *known
        && at.elapsed() < Duration::from_secs(2)
    {
        return pad;
    }
    let pad = if crate::modules::gameinput::playstation_pad_present() { Pad::PlayStation } else { Pad::Xbox };
    *known = Some((Instant::now(), pad));
    pad
}

/// The compact menu's share of a press, before `look`'s own: true if it took it. On the
/// sections, up and down pick one, A or right opens it and B closes the menu; in a section, B
/// (with no list or question open) goes back to the sections. The rest is `look`'s.
pub(super) fn act(s: &mut State, act: u32) -> bool {
    let n = tabs(s).len();
    let look = &mut s.menu.look;
    if look.level == 0 {
        look.tab = look.tab.min(n - 1);
        if act & UP != 0 {
            look.tab = (look.tab + n - 1) % n;
        } else if act & DOWN != 0 {
            look.tab = (look.tab + 1) % n;
        } else if act & (CONFIRM | RIGHT) != 0 {
            look.level = 1;
        } else if act & BACK != 0 {
            menu::close(s);
        }
        return true;
    }
    if act & BACK != 0 && look.choosing.is_none() && !look.ask_reset {
        look.level = 0;
        s.menu.note = None;
        return true;
    }
    false
}

/// What the compact panel shows, read under the state's lock.
#[derive(Clone)]
struct View {
    chinese: bool,
    /// 0: the sections; 1: a section's rows.
    level: u8,
    title: String,
    sections: Vec<String>,
    section: usize,
    /// Label, value, whether it is dimmed, whether it has values to step through.
    rows: Vec<(String, String, bool, bool)>,
    picked: usize,
    about: String,
    /// Some(true): a change shows at once; Some(false): at the next start.
    now: Option<bool>,
    /// The values of the row picked, while one is chosen from its list, and the one the cursor is on.
    choosing: Option<(Vec<String>, usize)>,
    note: Option<String>,
    pad: bool,
    /// A PlayStation pad: its symbols (✕ ○ □) in place of A B X.
    playstation: bool,
    text: f32,
    words: Words,
}

#[derive(Clone)]
struct Words {
    open: String,
    change: String,
    back: String,
    close: String,
    default: String,
    now: String,
    next: String,
}

/// Whether a change of `item` shows at once (`Some(true)`), at the next start (`Some(false)`),
/// or neither is said.
fn when(s: &State, item: Item) -> Option<bool> {
    match item {
        Item::Opt(o) => Some(matches!(s.opts[o].when(s.live), When::Now | When::Reset)),
        Item::Start(i) => {
            let key = super::super::extra::STARTS[i].key;
            let live = matches!(key, "display_mode" | "ds_trigger_strength" | "ds_lightbar" | "haptics_gain")
                || key.starts_with("panel_")
                || (key == "ds_haptics" && crate::modules::gameinput::dualsense_haptics_live());
            Some(live)
        }
        _ => None,
    }
}

fn view(s: &State) -> View {
    let full = super::view(s);
    let tabs = tabs(s);
    let section = s.menu.look.tab.min(tabs.len() - 1);
    let list = rows(&tabs[section]);
    let mut out_rows = Vec::new();
    let mut picked = 0;
    for (i, line) in full.lines.iter().enumerate() {
        if let Line::Row { label, value, values, dim, .. } = line {
            if i == full.picked {
                picked = out_rows.len();
            }
            out_rows.push((label.clone(), value.clone(), *dim, values.len() > 1));
        }
    }
    let at = s.menu.look.row.get(section).copied().unwrap_or(0).min(list.len().saturating_sub(1));
    let choosing = s.menu.look.choosing.and_then(|k| match full.lines.get(full.picked) {
        Some(Line::Row { values, .. }) => Some((values.clone(), k)),
        _ => None,
    });
    View {
        chinese: full.chinese,
        level: s.menu.look.level,
        title: if s.menu.look.level == 0 { full.title.clone() } else { t(tabs[section].name).to_owned() },
        sections: tabs.iter().map(|x| t(x.name).to_owned()).collect(),
        section,
        rows: out_rows,
        picked,
        about: full.help_text.clone(),
        now: list.get(at).and_then(|&item| when(s, item)),
        choosing,
        note: full.foot_note.clone(),
        pad: full.pad,
        playstation: pad_kind() == Pad::PlayStation,
        text: full.text,
        words: Words {
            open: t("compact.foot.open").to_owned(),
            change: t("compact.foot.change").to_owned(),
            back: t("look.foot.back").to_owned(),
            close: t("compact.foot.close").to_owned(),
            default: t("compact.foot.default").to_owned(),
            now: t("compact.when.now").to_owned(),
            next: t("compact.when.next").to_owned(),
        },
    }
}

/// Shows the compact menu from the next present on; false if it cannot be painted.
pub(super) fn show(s: &State) -> bool {
    if s.opts.is_empty() {
        return false;
    }
    let v = view(s);
    if paint(&v, 1280, 720).is_none() {
        return false;
    }
    hle_gpu::overlay::show_painted_at_right(Arc::new(move |w, h| paint(&v, w, h)));
    true
}

// ---------------------------------------------------------------- painting

// Our colours ("Traccia"): the panel near black, one accent, the states' own.
const CARBONE: Rgb = (0x0F, 0x12, 0x15);
const LASTRA: Rgb = (0x16, 0x1A, 0x1F);
const LASTRA2: Rgb = (0x1B, 0x20, 0x27);
const FILO: Rgb = (0x26, 0x2C, 0x34);
const FILO2: Rgb = (0x32, 0x39, 0x44);
const PICKED: Rgb = (0x23, 0x2A, 0x33);
const GESSO: Rgb = (0xE9, 0xEC, 0xEF);
const CENERE: Rgb = (0x8C, 0x94, 0x9F);
const BRACE: Rgb = (0xFF, 0x7A, 0x2F);
const FLUIDO: Rgb = (0x3D, 0xD6, 0x8C);
const AMBRA: Rgb = (0xF4, 0xB7, 0x40);
const GHIACCIO: Rgb = (0x6C, 0xC4, 0xE8);
const ROSSO: Rgb = (0xF0, 0x54, 0x5C);
const KEY_INK: Rgb = (0x0B, 0x0D, 0x11);

const TITLE_FACE: &str = "Bahnschrift SemiBold";
/// A full face, not a condensed one (the user: "more solid").
const FACE: &str = "Segoe UI";

/// Lengths at 1440 rows of output (the panel scales with the output's height).
const W: f32 = 400.0;
const HEAD: f32 = 52.0;
const SECTION: f32 = 56.0;
const ROW: f32 = 44.0;
const FOOT: f32 = 44.0;
const PAD_X: f32 = 18.0;

/// The panel's lines laid out: what each is and how high.
enum Piece {
    Section(usize),
    Row(usize),
    /// The row picked's explanation: its lines, and the "when" line.
    About(Vec<String>, Option<bool>),
    Value(usize),
    Note(Vec<String>),
}

fn paint(v: &View, out_w: u32, out_h: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    if out_w < 320 || out_h < 240 {
        return None;
    }
    let k = out_h as f32 / 1440.0;
    let s = |x: f32| x * k;
    let fpx = |x: f32| (x * k * v.text).round().max(9.0) as u32;
    let body: Font = (FACE, fpx(16.0), 500);
    let body_bold: Font = (FACE, fpx(16.0), 600);
    let small: Font = (FACE, fpx(14.0), 400);
    let tiny: Font = (FACE, fpx(13.0), 600);
    let section_font: Font = (FACE, fpx(17.0), 600);
    let title_font: Font = (TITLE_FACE, fpx(19.0), 600);
    let width = s(W).round().max(1.0);
    let text_room = width - 2.0 * s(PAD_X);

    // The pieces and the panel's height, measured on a small canvas first.
    let mut pieces: Vec<(Piece, f32)> = Vec::new();
    {
        let mut m = Canvas::new(8, 8, v.chinese)?;
        if let Some((values, _)) = &v.choosing {
            for i in 0..values.len() {
                pieces.push((Piece::Value(i), s(40.0)));
            }
        } else if v.level == 0 {
            for i in 0..v.sections.len() {
                pieces.push((Piece::Section(i), s(SECTION)));
            }
        } else {
            let first = v.picked.saturating_sub(VISIBLE / 2).min(v.rows.len().saturating_sub(VISIBLE));
            for i in first..(first + VISIBLE).min(v.rows.len()) {
                pieces.push((Piece::Row(i), s(ROW)));
                if i == v.picked {
                    let lines = if v.about.is_empty() { Vec::new() } else { m.wrap(&v.about, small, text_room) };
                    let h = lines.len() as f32 * s(20.0) * v.text + if v.now.is_some() { s(20.0) * v.text } else { 0.0 } + s(10.0);
                    if h > s(10.0) {
                        pieces.push((Piece::About(lines, v.now), h));
                    }
                }
            }
        }
        if let Some(note) = &v.note {
            let lines = m.wrap(note, small, text_room);
            let h = lines.len() as f32 * s(20.0) * v.text + s(16.0);
            pieces.push((Piece::Note(lines), h));
        }
    }
    let height = (s(HEAD) + pieces.iter().map(|p| p.1).sum::<f32>() + s(FOOT)).round().max(1.0);
    let (w, h) = (width as u32, height as u32);
    let mut c = Canvas::new(w, h, v.chinese)?;
    let (wf, hf) = (w as f32, h as f32);
    let line = s(1.0).max(1.0);
    c.rect(0.0, 0.0, wf, hf, LASTRA, 1.0, true);

    // The head: our accent along its top, the title.
    c.rect(0.0, 0.0, wf, s(HEAD), LASTRA2, 1.0, true);
    c.rect(0.0, 0.0, wf, s(3.0).max(2.0), BRACE, 1.0, true);
    c.rect(0.0, s(HEAD) - line, wf, s(HEAD), FILO2, 1.0, true);
    let mut x = s(PAD_X);
    if v.level == 1 && v.choosing.is_none() {
        c.chevron(x + s(4.0), s(HEAD) / 2.0 + s(1.5), s(14.0), false, CENERE);
        x += s(18.0);
    }
    let title = c.fitted(&v.title, title_font, wf - x - s(PAD_X));
    c.text(x, s(HEAD) / 2.0 + s(1.5), &title, title_font, GESSO);

    let mut y = s(HEAD);
    for (piece, ph) in &pieces {
        let (top, mid) = (y, y + ph / 2.0);
        match piece {
            Piece::Section(i) => {
                let picked = *i == v.section;
                if picked {
                    c.rect(0.0, top, wf, top + ph, PICKED, 1.0, true);
                    c.rect(0.0, top, s(3.0), top + ph, BRACE, 1.0, true);
                } else if *i > 0 {
                    c.rect(0.0, top, wf, top + line, FILO, 1.0, true);
                }
                c.text(s(PAD_X), mid, &v.sections[*i], section_font, GESSO);
                c.chevron(wf - s(PAD_X) - s(4.0), mid, s(14.0), true, if picked { BRACE } else { CENERE });
            }
            Piece::Row(i) => {
                let (label, value, dim, steps) = &v.rows[*i];
                let picked = *i == v.picked;
                if picked {
                    c.rect(0.0, top, wf, top + ph, PICKED, 1.0, true);
                    c.rect(0.0, top, s(3.0), top + ph, BRACE, 1.0, true);
                } else {
                    c.rect(0.0, top, wf, top + line, FILO, 1.0, true);
                }
                let ink = if *dim { CENERE } else { GESSO };
                let mut right = wf - s(PAD_X);
                if picked && *steps {
                    c.chevron(right - s(4.0), mid, s(12.0), true, BRACE);
                    right -= s(20.0);
                }
                let vw = c.width(value, body_bold).min(text_room * 0.55);
                let shown = c.fitted(value, body_bold, text_room * 0.55);
                c.text_right(right, mid, &shown, body_bold, ink);
                if picked && *steps {
                    c.chevron(right - vw - s(14.0), mid, s(12.0), false, BRACE);
                }
                let room = right - vw - s(PAD_X) - s(30.0);
                let label = c.fitted(label, body, room.max(s(60.0)));
                c.text(s(PAD_X), mid, &label, body, ink);
            }
            Piece::About(lines, now) => {
                c.rect(0.0, top, wf, top + ph, PICKED, 1.0, true);
                c.rect(0.0, top, s(3.0), top + ph, BRACE, 1.0, true);
                let step = s(20.0) * v.text;
                let mut ly = top + step / 2.0;
                for l in lines {
                    c.text(s(PAD_X), ly, l, small, GHIACCIO);
                    ly += step;
                }
                if let Some(now) = now {
                    let (word, ink) = if *now { (&v.words.now, FLUIDO) } else { (&v.words.next, AMBRA) };
                    c.text(s(PAD_X), ly, word, tiny, ink);
                }
            }
            Piece::Value(i) => {
                let (values, at) = v.choosing.as_ref().expect("values while choosing");
                if *i == *at {
                    c.rect(0.0, top, wf, top + ph, PICKED, 1.0, true);
                    c.rect(0.0, top, s(3.0), top + ph, BRACE, 1.0, true);
                } else if *i > 0 {
                    c.rect(0.0, top, wf, top + line, FILO, 1.0, true);
                }
                let text = c.fitted(&values[*i], body, text_room);
                c.text(s(PAD_X), mid, &text, body, if *i == *at { GESSO } else { CENERE });
            }
            Piece::Note(lines) => {
                c.rect(0.0, top, wf, top + line, FILO, 1.0, true);
                let step = s(20.0) * v.text;
                let mut ly = top + s(8.0) + step / 2.0;
                for l in lines {
                    c.text(s(PAD_X), ly, l, small, AMBRA);
                    ly += step;
                }
            }
        }
        y += ph;
    }

    // The foot: the keys of the device in use.
    let top = hf - s(FOOT);
    c.rect(0.0, top, wf, hf, CARBONE, 1.0, true);
    c.rect(0.0, top, wf, top + line, FILO2, 1.0, true);
    let mid = top + s(FOOT) / 2.0;
    let keys: Vec<(&str, &str, Rgb)> = match (v.level, v.choosing.is_some()) {
        (0, _) => vec![("A", v.words.open.as_str(), FLUIDO), ("B", v.words.close.as_str(), ROSSO)],
        (_, true) => vec![("A", v.words.open.as_str(), FLUIDO), ("B", v.words.back.as_str(), ROSSO)],
        _ => vec![
            ("◀▶", v.words.change.as_str(), GESSO),
            ("B", v.words.back.as_str(), ROSSO),
            ("X", v.words.default.as_str(), GHIACCIO),
        ],
    };
    let mut x = s(PAD_X);
    let r = s(11.0) * v.text;
    let key_font: Font = (FACE, fpx(12.0), 700);
    let word_font: Font = (FACE, fpx(13.0), 500);
    for (key, word, colour) in keys {
        let shown = if v.pad && v.playstation {
            match key {
                "A" => "✕".to_owned(),
                "B" => "○".to_owned(),
                "X" => "□".to_owned(),
                _ => key.to_owned(),
            }
        } else if v.pad {
            key.to_owned()
        } else {
            match key {
                "A" => "Enter".to_owned(),
                "B" => "Esc".to_owned(),
                "X" => "Space".to_owned(),
                _ => "← →".to_owned(),
            }
        };
        if v.pad && key != "◀▶" {
            c.disc(x + r, mid, r, colour);
            let kw = c.width(&shown, key_font);
            c.text(x + r - kw / 2.0, mid, &shown, key_font, KEY_INK);
            x += 2.0 * r + s(6.0);
        } else {
            let kw = c.width(&shown, key_font) + s(12.0);
            c.outline(x, mid - r, x + kw, mid + r, line, CENERE, 1.0);
            c.text(x + s(6.0), mid, &shown, key_font, GESSO);
            x += kw + s(6.0);
        }
        c.text(x, mid, word, word_font, CENERE);
        x += c.width(word, word_font) + s(18.0);
    }
    Some((w, h, c.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_has_its_words() {
        for (name, _) in LAYOUT {
            assert_ne!(t(name), *name, "{name} has no English text");
        }
        for key in ["compact.foot.open", "compact.foot.change", "compact.foot.close", "compact.foot.default", "compact.when.now", "compact.when.next"] {
            assert_ne!(t(key), key);
        }
    }

    fn sample(level: u8, choosing: bool) -> View {
        View {
            chinese: false,
            level,
            title: "Impostazioni".into(),
            sections: LAYOUT.iter().map(|(n, _)| t(n).to_owned()).collect(),
            section: 1,
            rows: (0..9).map(|i| (format!("Row {i}"), format!("Value {i}"), i == 3, true)).collect(),
            picked: 5,
            about: "Makes the whole picture lighter or darker, a long line that has to wrap at least once.".into(),
            now: Some(true),
            choosing: choosing.then(|| (vec!["Off".into(), "Low".into(), "High".into()], 1)),
            note: Some("Restart the game to apply the changes marked".into()),
            pad: level == 0,
            playstation: false,
            text: 1.0,
            words: Words {
                open: "Open".into(),
                change: "Change".into(),
                back: "Back".into(),
                close: "Close".into(),
                default: "Recommended".into(),
                now: "You see it right away".into(),
                next: "Applies from the next start".into(),
            },
        }
    }

    #[test]
    fn paints_a_panel_not_the_whole_output() {
        for (level, choosing) in [(0, false), (1, false), (1, true)] {
            let (w, h, px) = paint(&sample(level, choosing), 2560, 1440).expect("painted");
            assert_eq!(w, 400);
            assert!(h > 200 && h < 900, "height {h}");
            assert_eq!(px.len(), (w * h) as usize);
            assert!(px.iter().all(|p| p[3] == 255), "the panel is solid");
        }
        let (w, _, _) = paint(&sample(1, false), 1920, 1080).expect("painted");
        assert_eq!(w, 300);
    }
}
