//! Translations in one file a translation key (`HLE_SHADER_PACK`, on; `0`:
//! a file a translation only, as before): the cache's tens of thousands of
//! small files cost a file opened, read and closed each (and a look by the
//! system's file scanner each) when a run or `hle shaders` reads them.
//!
//! The file is a run of records, `[MAGIC][key: 32][len: u32][check: u32]`
//! then the entry's `len` bytes (the encoding of `super::encode`), with
//! `check` the first four bytes of the entry's BLAKE3. Every process that
//! translates (the title's run, `hle shaders`, the processes of `hle warm`)
//! appends to it, one record at a time under a lock file of its own beside
//! it, so that the end of the file it asks for is where its record goes. A
//! process ended in the middle of a write leaves a record that is not whole:
//! a record is taken only when the file ends after it or another record
//! begins there, the search goes on from the next record's start, and an
//! entry is read only if its check holds. The file of the key in use is
//! mapped once, when the first translation is asked for; records appended
//! since are read from the file.
//!
//! Entries of the files one by one are taken into the pack when they are
//! first asked for. The packs of other keys (another translator, other
//! settings) are removed but the [`KEEP_OTHERS`] used last.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

const MAGIC: &[u8; 4] = b"HSPK";
const HEADER: usize = 44;
/// Packs of other keys kept beside the one in use.
const KEEP_OTHERS: usize = 3;
const PREFIX: &str = "shaders-pack-";

/// Whether translations go to the pack (`HLE_SHADER_PACK`, on).
pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HLE_SHADER_PACK").is_none_or(|v| v != "0"))
}

/// The pack's file mapped as it was when it was opened.
struct View {
    at: windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}

// SAFETY: a read-only view, never written, unmapped only when dropped.
unsafe impl Send for View {}
// SAFETY: as above.
unsafe impl Sync for View {}

impl View {
    fn of(file: &File) -> Option<View> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY};
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if len == 0 {
            return None;
        }
        // SAFETY: a file held open by the pack for as long as the view
        // lives; the view keeps the pages after the mapping is closed.
        let at = unsafe {
            let mapping =
                CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
            if mapping.is_null() {
                return None;
            }
            let at = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, len);
            CloseHandle(mapping);
            at
        };
        (!at.Value.is_null()).then_some(View { at, len })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: `len` readable bytes until dropped.
        unsafe { std::slice::from_raw_parts(self.at.Value.cast(), self.len) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: our view.
        unsafe { windows_sys::Win32::System::Memory::UnmapViewOfFile(self.at) };
    }
}

pub(super) struct Pack {
    path: PathBuf,
    /// Read from at a place (records appended after the view was made).
    reader: File,
    appender: Mutex<File>,
    /// Locked, between processes, by each append.
    lock: File,
    view: Option<View>,
    /// Each key's entry: where it begins and its length.
    index: RwLock<HashMap<[u8; 32], (u64, u32)>>,
}

impl Pack {
    /// The pack of the translation key `build` in `dir`, made if new.
    pub(super) fn open(dir: &Path, build: &[u8; 32]) -> std::io::Result<Pack> {
        std::fs::create_dir_all(dir)?;
        let hex: String = build[..8].iter().map(|b| format!("{b:02x}")).collect();
        let path = dir.join(format!("{PREFIX}{hex}.bin"));
        let appender = OpenOptions::new().create(true).append(true).open(&path)?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
        let reader = File::open(&path)?;
        let view = View::of(&reader);
        let index = match &view {
            Some(view) => scan(view.bytes()),
            None => scan(&std::fs::read(&path)?),
        };
        tracing::info!(
            entries = index.len(),
            bytes = view.as_ref().map_or(0, |v| v.len),
            file = %path.display(),
            "shader translations' pack ready"
        );
        tidy(dir, &path);
        Ok(Pack {
            path,
            reader,
            appender: Mutex::new(appender),
            lock,
            view,
            index: RwLock::new(index),
        })
    }

    /// The key of `container`'s translation under `build`.
    pub(super) fn key(build: &[u8; 32], container: &[u8]) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(build);
        h.update(container);
        *h.finalize().as_bytes()
    }

    /// The entry of `key`, given to `take` if the pack holds it whole.
    pub(super) fn get<T>(&self, key: &[u8; 32], take: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
        let (at, len) = *self.index.read().unwrap_or_else(|e| e.into_inner()).get(key)?;
        let start = usize::try_from(at).ok()?.checked_sub(HEADER)?;
        let end = start.checked_add(HEADER + len as usize)?;
        let read;
        let record = match &self.view {
            Some(view) if end <= view.len => &view.bytes()[start..end],
            _ => {
                let mut bytes = vec![0u8; end - start];
                read_at(&self.reader, start as u64, &mut bytes).ok()?;
                read = bytes;
                &read[..]
            }
        };
        let entry = &record[HEADER..];
        let whole = record[..4] == *MAGIC
            && record[4..36] == *key
            && u32::from_le_bytes(record[36..40].try_into().ok()?) == len
            && record[40..44] == check(entry);
        if !whole {
            tracing::debug!(file = %self.path.display(), at, "a damaged record in the translations' pack");
            return None;
        }
        take(entry)
    }

    /// Appends `entry` as the record of `key`.
    pub(super) fn put(&self, key: [u8; 32], entry: &[u8]) {
        let Ok(len) = u32::try_from(entry.len()) else { return };
        let mut record = Vec::with_capacity(HEADER + entry.len());
        record.extend_from_slice(MAGIC);
        record.extend_from_slice(&key);
        record.extend_from_slice(&len.to_le_bytes());
        record.extend_from_slice(&check(entry));
        record.extend_from_slice(entry);
        let mut appender = self.appender.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = lock_file(&self.lock) {
            tracing::debug!(error = %e, "the translations' pack not locked: the record is not written");
            return;
        }
        let written = appender.metadata().map(|m| m.len()).and_then(|start| {
            appender.write_all(&record)?;
            Ok(start)
        });
        unlock_file(&self.lock);
        drop(appender);
        match written {
            Ok(start) => {
                self.index
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key, (start + HEADER as u64, len));
            }
            Err(e) => tracing::debug!(error = %e, "a record not written to the translations' pack"),
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.index.read().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// Takes `file`'s whole-file lock between processes, waiting for it
/// (`LockFileEx`; `File::lock` is newer than this workspace's MSRV).
fn lock_file(file: &File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LockFileEx};
    // SAFETY: an all-zero OVERLAPPED is valid (offset 0, no event).
    let mut overlapped: windows_sys::Win32::System::IO::OVERLAPPED = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is `file`'s, open while it lives; the
    // OVERLAPPED lives across the call, which waits (no LOCKFILE_FAIL_IMMEDIATELY
    // on a handle opened without FILE_FLAG_OVERLAPPED).
    let ok = unsafe { LockFileEx(file.as_raw_handle(), LOCKFILE_EXCLUSIVE_LOCK, 0, u32::MAX, u32::MAX, &mut overlapped) };
    if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

/// Lets go of [`lock_file`]'s lock.
fn unlock_file(file: &File) {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: the handle is `file`'s, open while it lives; the range is the
    // one [`lock_file`] took.
    let _ = unsafe { windows_sys::Win32::Storage::FileSystem::UnlockFile(file.as_raw_handle(), 0, 0, u32::MAX, u32::MAX) };
}

fn check(entry: &[u8]) -> [u8; 4] {
    let hash = blake3::hash(entry);
    [hash.as_bytes()[0], hash.as_bytes()[1], hash.as_bytes()[2], hash.as_bytes()[3]]
}

fn read_at(file: &File, mut at: u64, mut into: &mut [u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !into.is_empty() {
        let n = file.seek_read(into, at)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        at += n as u64;
        into = &mut into[n..];
    }
    Ok(())
}

/// Each key's entry in `bytes`, a pack's contents (see the module's notes).
fn scan(bytes: &[u8]) -> HashMap<[u8; 32], (u64, u32)> {
    let mut index = HashMap::new();
    let mut at = 0usize;
    while at + HEADER <= bytes.len() {
        if bytes[at..at + 4] == *MAGIC {
            let len = u32::from_le_bytes(bytes[at + 36..at + 40].try_into().unwrap_or_default());
            let end = (at + HEADER).checked_add(len as usize);
            // Whole: the file ends after it, or another record begins there
            // (or the start of one, cut short).
            if let Some(end) = end
                && end <= bytes.len()
                && (bytes.len() - end < MAGIC.len() || bytes[end..end + 4] == *MAGIC)
            {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes[at + 4..at + 36]);
                index.insert(key, ((at + HEADER) as u64, len));
                at = end;
                continue;
            }
        }
        match bytes[at + 1..].windows(MAGIC.len()).position(|w| w == MAGIC) {
            Some(next) => at += 1 + next,
            None => break,
        }
    }
    index
}

/// Removes the packs of other keys but the [`KEEP_OTHERS`] written last
/// (one in use by another process stays: it cannot be removed).
fn tidy(dir: &Path, current: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut others: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p != current
                && p.extension().is_some_and(|x| x == "bin")
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(PREFIX))
        })
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    others.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in others.into_iter().skip(KEEP_OTHERS) {
        if std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(path.with_extension("lock"));
            tracing::info!(file = %path.display(), "a pack of translations of another key removed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_come_back_and_a_cut_one_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let build = [3u8; 32];
        {
            let pack = Pack::open(dir.path(), &build).unwrap();
            pack.put(Pack::key(&build, b"one"), b"the first entry");
            pack.put(Pack::key(&build, b"two"), b"the second entry");
            assert_eq!(pack.get(&Pack::key(&build, b"one"), |e| Some(e.to_vec())), Some(b"the first entry".to_vec()));
            assert_eq!(pack.get(&Pack::key(&build, b"three"), |e| Some(e.to_vec())), None);
        }
        // A process ended in the middle of a record, then another appended.
        let path = dir.path().join(format!("{PREFIX}0303030303030303.bin"));
        let mut cut = MAGIC.to_vec();
        cut.extend_from_slice(&Pack::key(&build, b"cut"));
        cut.extend_from_slice(&1000u32.to_le_bytes());
        cut.extend_from_slice(&[0; 4]);
        cut.extend_from_slice(b"only part of it");
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&cut).unwrap();
        drop(file);
        {
            let pack = Pack::open(dir.path(), &build).unwrap();
            assert_eq!(pack.len(), 2);
            pack.put(Pack::key(&build, b"after"), b"written after the cut one");
        }
        let pack = Pack::open(dir.path(), &build).unwrap();
        assert_eq!(pack.len(), 3, "the records after the cut one are found");
        for (name, entry) in [(&b"one"[..], &b"the first entry"[..]), (b"two", b"the second entry"), (b"after", b"written after the cut one")]
        {
            assert_eq!(pack.get(&Pack::key(&build, name), |e| Some(e.to_vec())).as_deref(), Some(entry));
        }
        assert_eq!(pack.get(&Pack::key(&build, b"cut"), |e| Some(e.to_vec())), None);
    }

    #[test]
    fn a_damaged_entry_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let build = [5u8; 32];
        let key = Pack::key(&build, b"one");
        {
            let pack = Pack::open(dir.path(), &build).unwrap();
            pack.put(key, b"an entry to damage");
        }
        let path = dir.path().join(format!("{PREFIX}0505050505050505.bin"));
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        std::fs::write(&path, &bytes).unwrap();
        let pack = Pack::open(dir.path(), &build).unwrap();
        assert_eq!(pack.len(), 1);
        assert_eq!(pack.get(&key, |e| Some(e.to_vec())), None);
    }

    #[test]
    fn packs_of_other_keys_go_but_the_last_ones() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..6u8 {
            let path = dir.path().join(format!("{PREFIX}{n:016x}.bin"));
            std::fs::write(&path, b"").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let current = dir.path().join(format!("{PREFIX}current.bin"));
        std::fs::write(&current, b"").unwrap();
        tidy(dir.path(), &current);
        let mut left: Vec<String> =
            std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left.len(), 1 + KEEP_OTHERS);
        assert!(left.contains(&format!("{PREFIX}{:016x}.bin", 5)));
        assert!(!left.contains(&format!("{PREFIX}{:016x}.bin", 0)));
    }
}
