//! Clipboard history persistence: the whole history survives sign-out and reboot. Stored under
//! %LOCALAPPDATA%\WinRust\clipboard-pins.bin, encrypted with Windows DPAPI for this user because a copied text can be a
//! password. The file keeps the old name so existing pinned texts load and migrate transparently.

use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

const MAGIC: &[u8; 4] = b"WCH2";
const MAX_ENTRIES: usize = 4096; // defensive cap for damaged/foreign files

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WinRust\clipboard-pins.bin"))
}

fn put_u32(out: &mut Vec<u8>, v: usize) -> Option<()> {
    out.extend(u32::try_from(v).ok()?.to_le_bytes());
    Some(())
}

fn put_str(out: &mut Vec<u8>, s: &str) -> Option<()> {
    put_u32(out, s.len())?;
    out.extend(s.as_bytes());
    Some(())
}

fn take_u8(b: &mut &[u8]) -> Option<u8> {
    let (&v, rest) = b.split_first()?;
    *b = rest;
    Some(v)
}

fn take_u32(b: &mut &[u8]) -> Option<u32> {
    let (v, rest) = b.split_first_chunk::<4>()?;
    *b = rest;
    Some(u32::from_le_bytes(*v))
}

fn take_u64(b: &mut &[u8]) -> Option<u64> {
    let (v, rest) = b.split_first_chunk::<8>()?;
    *b = rest;
    Some(u64::from_le_bytes(*v))
}

fn take_i32(b: &mut &[u8]) -> Option<i32> {
    take_u32(b).map(|v| v as i32)
}

fn take_bytes(b: &mut &[u8], n: usize) -> Option<Vec<u8>> {
    let (head, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(head.to_vec())
}

fn take_str(b: &mut &[u8]) -> Option<String> {
    let n = take_u32(b)? as usize;
    let bytes = take_bytes(b, n)?;
    String::from_utf8(bytes).ok()
}

/// Serializes the whole history (texts, images, files, pins, categories and order) into one versioned blob.
pub(super) fn pack(v: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    let count = v.len().min(u32::MAX as usize);
    let _ = put_u32(&mut out, count);
    for e in v.iter().take(count) {
        let mut flags = 0u8;
        if e.pinned { flags |= 1; }
        if e.protected { flags |= 2; }
        out.push(flags);
        out.extend(e.order.to_le_bytes());
        let _ = put_str(&mut out, &e.category);
        match &e.content {
            Content::Text(s) => {
                out.push(0);
                let _ = put_str(&mut out, s);
            }
            Content::Image { dib, thumb, w, h } => {
                out.push(1);
                out.extend(w.to_le_bytes());
                out.extend(h.to_le_bytes());
                let _ = put_u32(&mut out, thumb.len());
                out.extend(thumb);
                let (bytes, len, step) = dib.parts();
                out.extend((len as u64).to_le_bytes());
                let _ = put_u32(&mut out, step);
                let _ = put_u32(&mut out, bytes.len());
                out.extend(bytes);
            }
            Content::Files(files) => {
                out.push(2);
                let _ = put_u32(&mut out, files.len());
                for f in files { let _ = put_str(&mut out, f); }
            }
        }
    }
    out
}

/// Legacy format: a sequence of length-prefixed UTF-8 texts, all pinned. Kept so old pins load after an update.
fn unpack_legacy_pins(mut b: &[u8]) -> Option<Vec<Entry>> {
    let mut texts = Vec::new();
    while !b.is_empty() {
        let (len, rest) = b.split_first_chunk::<4>()?;
        let (text, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        texts.push(std::str::from_utf8(text).ok()?.to_string());
        b = rest;
    }
    let n = texts.len() as u64;
    Some((0..).zip(texts).map(|(i, s)| Entry { content: Content::Text(s), pinned: true, protected: false, order: n - i, category: String::new() }).collect())
}

fn unpack_v2(mut b: &[u8]) -> Option<Vec<Entry>> {
    let count = take_u32(&mut b)? as usize;
    if count > MAX_ENTRIES { return None; }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let flags = take_u8(&mut b)?;
        let order = take_u64(&mut b)?;
        let category = take_str(&mut b)?;
        let content = match take_u8(&mut b)? {
            0 => Content::Text(take_str(&mut b)?),
            1 => {
                let w = take_i32(&mut b)?;
                let h = take_i32(&mut b)?;
                let thumb_len = take_u32(&mut b)? as usize;
                let thumb = take_bytes(&mut b, thumb_len)?;
                let len = take_u64(&mut b)? as usize;
                let step = take_u32(&mut b)? as usize;
                let bytes_len = take_u32(&mut b)? as usize;
                let bytes = take_bytes(&mut b, bytes_len)?;
                let dib = Packed::from_parts(bytes, len, step)?;
                Content::Image { dib, thumb, w, h }
            }
            2 => {
                let n = take_u32(&mut b)? as usize;
                if n > files::MAX_FILES { return None; }
                let mut list = Vec::with_capacity(n);
                for _ in 0..n { list.push(take_str(&mut b)?); }
                Content::Files(list)
            }
            _ => return None,
        };
        out.push(Entry { content, pinned: flags & 1 != 0, protected: flags & 2 != 0, order, category });
    }
    if !b.is_empty() { return None; }
    Some(out)
}

/// Decodes either the current full-history format or the old pinned-texts-only file.
fn unpack(b: &[u8]) -> Option<Vec<Entry>> {
    if let Some(rest) = b.strip_prefix(MAGIC) {
        unpack_v2(rest)
    } else {
        unpack_legacy_pins(b)
    }
}

/// Encrypts or decrypts for the current user, without ever showing a window.
fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into().ok()?, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

pub(super) fn read() -> Vec<Entry> {
    let mut v = file().and_then(|f| read_from(&f)).unwrap_or_default();
    store::trim(&mut v);
    v
}

fn read_from(f: &Path) -> Option<Vec<Entry>> {
    unpack(&crypt(&std::fs::read(f).ok()?, false)?)
}

fn write_bytes(f: &Path, bytes: &[u8]) {
    if bytes.is_empty() {
        let _ = winrust_common::user_fs::remove_file(f);
    } else if let Some(b) = crypt(bytes, true) {
        let _ = winrust_common::user_fs::write_atomic(f, &b);
    }
}

struct Writer {
    pending: Mutex<Option<Vec<u8>>>,
    wake: Condvar,
}

/// Writes the packed history on a worker thread, coalescing bursts (copying several things quickly or big images) so
/// the bar thread never stalls on DPAPI or disk I/O. The file is replaced atomically; a failed write costs nothing.
pub(super) fn write(v: &[Entry]) {
    if file().is_none() { return; }
    let data = if v.is_empty() { Vec::new() } else { pack(v) };
    static WRITER: OnceLock<&'static Writer> = OnceLock::new();
    let w = *WRITER.get_or_init(|| {
        let w: &'static Writer = Box::leak(Box::new(Writer { pending: Mutex::new(None), wake: Condvar::new() }));
        std::thread::Builder::new().name("clipboard-save".into()).spawn(move || loop {
            let mut g = w.pending.lock().unwrap_or_else(|e| e.into_inner());
            while g.is_none() { g = w.wake.wait(g).unwrap_or_else(|e| e.into_inner()); }
            let data = g.take();
            drop(g);
            if let (Some(data), Some(path)) = (data, file()) {
                write_bytes(&path, &data);
            }
        }).ok();
        w
    });
    *w.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
    w.wake.notify_one();
}

#[cfg(test)]
fn write_to(f: &Path, bytes: &[u8]) {
    write_bytes(f, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hist::store::{categories, push, reorder_pinned, set_category, toggle_pin, toggle_protection};

    #[test]
    fn whole_history_round_trips_with_pins_categories_images_and_symbols() {
        let mut v = Vec::new();
        for s in ["one", "\u{43F}\u{430}\u{440}\u{43E}\u{43B}\u{44C}", "😀 Здравствуй 🌍", "four"] {
            push(&mut v, Content::Text(s.into()));
        }
        push(&mut v, Content::Files(vec![r"C:\a.txt".into(), r"C:\b 🖼.png".into()]));
        push(&mut v, Content::Image { dib: Packed::new(vec![0; 64]), thumb: vec![1, 2, 3], w: 4, h: 4 });
        for text in ["one", "\u{43F}\u{430}\u{440}\u{43E}\u{43B}\u{44C}"] {
            let i = v.iter().position(|e| e.content == Content::Text(text.into())).unwrap();
            toggle_pin(&mut v, i);
        }
        let i = v.iter().position(|e| matches!(e.content, Content::Files(_))).unwrap();
        toggle_pin(&mut v, i);
        let i = v.iter().position(|e| e.content == Content::Text("four".into())).unwrap();
        toggle_protection(&mut v, i);
        let first = v.iter().position(|e| e.pinned).unwrap();
        set_category(&mut v, first, "  Работа ✨ ");
        assert_eq!(categories(&v), ["Работа ✨"]);
        assert!(reorder_pinned(&mut v, 0, 2));

        let bytes = pack(&v);
        let back = unpack(&bytes).unwrap();
        assert_eq!(back, v, "all entries, pins, categories, images, files and Unicode survive");
        assert!(back.iter().any(|e| matches!(&e.content, Content::Text(s) if s.contains("😀"))));

        let dir = std::env::temp_dir().join(format!("winrust-history-{}", std::process::id()));
        let f = dir.join("clipboard-pins.bin");
        let _ = std::fs::remove_dir_all(&dir);
        write_to(&f, &bytes);
        let raw = std::fs::read(&f).unwrap();
        assert!(!raw.windows(3).any(|w| w == b"one"), "not readable in the file");
        assert_eq!(read_from(&f).unwrap(), v);
        write_to(&f, &[]);
        assert!(!f.exists(), "empty history removes the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_pinned_text_files_migrate() {
        let e = |s: &str| Entry { content: Content::Text(s.into()), pinned: true, protected: false, order: 1, category: String::new() };
        let mut old = Vec::new();
        for s in ["first", "second"] { old.extend((s.len() as u32).to_le_bytes()); old.extend(s.as_bytes()); }
        let back = unpack(&old).unwrap();
        assert_eq!(back.len(), 2);
        assert!(back.iter().all(|e| e.pinned && !e.protected));
        assert_eq!(back[0].content, Content::Text("first".into()));
        assert_eq!(back[1].category, "");
        assert_eq!(back[0].order, 2);
        // damaged new format is rejected as a whole
        let packed = pack(&[e("first")]);
        assert!(unpack(&packed[..packed.len() - 1]).is_none());
        assert!(crypt(b"not ours", false).is_none());
    }
}
