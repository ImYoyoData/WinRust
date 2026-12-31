use super::*;

/// Paints the fence: body and tabs at the fence background opacity (its own choice, or the bar's while following
/// it), text and icons opaque with a shadow, through the compositor.
pub(crate) unsafe fn paint(h: HWND, i: usize) {
    unsafe {
    let c = colors();
    let drag = SHEET_DRAG.lock().ok().and_then(|d| *d).filter(|d| d.dragging);
    let marquee = MARQUEE.lock().ok().and_then(|m| *m).filter(|m| m.fence == i);
    let Ok(mut f) = FENCES.lock() else { return };
    let Some(f) = f.get_mut(i) else { return };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let (wd, ht) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
    let setting = fence_opacity_setting();
    let own = f.opacity;
    let body_a = fence_body_alpha(effective_fence_opacity_for_own(own, setting, style::bar_opacity()));
    let hit_a = fence_hit_alpha(body_a);
    let mut surf = Surface::new(wd, ht);
    let title_h = title_h();
    let full = RECT { left: 0, top: 0, right: wd, bottom: ht };
    if f.border {
        let px = sc(1).max(1);
        surf.fill_round(full, desk_icons::argb(fence_border_alpha(body_a), c.line), sc(8));
        let inner = RECT { left: px, top: px, right: wd - px, bottom: ht - px };
        if inner.right > inner.left && inner.bottom > inner.top {
            surf.fill_round(inner, desk_icons::argb(hit_a, c.body), (sc(8) - px).max(0));
        }
    } else {
        surf.fill_round(full, desk_icons::argb(hit_a, c.body), sc(8));
    }
    let a_of = |colorref: u32| desk_icons::argb(body_a, colorref);
    // the title row on top, the scrollable sheet tabs in their configured strip, and the pinned controls on the right
    let multi = f.sheets.len() > 1;
    let tab_scroll = ensure_active_visible(wd, ht, f.sheets.len(), f.active, f.tab_scroll.get(), f.tab_pos);
    if tab_scroll != f.tab_scroll.get() { f.tab_scroll.set(tab_scroll); }
    let layout = fence_layout(wd, ht, f.sheets.len(), tab_scroll, f.tab_pos);
    surf.clip = Some(layout.strip);
    for (k, tab) in layout.tabs.iter().enumerate() {
        let tab = *tab;
        // the tab being dragged stays as a faint placeholder at its origin until it is dropped
        let picked = drag.is_some_and(|d| d.fence == i && d.from == k);
        let active = k == f.active;
        surf.fill_round(tab, tab_fill_argb(&c, body_a, setting, active, multi, picked), sc(4));
        if let Some(ind) = tab_indicator_rect(tab, multi, active, picked, layout.horizontal) {
            surf.fill_round(ind, desk_icons::argb(235, c.accent), (ind.bottom - ind.top) / 2);
        } else if active && !picked && fence_active_cue(body_a) {
            // no upstream indicator outside multi-sheet fences: at low opacity the active tab's own fill is as
            // transparent as the body's, so an accent cue under its label marks it out instead
            let cue = RECT { left: tab.left + sc(4), top: tab.bottom - sc(2).max(1), right: tab.right - sc(4), bottom: tab.bottom };
            if cue.right > cue.left { surf.fill_round(cue, desk_icons::argb(255, c.accent), 0); }
        }
    }
    // while a sheet is dragged over a fence, an accent caret marks the gap where it will be inserted
    if let Some(SheetDrop::Fence { fence, slot }) = drag.and_then(|d| d.target) {
        if fence == i {
            let marker = marker_rect(&layout, slot);
            surf.fill_round(marker, desk_icons::argb(255, c.accent), 0);
        }
    }
    surf.clip = None;
    let collapsed = f.collapsed;
    for &(ctrl, r) in &layout.controls {
        match ctrl {
            TitleControl::Fold => chevron(&mut surf, r, collapsed, c.text, 220),
            TitleControl::Lock => lock_icon(&mut surf, r, f.locked, c.dim, c.accent, 220),
            TitleControl::Plus => plus_icon(&mut surf, r, c.text, 220),
        }
    }
    let line = RECT { left: 0, top: title_h - sc(1), right: wd, bottom: title_h };
    surf.fill_round(line, a_of(c.line), 0);
    if !layout.horizontal {
        // vertical tab strip: subtle separator between the strip and the body
        let sep = if f.tab_pos == TabPos::Left {
            RECT { left: layout.body.left - sc(1).max(1), top: title_h, right: layout.body.left, bottom: ht }
        } else {
            RECT { left: layout.body.right, top: title_h, right: layout.body.right + sc(1).max(1), bottom: ht }
        };
        surf.fill_round(sep, a_of(c.line), 0);
    }

    // Text is drawn exactly like the topbar's clock/date: native DirectWrite glyphs straight onto the surface. On a
    // translucent body the wallpaper sits behind the glyphs, so a halo of the opposite shade is stamped under them
    // first (see fence_text_shadow); on an opaque body there is no halo and the edges stay crisp.
    let text_at_styled = |surf: &mut Surface, s: &str, r: RECT, colorref: u32, left: bool, bold: bool| {
        let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        if let Some(sc_) = Scratch::new(tw + sc(2), th + sc(2)) {
            let tr = RECT { left: sc(1), top: sc(1), right: tw + sc(1), bottom: th + sc(1) };
            // DirectWrite + Direct2D, the same text engine as the topbar clock/date. Transparent scratch requires its
            // premultiplied grayscale-alpha target; ClearType subpixel AA cannot be lifted from a DIB as a clean mask.
            let native = draw_text_native_styled(sc_.dc, s, tr, colorref, left, bold);
            if !native {
                std::ptr::write_bytes(sc_.bits, 0, (sc_.w * sc_.h) as usize);
                draw_text_gp(sc_.dc, s, tr, colorref, left);
            }
            let px = sc_.pixels();
            drop(sc_);
            let (sx, sy) = (r.left - sc(1), r.top - sc(1));
            // translucent body: stamp the opposite-shade halo one pixel to every side, so the glyph reads on any wallpaper
            if fence_text_shadow(body_a) {
                let shadow = text_shadow_pixels(&px, luminance(colorref) >= 0.5);
                let step = sc(1).max(1);
                for (dx, dy) in [(-step, -step), (0, -step), (step, -step), (-step, 0), (step, 0), (-step, step), (0, step), (step, step)] {
                    if native { surf.over_premultiplied(&shadow, tw + sc(2), th + sc(2), sx + dx, sy + dy); }
                    else { surf.over(&shadow, tw + sc(2), th + sc(2), sx + dx, sy + dy); }
                }
            }
            if native { surf.over_premultiplied(&px, tw + sc(2), th + sc(2), sx, sy); }
            else { surf.over(&px, tw + sc(2), th + sc(2), sx, sy); }
        }
    };
    let text_at = |surf: &mut Surface, s: &str, r: RECT, colorref: u32, left: bool| {
        text_at_styled(surf, s, r, colorref, left, false);
    };
    // Icon captions follow the desktop's own label rules: the desktop tile's usable width and wrap_label's word/CJK
    // breaks, with a hard two-line limit and an ellipsis on the last line when more text remains. A short one-line
    // caption stays vertically centred exactly as before; a two-line caption uses the two reserved lines.
    let wrapped_text_at = |surf: &mut Surface, s: &str, r: RECT, colorref: u32, max_lines: usize| {
        let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        if let Some(mut sc_) = Scratch::new(tw + sc(2), th + sc(2)) {
            let lines = wrapped_icon_label(sc_.dc, s, tw, max_lines);
            let line_h = fence_line_height(sc_.dc).max(1);
            let block_h = line_h * lines.len() as i32;
            let top = if block_h <= th { sc(1) + (th - block_h) / 2 } else { sc(1) };
            // A selected caption may be taller than its cell. Give its scratch the whole wrapped block so the lower
            // lines really contain glyphs; compositing then clips only at the fence window, not at the icon cell.
            let needed_h = (top + block_h + sc(1)).max(th + sc(2));
            if needed_h > sc_.h {
                drop(sc_);
                let Some(larger) = Scratch::new(tw + sc(2), needed_h) else { return };
                sc_ = larger;
            }
            let mut native = true;
            for (i, line) in lines.iter().enumerate() {
                let lr = RECT { left: sc(1), top: top + i as i32 * line_h, right: tw + sc(1), bottom: top + (i as i32 + 1) * line_h };
                if !draw_text_native(sc_.dc, line, lr, colorref, false) { native = false; break; }
            }
            if !native {
                // Compatibility fallback for systems without Direct2D/DirectWrite keeps the old single-line GDI+ label.
                std::ptr::write_bytes(sc_.bits, 0, (sc_.w * sc_.h) as usize);
                draw_text_gp(sc_.dc, s, RECT { left: sc(1), top: sc(1), right: tw + sc(1), bottom: sc(1) + th }, colorref, false);
            }
            let (sw, sh) = (sc_.w, sc_.h);
            let px = sc_.pixels();
            drop(sc_);
            let (sx, mut sy) = (r.left - sc(1), r.top - sc(1));
            // An expanded caption in the bottom rows would run past the layered surface. Lift the complete block just
            // enough to keep every line inside the fence (it may then also cover its own icon / rows above).
            if sy + sh > surf.h { sy = (surf.h - sh).max(0); }
            // translucent body: the same opposite-shade halo as text_at, under the whole wrapped block
            if fence_text_shadow(body_a) {
                let shadow = text_shadow_pixels(&px, luminance(colorref) >= 0.5);
                let step = sc(1).max(1);
                for (dx, dy) in [(-step, -step), (0, -step), (step, -step), (-step, 0), (step, 0), (-step, step), (0, step), (step, step)] {
                    if native { surf.over_premultiplied(&shadow, sw, sh, sx + dx, sy + dy); }
                    else { surf.over(&shadow, sw, sh, sx + dx, sy + dy); }
                }
            }
            if native { surf.over_premultiplied(&px, sw, sh, sx, sy); }
            else { surf.over(&px, sw, sh, sx, sy); }
        }
    };
    // First row: the fence's main title. Second row (or bottom/side strip): its sheet tabs.
    let title_r = RECT { left: layout.title.left + sc(2), top: layout.title.top, right: layout.title.right, bottom: layout.title.bottom - sc(1) };
    text_at_styled(&mut surf, &f.title, title_r, c.text, true, true);
    surf.clip = Some(layout.strip);
    for (k, sh) in f.sheets.iter().enumerate() {
        let Some(&tab) = layout.tabs.get(k) else { continue };
        let picked = drag.is_some_and(|d| d.fence == i && d.from == k);
        let active = k == f.active;
        let col = tab_text_color(&c, active, multi, picked);
        text_at_styled(&mut surf, &sh.title, tab, col, false, active && multi && !picked);
    }
    surf.clip = None;

    let selected = f.sel.borrow().items.clone();
    let item_drag = ITEM_DRAG.lock().ok().and_then(|d| *d).filter(|d| d.dragging && d.fence == i);
    let releasing = item_drag.is_some();
    let drop_target = item_drag.and_then(|d| d.target);
    let scroll = sync_fence_scroll(f, wd, f.h);
    let anim_state = f.anim.borrow().clone();
    let slide_dx = if anim_state.sheet_slide > 0.0 { (anim_state.slide_dir as f32 * ui::ease(anim_state.sheet_slide) * sc(24) as f32).round() as i32 } else { 0 };
    let body = layout.body;
    surf.clip = Some(body);
    let Some(sh) = f.sheets.get_mut(f.active) else { return };
    let big = sh.view == View::Icons;
    let n = sh.items.len();
    let mut is_dir = vec![false; n]; // current kind per item, reused for both label passes (never cached across paints)
    let sel_fill = if c.dark { style::mix(c.body, 0xFFFFFF, 0.14) } else { style::mix(c.body, 0x000000, 0.10) };
    let slot_of = |view: View, scale: u32, k: usize| -> (i32, i32, i32, i32) {
        match view {
            View::Icons => { let (x, y, cw, ch) = icon_slot_scroll(k, body, scale, scroll); (x + slide_dx, y, cw, ch) }
            View::List => { let (y, ch) = list_slot_scroll(k, body, scroll); (body.left + PAD + slide_dx, y, body.right - body.left - PAD * 2, ch) }
        }
    };
    let floating_pos = |k: usize| -> Option<(i32, i32)> {
        let d = item_drag?;
        if !selected.contains(&k) { return None; }
        let anchor = *selected.iter().min()?;
        let (ax, ay, ..) = slot_of(sh.view, sh.scale, anchor);
        let (kx, ky, ..) = slot_of(sh.view, sh.scale, k);
        Some((d.last_pt.x - d.grab_offset.0 + (kx - ax), d.last_pt.y - d.grab_offset.1 + (ky - ay)))
    };
    let drawn_slot = |k: usize, shift: bool| -> (i32, i32, i32, i32) {
        let (mut x, mut y, cw, ch) = slot_of(sh.view, sh.scale, k);
        if let Some((fx, fy)) = floating_pos(k) { (x, y) = (fx, fy); }
        else if shift {
            if let Some(name) = sh.items.get(k) {
                if let Some(&(dx, dy)) = anim_state.item_shifts.get(name) { x += dx.round() as i32; y += dy.round() as i32; }
            }
        }
        (x, y, cw, ch)
    };
    // Floating dragged icons are painted last so they stay above the items that shift out of their way.
    let mut order: Vec<usize> = (0..n).filter(|&k| floating_pos(k).is_none()).collect();
    order.extend((0..n).filter(|&k| floating_pos(k).is_some()));
    for k in order {
        let Some(name) = sh.items.get(k) else { continue };
        let (bx, by, bcw, bch) = slot_of(sh.view, sh.scale, k);
        if drop_target == Some(k) {
            // destination cell for a manual drag within this sheet: accent wash behind the existing icon
            surf.fill_round(RECT { left: bx, top: by, right: bx + bcw, bottom: by + bch }, desk_icons::argb((body_a / 3).max(36), c.accent), sc(4));
        }
        let (x, y, cw, ch) = drawn_slot(k, true);
        if y + ch <= body.top || y >= body.bottom || ch <= 0 { is_dir[k] = false; continue; }
        let is_floating = floating_pos(k).is_some();
        if selected.contains(&k) && !is_floating {
            // while dragging, dim the selection as feedback that it is picked up (for reorder or desktop release)
            let fill = if releasing { desk_icons::argb(fence_drag_alpha(body_a), sel_fill) } else { desk_icons::argb(fence_selection_alpha(body_a), sel_fill) };
            surf.fill_round(RECT { left: x, top: y, right: x + cw, bottom: y + ch }, fill, sc(4));
        }
        if is_floating {
            // subtle lift shadow under the icon following the pointer
            surf.fill_round(RECT { left: x + sc(2), top: y + sc(3), right: x + cw + sc(2), bottom: y + ch + sc(3) }, desk_icons::argb(fence_drag_alpha(body_a), c.accent), sc(6));
        }
        let (path, dir) = item_path_and_kind(sh, name);
        let key = path.to_string_lossy().into_owned();
        let mut idx = ICONS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(-1);
        if idx < 0 {
            let mut fi: SHFILEINFOW = std::mem::zeroed();
            if SHGetFileInfoW(w(&key).as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON) != 0 && fi.iIcon >= 0 {
                let mut m = ICONS.lock().unwrap_or_else(|e| e.into_inner());
                if m.len() > 1024 { m.clear(); }
                m.push((key.clone(), fi.iIcon));
                idx = fi.iIcon;
            }
        }
        is_dir[k] = dir;
        let (ix, iy, ipx) = if big { let px = sc(sh.px()); (x + (cw - px) / 2, y + sc(4), px) } else { (x + sc(3), y + (sc(ROW) - sc(16)) / 2, sc(16)) };
        if idx >= 0 {
            // Draw the cached high-DPI GpBitmap directly. The old HICON round-trip (GpBitmap -> GDI HICON -> GpBitmap
            // through GdipCreateBitmapFromHICON) dropped most of a shell-provided RGBA icon's pixels; Notepad--'s
            // blue document icon became only its thin outline. This is the same cached bitmap the desktop paints.
            let gp = desk_icons::ensure_cached(idx, ipx);
            if !gp.is_null() {
                if let Some(sc_) = Scratch::new(ipx, ipx) {
                    draw_cached_icon_gp(sc_.dc, gp, ipx);
                    let px = sc_.pixels();
                    drop(sc_);
                    let shadow = icon_shadow_pixels(&px, c.dark);
                    let step = sc(1).max(1);
                    if c.dark {
                        for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] { surf.over(&shadow, ipx, ipx, ix + dx, iy + dy); }
                    } else {
                        surf.over(&shadow, ipx, ipx, ix + step, iy + step);
                    }
                    surf.over(&px, ipx, ipx, ix, iy);
                }
            }
        }
        let label = crate::shown_name(name, true, is_dir[k]);
        if big {
            // Selected icon captions are deferred to a topmost pass after every icon is drawn.
            if !selected.contains(&k) {
                let label_w = desk_alpha::label_max_width(ipx, cw);
                let left = x + (cw - label_w) / 2;
                let tr = RECT { left, top: y + sc(4) + ipx, right: left + label_w, bottom: y + ch };
                wrapped_text_at(&mut surf, &label, tr, c.text, MAX_ICON_LABEL_LINES);
            }
        } else {
            let tr = RECT { left: x + sc(24), top: y, right: x + cw - sc(2), bottom: y + ch };
            text_at(&mut surf, &label, tr, c.text, true);
        }
    }
    // Selected icon captions are drawn last, with no line limit or ellipsis, so the full name may extend past its
    // cell and cover icons below. Draw lower rows first and upper rows last: an upper expanded label stays on top.
    if big && n > 0 {
        let mut expanded: Vec<usize> = selected.iter().copied().filter(|&k| k < n).collect();
        expanded.sort_unstable();
        expanded.dedup();
        let icon_px = sc(sh.px());
        for k in expanded.into_iter().rev() {
            let Some(name) = sh.items.get(k) else { continue };
            let (x, y, cw, ch) = drawn_slot(k, true);
            if y + ch <= body.top || y >= body.bottom { continue; }
            let label_w = desk_alpha::label_max_width(icon_px, cw);
            let left = x + (cw - label_w) / 2;
            let tr = RECT { left, top: y + sc(4) + icon_px, right: left + label_w, bottom: y + ch };
            wrapped_text_at(&mut surf, &crate::shown_name(name, true, is_dir[k]), tr, c.text, usize::MAX);
        }
    }
    if n == 0 && body.bottom > body.top + sc(4) {
        let hint = if sh.dir().is_some() {
            t!("Папка пуста или недоступна", "Folder is empty or unavailable", ja: "フォルダーが空か利用できません", pt: "A pasta está vazia ou indisponível", zh: "文件夹为空或无法访问", es: "La carpeta está vacía o no está disponible", de: "Ordner ist leer oder nicht verfügbar", fr: "Dossier vide ou indisponible", tr: "Klasör boş veya kullanılamıyor", tw: "資料夾是空的或無法存取", ko: "폴더가 비어 있거나 사용할 수 없음", pl: "Folder jest pusty lub niedostępny")
        } else {
            t!("Перетащите сюда значки с рабочего стола", "Drop desktop icons here", ja: "デスクトップのアイコンをここへ", pt: "Solte ícones aqui", zh: "把桌面图标拖进来", es: "Arrastra iconos aquí", de: "Symbole hier ablegen", fr: "Déposez des icônes ici", tr: "Simgeleri buraya bırak", tw: "把桌面圖示拖進來", ko: "아이콘을 여기에 끌어놓기", pl: "Upuść tu ikony z pulpitu")
        };
        let tr = RECT { left: body.left + PAD, top: body.top + PAD, right: body.right - PAD, bottom: body.bottom - PAD };
        text_at(&mut surf, hint, tr, c.dim, false);
    }
    // a double-click pulse around the activated item's cell
    if let Some(k) = anim_state.pulse_item {
        if anim_state.pulse_t < 1.0 && k < n {
            let (x, y, cw, ch) = slot_of(sh.view, sh.scale, k);
            pulse_ring(&mut surf, RECT { left: x, top: y, right: x + cw, bottom: y + ch }, anim_state.pulse_t, c.accent);
        }
    }
    // scroll bar on the right edge of the body while the active sheet overflows
    if let Some((track, thumb, _)) = scrollbar_rects(body, content_height(sh, body), scroll) {
        let rad = ((track.right - track.left) / 2).max(1);
        surf.fill_round(track, desk_icons::argb((body_a / 2).max(30), c.line), rad);
        surf.fill_round(thumb, desk_icons::argb(225, c.dim), rad);
    }
    // Rubber-band outline and translucent accent fill are drawn last, above icons and labels.
    if let Some(m) = marquee {
        let r = RECT { left: m.start.x.min(m.current.x), top: m.start.y.min(m.current.y), right: m.start.x.max(m.current.x), bottom: m.start.y.max(m.current.y) };
        if r.right > r.left && r.bottom > r.top {
            let edge = sc(1).max(1);
            surf.fill_round(r, desk_icons::argb((body_a / 5).max(28), c.accent), 0);
            let stroke = desk_icons::argb(255, c.accent);
            surf.fill_round(RECT { right: r.right, bottom: r.top + edge, ..r }, stroke, 0);
            surf.fill_round(RECT { top: r.bottom - edge, ..r }, stroke, 0);
            surf.fill_round(RECT { right: r.left + edge, ..r }, stroke, 0);
            surf.fill_round(RECT { left: r.right - edge, ..r }, stroke, 0);
        }
    }
    surf.clip = None;
    surf.premultiply();
    // the surface goes up through a DIB section the window shows as a whole
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = wd;
    bmi.bmiHeader.biHeight = -ht;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    let bmp = CreateDIBSection(ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() { return; }
    std::ptr::copy_nonoverlapping(surf.px.as_ptr(), bits as *mut u32, surf.px.len());
    let screen = GetDC(ptr::null_mut());
    let mdc = CreateCompatibleDC(screen);
    ReleaseDC(ptr::null_mut(), screen);
    let old_bmp = SelectObject(mdc, bmp);
    let size = SIZE { cx: wd, cy: ht };
    let pt_src = POINT { x: 0, y: 0 };
    GetWindowRect(h, &mut rc);
    let mut pt_dst = POINT { x: rc.left, y: rc.top };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    #[allow(clippy::unnecessary_mut_passed)] // windows-sys declares *mut POINT / *mut SIZE here
    UpdateLayeredWindow(h, ptr::null_mut(), &mut pt_dst, &size, mdc, &pt_src, 0, &blend, ULW_ALPHA);
    SelectObject(mdc, old_bmp);
    DeleteDC(mdc);
    DeleteObject(bmp);
    }
}