use super::*;

// ---------- persistence ----------

pub(crate) fn file() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("WinRust").join(FILE) }

/// Pure: the saved text of the fences (fields tab-separated; a title's tabs become spaces, like the pins file's rules).
pub(crate) fn save_text(fences: &[Fence]) -> String {
    let mut s = String::new();
    for f in fences {
        s.push_str(&format!("fence\t{}\t{}\t{}\t{}\n", f.x, f.y, f.w, f.h));
        if f.title != default_fence_title() { s.push_str(&format!("title\t{}\n", f.title.replace(['\t', '\n'], " "))); }
        if f.tab_pos != TabPos::Top { s.push_str(&format!("tabpos\t{}\n", f.tab_pos.name())); }
        if !f.border { s.push_str("border\t0\n"); }
        if f.glass != GlassMode::Auto { s.push_str(&format!("glass\t{}\n", f.glass.name())); }
        if !f.hover_switch { s.push_str("hoverswitch\t0\n"); }
        if !f.outline { s.push_str("outline\t0\n"); }
        // its own line so builds before the active-tab memory keep reading this file (they ignore unknown lines)
        s.push_str(&format!("active\t{}\n", f.active));
        if f.locked { s.push_str("locked\t1\n"); }
        if f.collapsed { s.push_str("collapsed\t1\n"); }
        if let Some(p) = f.opacity { s.push_str(&format!("opacity\t{}\n", p.min(100))); }
        for sh in &f.sheets {
            let title = sh.title.replace('\t', " ");
            match &sh.folder {
                Some(dir) => {
                    s.push_str(&format!("sheet\t{}\tfolder\t{}\t{}\t{}\n", title, dir.to_string_lossy(), if sh.view == View::Icons { "icons" } else { "list" }, sh.scale));
                    // The folder stays live, but remember the user's manual/sorted display order of its known members.
                    for name in &sh.items { s.push_str(&format!("item\t{}\n", name.replace('\t', " "))); }
                }
                None => {
                    s.push_str(&format!("sheet\t{}\titems\t{}\t{}\n", title, if sh.view == View::Icons { "icons" } else { "list" }, sh.scale));
                    if let Some(r) = &sh.rule {
                        s.push_str(&format!("rule\t{}\t{}\t{}\n", r.exts.join(","), r.catch_all as u8, r.include_dirs as u8));
                    }
                    for i in &sh.items { s.push_str(&format!("item\t{}\n", i.replace('\t', " "))); }
                }
            }
        }
    }
    s
}

/// The icon size field of a saved sheet: a desktop preset in percent (75/85/100/125). Files from before the presets
/// stored pixels (16/32/48): they map onto the nearest preset, so an old fence keeps its size.
pub(crate) fn parse_scale(s: &str) -> u32 {
    let v = s.parse::<u32>().unwrap_or(100);
    match v {
        75 | 85 | 100 | 125 => v,
        0..=24 => 75,   // the old 16 px
        25..=40 => 100, // the old 32 px
        _ => 125,       // the old 48 px
    }
}

/// Pure: the fences of a saved text (unknown or short lines are skipped, so older and newer files both load).
pub(crate) fn load_text(s: &str) -> Vec<Fence> {
    let mut out: Vec<(Fence, Option<usize>)> = vec![]; // the saved active tab, None in files from before it was remembered
    for line in s.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "fence" if f.len() == 5 => {
                let n = |i: usize| f[i].parse::<i32>().unwrap_or(0);
                out.push((Fence::new(vec![], 0, n(1), n(2), n(3), n(4).max(sc(80))), None));
            }
            "active" if f.len() == 2 => {
                let Some((_, saved)) = out.last_mut() else { continue };
                *saved = Some(f[1].parse::<usize>().unwrap_or(0));
            }
            "title" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.title = f[1].to_string(); }
            }
            "tabpos" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.tab_pos = TabPos::parse(f[1]); }
            }
            "border" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.border = f[1] != "0"; }
            }
            "glass" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.glass = GlassMode::parse(f[1]); }
            }
            "hoverswitch" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.hover_switch = f[1] != "0"; }
            }
            "outline" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.outline = f[1] != "0"; }
            }
            "locked" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.locked = f[1] == "1"; }
            }
            "collapsed" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() { last.collapsed = f[1] == "1"; }
            }
            "opacity" if f.len() == 2 => {
                if let Some((last, _)) = out.last_mut() {
                    last.opacity = f[1].parse::<i32>().ok().map(|v| v.clamp(0, 100) as u8);
                }
            }
            "sheet" if f.len() >= 5 => {
                let Some((last, _)) = out.last_mut() else { continue };
                if last.sheets.len() >= MAX_SHEETS { continue; }
                // `sheet <tab> title <tab> items <tab> view <tab> scale`, or `… folder <tab> path <tab> view <tab> scale`
                let (folder, view_s, scale_s) = if f[2] == "folder" {
                    (Some(PathBuf::from(f.get(3).copied().unwrap_or_default())), f.get(4).copied().unwrap_or("icons"), f.get(5).copied().unwrap_or("100"))
                } else {
                    (None, f.get(3).copied().unwrap_or("icons"), f.get(4).copied().unwrap_or("100"))
                };
                let view = if view_s == "list" { View::List } else { View::Icons };
                last.sheets.push(Sheet { title: f[1].into(), items: vec![], folder, watch: None, view, scale: parse_scale(scale_s), rule: None });
            }
            "rule" if f.len() >= 4 => {
                let Some((last, _)) = out.last_mut() else { continue };
                if let Some(sh) = last.sheets.last_mut().filter(|s| s.folder.is_none()) {
                    sh.rule = Some(Rule { exts: parse_rule_suffixes(f[1]), catch_all: f[2] == "1", include_dirs: f[3] == "1" });
                }
            }
            "item" if f.len() == 2 => {
                let Some((last, _)) = out.last_mut() else { continue };
                if let Some(sh) = last.sheets.last_mut() { if sh.items.len() < MAX_ITEMS { sh.items.push(f[1].into()); } }
            }
            _ => {}
        }
    }
    out.retain(|(f, _)| !f.sheets.is_empty());
    out.into_iter().map(|(mut f, saved)| {
        // files from before the active tab was saved kept the old behaviour (the last sheet); a stale index is clamped
        f.active = saved.unwrap_or(f.sheets.len() - 1).min(f.sheets.len() - 1);
        // saved by an older build (or with fewer tabs): never come back narrower than its title controls
        f.w = f.w.max(min_fence_width_at(f.tab_pos));
        if f.title.is_empty() { f.title = default_fence_title(); }
        // Mapping now defaults the tab title to the folder's own name. Migrate mirrors saved by earlier builds while
        // their title is still the generated blank-sheet name ("Fence 6" / "收纳格 6"); custom names are preserved.
        for sh in &mut f.sheets {
            if let Some(folder) = sh.folder.as_deref() {
                if looks_auto_sheet_title(&sh.title) {
                    if let Some(name) = folder_sheet_title(folder) { sh.title = name; }
                }
            }
        }
        f
    }).collect()
}

/// True for the names generated when adding a blank sheet (`<Fence word> <number>`), so a mirror created before the
/// default-title behavior can be renamed on load without overwriting a name the user chose deliberately.
pub(crate) fn looks_auto_sheet_title(title: &str) -> bool {
    let Some((prefix, number)) = title.rsplit_once(' ') else { return false };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && matches!(prefix.to_lowercase().as_str(), "fence" | "вкладка" | "фенс" | "收纳格" | "收納格")
}

/// The text of the fences file, empty before the first fence. None = the file is there but cannot be read now: it must not be
/// replaced by an empty one.
pub(crate) fn saved_text(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(b) => Some(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}

/// Writes the fences to their file (the desktop's own names only: items keep living in the desktop folder). Not before the
/// saved ones were read, or they would be lost.
pub(crate) fn save() {
    if !LOADED.load(Relaxed) { return; }
    let text = FENCES.lock().map(|f| save_text(&f)).unwrap_or_default();
    let _ = winrust_common::style::write_atomic_bytes(&file(), text.as_bytes()); // never half a list
}

/// The names the fences hold: the desktop listing hides them from the open desktop.
pub(crate) fn fenced_names() -> std::collections::HashSet<String> {
    FENCES.lock().map(|f| f.iter().flat_map(|f| f.sheets.iter().filter_map(|s| s.dir().is_none().then_some(&s.items)).flatten().cloned()).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_file_is_not_an_empty_one() {
        let dir = env::temp_dir().join(format!("rx-fences-file-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join(FILE);
        assert_eq!(saved_text(&f).as_deref(), Some(""), "a fresh install");
        fs::write(&f, b"fence\t1\t2\t300\t260\nsheet\tCaf\xE9\titems\ticons\t100\nitem\ta.lnk\n").unwrap();
        let fences = load_text(&saved_text(&f).unwrap());
        assert_eq!(fences[0].sheets[0].items, ["a.lnk"], "one bad letter does not cost the fences");
        use std::os::windows::fs::OpenOptionsExt;
        let locked = fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert_eq!(saved_text(&f), None);
        drop(locked);
        fs::remove_dir_all(&dir).unwrap();
    }
}
