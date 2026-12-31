use super::*;

// ---------- inline text editors: sheet tab, fence title, rule suffixes ----------

/// What the inline name box edits. Passed in wParam's companion (lParam of WM_RENAME_TAB).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum EditKind { #[default] SheetTitle, FenceTitle, Rule }

/// Opens the name box over a client rectangle with the current text selected.
pub(crate) unsafe fn open_edit(h: HWND, i: usize, rect: RECT, name: &str, kind: EditKind) {
    unsafe {
    close_tab_edit(true); // one box at a time: confirm whatever is open
    let (wd, ht) = ((rect.right - rect.left).max(sc(40)), (rect.bottom - rect.top).max(sc(16)));
    let mut origin = POINT { x: rect.left, y: rect.top };
    ClientToScreen(h, &mut origin);
    let c = colors();
    let style = WS_POPUP | ES_AUTOHSCROLL as u32 | ES_CENTER as u32;
    let edit = CreateWindowExW(WS_EX_TOOLWINDOW, w("EDIT").as_ptr(), w(name).as_ptr(), style,
        origin.x, origin.y, wd, ht, h, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
    if edit.is_null() { trace(&format!("rename: EDIT create FAILED err={}", GetLastError())); return; }
    EDIT_BRUSH.with(|b| {
        let old = b.replace(CreateSolidBrush(rename_bg(&c)));
        if !old.is_null() { DeleteObject(old); }
    });
    // the labels are DirectWrite text at the desktop label size; the native edit needs the same face and physical height
    let font = ui::font((label_px() / ui::scale()).round().max(9.0) as i32, 400, ui_face());
    EDIT_FONT.with(|f| {
        let old = f.replace(font);
        if old != 0 { DeleteObject(old as HGDIOBJ); }
    });
    if font != 0 { SendMessageW(edit, WM_SETFONT, font as usize, 1); }
    let pad = sc(RENAME_PAD);
    SendMessageW(edit, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, ((pad as isize) << 16) | (pad as isize & 0xFFFF));
    let d = sc(RENAME_RADIUS * 2);
    let rgn = CreateRoundRectRgn(0, 0, wd + 1, ht + 1, d, d);
    if !rgn.is_null() && SetWindowRgn(edit, rgn, 1) == 0 { DeleteObject(rgn as HGDIOBJ); }
    SetWindowLongPtrW(edit, GWLP_USERDATA, c.dark as isize);
    let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, tab_edit_proc as *const () as isize);
    SetPropW(edit, w(PROP_OLD_PROC).as_ptr(), old as *mut _);
    *TAB_EDIT.lock().unwrap_or_else(|e| e.into_inner()) = (edit as isize, old, i as isize, kind);
    put(edit, EM_SETSEL, 0, -1);
    ShowWindow(edit, SW_SHOW);
    let focused = SetFocus(edit);
    trace(&format!("rename: opened kind={kind:?} edit={edit:p} unicode_class={} old_proc={old} prev_focus={focused:p} now_focus={:p}", IsWindowUnicode(edit), GetFocus()));
    }
}

/// Opens the name box over the active sheet's tab with the current name selected.
pub(crate) unsafe fn open_tab_edit(h: HWND, i: usize) {
    unsafe {
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(h, &mut client);
        let Some((name, tab)) = FENCES.lock().ok().and_then(|mut f| {
            let f = f.get_mut(i)?;
            let active = f.active;
            let name = f.sheets.get(active)?.title.clone();
            let scroll = ensure_active_visible(client.right, client.bottom, f.sheets.len(), active, f.tab_scroll.get(), f.tab_pos);
            f.tab_scroll.set(scroll);
            let layout = fence_layout(client.right, client.bottom, f.sheets.len(), scroll, f.tab_pos);
            let tab = *layout.tabs.get(active)?;
            Some((name, tab))
        }) else { return };
        open_edit(h, i, tab, &name, EditKind::SheetTitle);
    }
}

/// Opens the name box over the fence's main title on the first row.
pub(crate) unsafe fn open_fence_title_edit(h: HWND, i: usize) {
    unsafe {
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(h, &mut client);
        let Some(name) = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.title.clone())) else { return };
        let layout = fence_layout(client.right, client.bottom, 1, 0, TabPos::Top);
        let rect = RECT { left: layout.title.left, top: sc(4), right: layout.title.right, bottom: title_h() - sc(4) };
        open_edit(h, i, rect, &name, EditKind::FenceTitle);
    }
}

/// Opens a wide suffix editor over the top of the body for the active sheet's rule.
pub(crate) unsafe fn open_rule_edit(h: HWND, i: usize) {
    unsafe {
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(h, &mut client);
        let Some(text) = FENCES.lock().ok().and_then(|f| {
            let f = f.get(i)?;
            let sh = f.sheets.get(f.active)?;
            Some(sh.rule.as_ref().map(format_rule_suffixes).unwrap_or_default())
        }) else { return };
        let top = title_h() + sc(6);
        let rect = RECT { left: PAD + sc(4), top, right: client.right - PAD - sc(4), bottom: top + title_h() - sc(8) };
        open_edit(h, i, rect, &text, EditKind::Rule);
    }
}

/// True while an inline name box (tab, fence title or rule suffix) is open on a fence.
pub(crate) fn tab_edit_open() -> bool {
    TAB_EDIT.lock().map(|t| t.0 != 0).unwrap_or(false)
}

/// Closes the name box; `commit` keeps the typed value (tabs stripped, blank keeps the old name for titles).
pub(crate) unsafe fn close_tab_edit(commit: bool) {
    unsafe {
    let (edit, old, i, kind) = {
        let mut t = TAB_EDIT.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *t)
    };
    if edit == 0 { return; }
    let edit = edit as HWND;
    let mut text = [0u16; 1024];
    let n = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) as usize;
    let name = String::from_utf16_lossy(&text[..n]).replace('\t', " ").trim().to_string();
    trace(&format!("rename: close kind={kind:?} commit={commit} read_len={n} name=[{name}] fence={i}"));
    if old != 0 { SetWindowLongPtrW(edit, GWLP_WNDPROC, old); } // the control's own proc again: no WM_KILLFOCUS re-entry
    RemovePropW(edit, w(PROP_OLD_PROC).as_ptr());
    DestroyWindow(edit);
    let font = EDIT_FONT.with(|f| f.replace(0));
    if font != 0 { DeleteObject(font as HGDIOBJ); }
    let br = EDIT_BRUSH.replace(ptr::null_mut());
    if !br.is_null() { DeleteObject(br); }
    if !commit { return; }
    if kind != EditKind::Rule && name.is_empty() { trace("rename: empty name, kept the old one"); return; }
    let parent = FENCES.lock().ok().and_then(|mut f| {
        let f = f.get_mut(i as usize)?;
        let hw = f.hwnd.get();
        match kind {
            EditKind::SheetTitle => {
                let s = f.sheets.get_mut(f.active)?;
                if s.title == name { return None; }
                s.title = name;
            }
            EditKind::FenceTitle => {
                if f.title == name { return None; }
                f.title = name;
            }
            EditKind::Rule => {
                let s = f.sheets.get_mut(f.active)?;
                if s.folder.is_some() { return None; }
                let exts = parse_rule_suffixes(&name);
                let mut rule = s.rule.clone().unwrap_or_default();
                rule.exts = exts;
                s.rule = Some(rule);
            }
        }
        Some(hw)
    });
    trace(&format!("rename: committed repaint={}", parent.is_some()));
    if let Some(p) = parent.filter(|p| *p != 0) { save(); InvalidateRect(p as *mut _, ptr::null(), 0); }
    }
}

/// Paints the anti-aliased accent focus ring just inside the rounded native EDIT. The background and text come from
/// the control itself (the fence answers its WM_CTLCOLOREDIT), so selection, caret, scrolling and the IME stay native.
pub(crate) unsafe fn paint_rename_outline(h: HWND) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let c = colors();
    let dc = GetDC(h);
    if dc.is_null() { return; }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let pen = sc(1).max(1) as f32;
        let inset = (pen / 2.0).ceil() as i32;
        let ring = RECT { left: inset, top: inset, right: rc.right - inset, bottom: rc.bottom - inset };
        desk_icons::draw_rounded_rect(g, ring, sc(RENAME_RADIUS) as f32, 0, Some((desk_icons::argb(255, c.accent), pen)));
        GdipDeleteGraphics(g);
    }
    ReleaseDC(h, dc);
    }
}

pub(crate) unsafe extern "system" fn tab_edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
    // the original procedure is kept on the window itself: a lock-free read on every keystroke (the mutex was
    // taken twice per message and the WM_CHAR path silently lost the characters)
    let old = GetPropW(h, w(PROP_OLD_PROC).as_ptr()) as isize;
    match m {
        WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN as usize => { close_tab_edit(true); return 0; }
        WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize => { close_tab_edit(false); return 0; }
        // the focus leaving commits — but on the next turn of the message loop: a focus change that bounces back
        // (the host taking activation) would otherwise close the box before a single key was typed
        WM_KILLFOCUS => { PostMessageW(h, WM_EDIT_KILL, 0, 0); return 0; }
        WM_EDIT_KILL => { if GetFocus() != h { close_tab_edit(true); } return 0; }
        WM_PAINT => {
            if old != 0 { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), h, m, wp, lp); }
            paint_rename_outline(h);
            return 0;
        }
        _ => {}
    }
    if old != 0 { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), h, m, wp, lp) } else { DefWindowProcW(h, m, wp, lp) }
    }
}
