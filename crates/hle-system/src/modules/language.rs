//! The language the title itself asks for (`GetUserDefaultLocaleName`): the one its own text,
//! menus and subtitles are chosen by. There is no console setting of its own here, so the answer
//! is this PC's own locale, or the one `HLE_GAME_LANGUAGE` names, so the title's text can follow
//! it while the voice stays the one the title ships.
#![allow(non_snake_case)]

use std::sync::OnceLock;

use crate::{HleModule, hle_export};

/// The setting naming the title's language: a short tag (`it`), a full locale name (`it-IT`) or
/// `auto` for this PC's own.
pub const ENV: &str = "HLE_GAME_LANGUAGE";

/// The tag `HLE_GAME_LANGUAGE` names, as a Windows locale name (`it-IT`); `None` when it names
/// nothing (unset, empty, `auto` or `system`).
pub fn chosen() -> Option<&'static str> {
    static CHOSEN: OnceLock<Option<&'static str>> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        let value = std::env::var(ENV).ok()?;
        tag(value.trim()).map(|tag| &*Box::leak(tag.into_boxed_str()))
    })
}

/// A locale name from a setting's short tag (`it`), a full one (`it-IT`, `it_IT`) or `auto`.
fn tag(value: &str) -> Option<String> {
    if value.is_empty() || value.eq_ignore_ascii_case("auto") || value.eq_ignore_ascii_case("system")
    {
        return None;
    }
    let name = value.replace('_', "-");
    let full = match name.to_ascii_lowercase().as_str() {
        "en" => "en-US",
        "de" => "de-DE",
        "fr" => "fr-FR",
        "es" => "es-ES",
        "it" => "it-IT",
        "pl" => "pl-PL",
        "pt" => "pt-BR",
        "ru" => "ru-RU",
        "tr" => "tr-TR",
        "zh" => "zh-CN",
        _ => return Some(name),
    };
    Some(full.to_owned())
}

/// This PC's own locale name (`it-IT`), as Windows writes it.
#[cfg(windows)]
pub fn host_locale() -> String {
    let mut buffer = [0u16; 85];
    // SAFETY: the buffer holds a Windows locale name (LOCALE_NAME_MAX_LENGTH units).
    let len = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    if len <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..len as usize - 1])
}

#[cfg(not(windows))]
pub fn host_locale() -> String {
    String::new()
}

/// The answer the title gets: the chosen tag, else this PC's own locale name.
pub fn answer() -> String {
    chosen()
        .map(str::to_owned)
        .or_else(|| Some(host_locale()).filter(|name| !name.is_empty()))
        .unwrap_or_else(|| "en-US".to_owned())
}

/// Says once, in the log, what the title was answered and by which setting.
pub fn note(tag: &str) {
    static NOTED: OnceLock<()> = OnceLock::new();
    if NOTED.set(()).is_ok() {
        match chosen() {
            Some(chosen) => tracing::info!(
                answered = tag,
                setting = ENV,
                chosen,
                "language: the title's own, as named"
            ),
            None => tracing::info!(answered = tag, "language: the title's own, this PC's"),
        }
    }
}

/// `GetUserDefaultLocaleName`: the language the title's own text and subtitles are chosen by,
/// with Windows' own signature and answer, but `HLE_GAME_LANGUAGE` can name it.
#[allow(clippy::not_unsafe_ptr_arg_deref, reason = "Windows' function the title calls; its buffer is checked")]
pub extern "system" fn GetUserDefaultLocaleName(buffer: *mut u16, size: i32) -> i32 {
    let tag = answer();
    let units: Vec<u16> = tag.encode_utf16().chain(std::iter::once(0)).collect();
    if buffer.is_null() || size < units.len() as i32 {
        return 0;
    }
    // SAFETY: the title passes a buffer of `size` units, checked to hold the name and its NUL.
    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), buffer, units.len()) };
    note(&tag);
    units.len() as i32
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "language",
        dlls: &[
            "kernel32.dll",
            "kernelbase.dll",
            "api-ms-win-core-localization-*",
        ],
        exports: vec![hle_export!(GetUserDefaultLocaleName)],
    }
}

#[cfg(test)]
mod tests {
    use super::tag;

    #[test]
    fn a_short_tag_names_a_full_locale() {
        assert_eq!(tag("it").as_deref(), Some("it-IT"));
        assert_eq!(tag("IT").as_deref(), Some("it-IT"));
        assert_eq!(tag("en").as_deref(), Some("en-US"));
        assert_eq!(tag("pt").as_deref(), Some("pt-BR"));
        assert_eq!(tag("pt-BR").as_deref(), Some("pt-BR"));
        assert_eq!(tag("it_IT").as_deref(), Some("it-IT"));
        assert_eq!(tag("auto"), None);
        assert_eq!(tag("system"), None);
        assert_eq!(tag(""), None);
    }
}
