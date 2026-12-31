//! Rule-based desktop boxes: preset/ custom extension rules, one-click organize, and the pure classification logic.

use super::*;

pub(crate) const DOC_EXTS: &[&str] = &[
    "doc", "docx", "docm", "dot", "dotx", "rtf", "txt", "md", "markdown", "odt", "wps", "pdf", "xps", "ofd",
    "xls", "xlsx", "xlsm", "xlsb", "csv", "ods", "et", "ppt", "pptx", "pptm", "odp", "dps", "epub", "mobi", "tex",
];
pub(crate) const MEDIA_EXTS: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "gif", "bmp", "webp", "tif", "tiff", "svg", "heic", "heif", "avif", "ico", "psd", "raw",
    "cr2", "cr3", "nef", "arw", "dng", "mp4", "m4v", "mkv", "avi", "mov", "wmv", "flv", "webm", "mpg", "mpeg", "3gp", "ts", "mts",
    "mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "opus", "ape",
];

/// A desktop file (or folder) seen by the organizer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DesktopEntry {
    pub(crate) name: String,
    pub(crate) is_dir: bool,
}

pub(crate) fn preset_docs() -> Rule {
    Rule { exts: DOC_EXTS.iter().map(|s| s.to_string()).collect(), catch_all: false, include_dirs: false }
}

pub(crate) fn preset_media() -> Rule {
    Rule { exts: MEDIA_EXTS.iter().map(|s| s.to_string()).collect(), catch_all: false, include_dirs: false }
}

pub(crate) fn preset_other() -> Rule {
    Rule { exts: Vec::new(), catch_all: true, include_dirs: false }
}

pub(crate) fn rule_title_docs() -> String {
    t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档", es: "Documentos", de: "Dokumente", fr: "Documents", tr: "Belgeler", tw: "文件", ko: "문서", uk: "Документи", pl: "Dokumenty").to_string()
}
pub(crate) fn rule_title_media() -> String {
    t!("Изображения и видео", "Images & videos", ja: "画像と動画", pt: "Imagens e vídeos", zh: "图片视频", es: "Imágenes y vídeos", de: "Bilder & Videos", fr: "Images et vidéos", tr: "Resimler ve videolar", tw: "圖片與影片", ko: "이미지 및 동영상", uk: "Зображення та відео", pl: "Obrazy i wideo").to_string()
}
pub(crate) fn rule_title_other() -> String {
    t!("Другое", "Others", ja: "その他", pt: "Outros", zh: "其它", es: "Otros", de: "Sonstiges", fr: "Autres", tr: "Diğer", tw: "其他", ko: "기타", uk: "Інше", pl: "Inne").to_string()
}

/// Parses user-entered suffixes: comma, semicolon or whitespace separated; leading `.` or `*.` allowed; lowercase.
pub(crate) fn parse_rule_suffixes(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let token = raw.trim().trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase();
        let mut chars = token.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !token.is_empty() && valid && !out.contains(&token) { out.push(token); }
    }
    out
}

pub(crate) fn format_rule_suffixes(rule: &Rule) -> String {
    rule.exts.join(", ")
}

/// The extension of a file name in lower case, or None for names without a real suffix (`.bashrc`, `README`).
pub(crate) fn file_ext(name: &str) -> Option<String> {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let (stem, ext) = base.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() { return None; }
    Some(ext.to_lowercase())
}

/// Whether `entry` belongs in the sheet carrying `rule`. Folders are skipped unless the rule explicitly includes them.
pub(crate) fn rule_matches(rule: &Rule, entry: &DesktopEntry) -> bool {
    if entry.is_dir && !rule.include_dirs { return false; }
    if rule.catch_all { return true; }
    file_ext(&entry.name).is_some_and(|e| rule.exts.iter().any(|x| x.eq_ignore_ascii_case(&e)))
}

/// First rule sheet (fence, sheet) matching `entry`, in fence and sheet order.
fn first_target(fences: &[Fence], entry: &DesktopEntry) -> Option<(usize, usize)> {
    for (fi, f) in fences.iter().enumerate() {
        for (si, sh) in f.sheets.iter().enumerate() {
            if sh.folder.is_none() && sh.rule.as_ref().is_some_and(|r| rule_matches(r, entry)) {
                return Some((fi, si));
            }
        }
    }
    None
}

/// Moves every candidate desktop entry into its first matching rule sheet. Folders stay put unless a rule opts in.
/// Returns how many names actually changed sheets. Folder mirrors are neither sources nor targets.
pub(crate) fn organize_fences(fences: &mut [Fence], desktop: &[DesktopEntry]) -> usize {
    let mut changed = 0usize;
    for entry in desktop {
        if entry.is_dir && !fences.iter().any(|f| f.sheets.iter().any(|s| s.folder.is_none() && s.rule.as_ref().is_some_and(|r| r.include_dirs))) {
            continue;
        }
        let Some((tf, ts)) = first_target(fences, entry) else { continue };
        let in_target = fences[tf].sheets[ts].items.iter().any(|n| n.eq_ignore_ascii_case(&entry.name));
        if !in_target && fences[tf].sheets[ts].items.len() >= MAX_ITEMS { continue; }
        let mut moved = false;
        // Remove from every other items sheet so a file cannot live in two boxes at once.
        for (fi, f) in fences.iter_mut().enumerate() {
            for (si, sh) in f.sheets.iter_mut().enumerate() {
                if sh.folder.is_some() || (fi == tf && si == ts) { continue; }
                if let Some(pos) = sh.items.iter().position(|n| n.eq_ignore_ascii_case(&entry.name)) {
                    sh.items.remove(pos);
                    moved = true;
                }
            }
        }
        if !in_target {
            fences[tf].sheets[ts].items.push(entry.name.clone());
            moved = true;
        }
        if moved { changed += 1; }
    }
    changed
}

/// Ensures a fence has the three default rule boxes (Documents / Images & videos / Others) when no rule exists yet.
pub(crate) fn ensure_default_rule_sheets(fences: &mut [Fence], target_fence: usize) -> bool {
    if fences.iter().any(|f| f.sheets.iter().any(|s| s.folder.is_none() && s.rule.is_some())) { return false; }
    let Some(f) = fences.get_mut(target_fence) else { return false };
    let mut added = false;
    let presets = [(rule_title_docs(), preset_docs()), (rule_title_media(), preset_media()), (rule_title_other(), preset_other())];
    for (title, rule) in presets {
        if f.sheets.len() >= MAX_SHEETS { break; }
        let mut sh = Sheet::new(&title);
        sh.rule = Some(rule);
        f.sheets.push(sh);
        f.active = f.sheets.len() - 1;
        f.sel.borrow_mut().clear();
        f.scroll.set(0);
        added = true;
    }
    added
}

/// Adds one preset rule box to a fence and selects it.
pub(crate) fn add_rule_sheet(h: HWND, i: usize, kind: RuleKind) {
    let added = FENCES.lock().ok().and_then(|mut fences| {
        let f = fences.get_mut(i)?;
        if f.sheets.len() >= MAX_SHEETS { return None; }
        let (title, rule) = match kind {
            RuleKind::Docs => (rule_title_docs(), preset_docs()),
            RuleKind::Media => (rule_title_media(), preset_media()),
            RuleKind::Other => (rule_title_other(), preset_other()),
            RuleKind::Custom => (t!("Своё правило", "Custom rule", ja: "カスタム規則", pt: "Regra personalizada", zh: "自定义规则", es: "Regla personalizada", de: "Eigene Regel", fr: "Règle personnalisée", tr: "Özel kural", tw: "自訂規則", ko: "사용자 지정 규칙", uk: "Власне правило", pl: "Własna reguła").to_string(), Rule { exts: Vec::new(), catch_all: false, include_dirs: false }),
        };
        let mut sh = Sheet::new(&title);
        sh.rule = Some(rule);
        f.sheets.push(sh);
        f.active = f.sheets.len() - 1;
        f.sel.borrow_mut().clear();
        f.scroll.set(0);
        Some(())
    });
    if added.is_some() {
        fit_min_width(h, i);
        save();
        unsafe { InvalidateRect(h, ptr::null(), 0); }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuleKind { Docs, Media, Other, Custom }

/// File names and kinds to feed the organizer: every desktop folder's files/folders plus names already held by fences
/// (so organizing also re-sorts icons that are already boxed). Names are sorted case-insensitively.
pub(crate) fn collect_desktop_entries(existing: &[Fence]) -> Vec<DesktopEntry> {
    let mut out: Vec<DesktopEntry> = Vec::new();
    let mut add = |name: String, is_dir: bool| {
        if name.is_empty() || name.eq_ignore_ascii_case("desktop.ini") || name.starts_with('.') { return; }
        if let Some(e) = out.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&name)) {
            e.is_dir |= is_dir; // prefer folder from filesystem if any copy says so
            return;
        }
        out.push(DesktopEntry { name, is_dir });
    };
    for dir in sh::desktop_dirs() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.path().is_dir();
            add(name, is_dir);
        }
    }
    for f in existing {
        for sh in &f.sheets {
            if sh.folder.is_some() { continue; }
            for name in &sh.items {
                let is_dir = item_path_and_kind(sh, name).1;
                add(name.clone(), is_dir);
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Desktop background "Organize now": create a fence if there are none, then sort desktop files into matching rule
/// sheets across all fences (default rule boxes are added to the first suitable fence when none exist).
pub(crate) fn organize_all(h: HWND, at: Option<POINT>) {
    if FENCES.lock().map(|f| f.is_empty()).unwrap_or(false) {
        create(h, Some(at));
    }
    let target = FENCES.lock().ok().and_then(|f| {
        f.iter().position(|f| f.sheets.iter().any(|s| s.folder.is_none() && s.rule.is_some()))
            .or_else(|| f.iter().position(|f| f.sheets.iter().any(|s| s.folder.is_none())))
    }).unwrap_or(0);
    let fence_hwnd = FENCES.lock().ok().and_then(|f| f.get(target).map(|f| f.hwnd.get())).unwrap_or(0);
    let fh = if fence_hwnd != 0 { fence_hwnd as HWND } else { h };
    organize_desktop(fh, target);
}

/// Right-click "Organize now": ensures default rule boxes exist, sorts desktop items into matching boxes, saves and repaints.
pub(crate) fn organize_desktop(h: HWND, i: usize) -> usize {
    let entries = FENCES.lock().map(|f| collect_desktop_entries(&f)).unwrap_or_default();
    let (moved, added, hwnds) = {
        let Ok(mut fences) = FENCES.lock() else { return 0 };
        let added = ensure_default_rule_sheets(&mut fences, i);
        let moved = organize_fences(&mut fences, &entries);
        let hwnds: Vec<isize> = fences.iter().map(|f| f.hwnd.get()).filter(|&x| x != 0).collect();
        if moved > 0 {
            for f in fences.iter_mut() {
                f.sel.borrow_mut().clear();
                f.scroll.set(0);
            }
        }
        (moved, added, hwnds)
    };
    if added || moved > 0 {
        if added { fit_min_width(h, i); }
        save();
        invalidate_hwnds(&hwnds);
        reload_desktop(h);
        trace(&format!("fence{i} organize: {moved} item(s) moved, rule boxes added={added}"));
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
    fn entry(name: &str, is_dir: bool) -> DesktopEntry { DesktopEntry { name: name.into(), is_dir } }
    fn fence_with_rules() -> Fence {
        let mut f = Fence::new(vec![Sheet::new("Box")], 0, 0, 0, 360, 280);
        let mut docs = Sheet::new(&rule_title_docs());
        docs.rule = Some(preset_docs());
        let mut media = Sheet::new(&rule_title_media());
        media.rule = Some(preset_media());
        let mut other = Sheet::new(&rule_title_other());
        other.rule = Some(preset_other());
        f.sheets = vec![docs, media, other];
        f
    }

    #[test]
    fn suffix_rules_parse_clean_and_match_case_insensitively() {
        assert_eq!(parse_rule_suffixes("pdf, .DocX; *.TXT  pdf  bad/char -- md"), ["pdf", "docx", "txt", "md"]);
        assert!(parse_rule_suffixes("  , ; ").is_empty());
        let r = Rule { exts: parse_rule_suffixes("png, mp4"), catch_all: false, include_dirs: false };
        assert_eq!(format_rule_suffixes(&r), "png, mp4");
        assert!(rule_matches(&r, &entry("photo.PNG", false)));
        assert!(!rule_matches(&r, &entry("clip.mp4", true)), "folders stay out by default");
        let mut with_dirs = r.clone();
        with_dirs.include_dirs = true;
        assert!(rule_matches(&with_dirs, &entry("clip.mp4", true)));
        let other = preset_other();
        assert!(rule_matches(&other, &entry("setup.exe", false)));
        assert!(!rule_matches(&other, &entry("Folder", true)));
        assert_eq!(file_ext("archive.tar.gz").as_deref(), Some("gz"));
        assert_eq!(file_ext(".bashrc"), None);
        assert_eq!(file_ext("README"), None);
    }

    #[test]
    fn organizing_sorts_files_into_boxes_and_leaves_folders_alone() {
        let mut fences = vec![fence_with_rules()];
        // a previously boxed wrong item moves; folders stay wherever they were
        fences[0].sheets[2].items = items(&["report.pdf", "note.docx", "holiday.jpg", "Folder"]);
        let desktop = [
            entry("report.pdf", false), entry("note.DOCX", false), entry("holiday.jpg", false), entry("clip.mp4", false),
            entry("Folder", true), entry("NewFolder", true), entry("setup.exe", false), entry("README", false), entry("desktop.ini", true),
        ];
        let moved = organize_fences(&mut fences, &desktop);
        assert!(moved > 0);
        assert_eq!(fences[0].sheets[0].items, ["report.pdf", "note.DOCX"]);
        assert_eq!(fences[0].sheets[1].items, ["holiday.jpg", "clip.mp4"]);
        assert_eq!(fences[0].sheets[2].items, ["Folder", "setup.exe", "README"]);
        assert!(!fences[0].sheets.iter().any(|s| s.items.iter().any(|n| n == "NewFolder")), "folders are not organized");
        // repeated organize is stable
        let before: Vec<Vec<String>> = fences[0].sheets.iter().map(|s| s.items.clone()).collect();
        assert_eq!(organize_fences(&mut fences, &desktop), 0);
        assert_eq!(fences[0].sheets.iter().map(|s| s.items.clone()).collect::<Vec<_>>(), before);
    }

    #[test]
    fn custom_rules_and_the_catch_all_keep_order_and_folders_are_never_removed() {
        let mut fences = vec![Fence::new(vec![Sheet::new("Work")], 0, 0, 0, 360, 280)];
        let mut custom = Sheet::new("Code");
        custom.rule = Some(Rule { exts: parse_rule_suffixes("rs, toml"), catch_all: false, include_dirs: false });
        let mut keep_dirs = Sheet::new("Folders");
        keep_dirs.rule = Some(Rule { exts: Vec::new(), catch_all: true, include_dirs: true });
        fences[0].sheets.extend([custom, keep_dirs]);
        fences[0].sheets[0].items = items(&["main.rs", "keep.txt"]);
        let desktop = [entry("main.rs", false), entry("Cargo.toml", false), entry("keep.txt", false), entry("Docs", true)];
        assert!(organize_fences(&mut fences, &desktop) > 0);
        assert!(fences[0].sheets[0].items.is_empty(), "keep.txt left the rule-less sheet for the catch-all box");
        assert_eq!(fences[0].sheets[1].items, ["main.rs", "Cargo.toml"]);
        assert_eq!(fences[0].sheets[2].items, ["keep.txt", "Docs"], "explicit opt-in for folders only applies to that rule");
    }

    #[test]
    fn default_rule_boxes_are_created_once_when_none_exist() {
        let mut fences = vec![Fence::new(vec![Sheet::new("Box")], 0, 0, 0, 360, 280)];
        assert!(ensure_default_rule_sheets(&mut fences, 0));
        assert_eq!(fences[0].sheets.len(), 4);
        assert!(fences[0].sheets[1].rule.is_some() && fences[0].sheets[3].rule.is_some());
        assert!(!ensure_default_rule_sheets(&mut fences, 0), "existing rule boxes are kept");
        assert_eq!(fences[0].sheets.len(), 4);
    }
}
