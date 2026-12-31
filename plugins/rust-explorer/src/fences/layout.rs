use super::*;

// ---------- layout ----------

/// A wide body for legacy layout-only test helpers (height is irrelevant for x/hit tests).
#[cfg(test)]
fn test_body(w: i32) -> RECT { body_rect(w, 100_000, TabPos::Top) }

/// The place of item `i` of the sheet shown at `w` wide, icons view: (x, y, cell_w, cell_h) of its cell. The cell
/// follows the desktop's own icon cell for the sheet's preset, stretched across the full body width so no blank
/// column of space is left on the right; a fence spaces its icons like the desktop does.
#[cfg(test)]
pub(crate) fn icon_slot(i: usize, w: i32, scale: u32) -> (i32, i32, i32, i32) { icon_slot_scroll(i, test_body(w), scale, 0) }

/// The cell of item `i` inside `body` (relative to fence client coordinates), shifted up by `scroll` pixels.
pub(crate) fn icon_slot_scroll(i: usize, body: RECT, scale: u32, scroll: i32) -> (i32, i32, i32, i32) {
    let (_, cw, ch) = crate::desk_metrics::desktop_metrics(scale);
    let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
    let avail = (body.right - body.left - PAD * 2).max(1);
    let cols = (avail / cw).max(1);
    let cell_w = (avail / cols).max(cw);
    let x = body.left + PAD + (i as i32 % cols) * cell_w;
    let y = body.top + PAD + (i as i32 / cols) * ch - scroll;
    (x, y, cell_w, ch)
}

/// The row of item `i` of the sheet, list view: its y and height.
#[cfg(test)]
pub(crate) fn list_slot(i: usize) -> (i32, i32) { list_slot_scroll(i, test_body(400), 0) }

/// The same list row inside `body`, shifted up by `scroll` client pixels.
pub(crate) fn list_slot_scroll(i: usize, body: RECT, scroll: i32) -> (i32, i32) { (body.top + PAD + i as i32 * sc(ROW) - scroll, sc(ROW)) }

/// Top-left pixel of item `k` (icons or list) inside `body` at scroll offset, used by the live reorder animation.
pub(crate) fn item_slot_xy(sh: &Sheet, body: RECT, scroll: i32, k: usize) -> (i32, i32) {
    match sh.view {
        View::Icons => { let (x, y, ..) = icon_slot_scroll(k, body, sh.scale, scroll); (x, y) }
        View::List => { let (y, _) = list_slot_scroll(k, body, scroll); (body.left + PAD, y) }
    }
}

/// The non-client code for a borderless fence: each side resizes only along its own axis, only a corner is diagonal,
/// and everything else (the tabs' blank title-bar area included) stays client area for the fence's own handling.
/// `screen` is the cursor position from WM_NCHITTEST and `origin` the client area's screen origin.
pub(crate) fn fence_hit_test(screen: POINT, origin: POINT, w: i32, h: i32, edge: i32) -> u32 {
    let x = screen.x - origin.x;
    let y = screen.y - origin.y;
    let (left, right) = (x < edge, x >= w - edge);
    let (top, bottom) = (y < edge, y >= h - edge);
    match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

/// Widens a fence whose width no longer fits its title controls (a narrow saved width or a new sheet). The stored
/// width follows the window at once, while the collapsed display height stays animated through `apply_geometry`.
pub(crate) fn fit_min_width(h: HWND, i: usize) {
    let grown = FENCES.lock().ok().and_then(|mut f| {
        let f = f.get_mut(i)?;
        if f.locked { return None; }
        let w = crate::ui::at_dpi_of(h, || min_fence_width_at(f.tab_pos));
        if f.w >= w { return None; }
        f.w = w;
        f.h = f.h.max(crate::ui::at_dpi_of(h, || min_fence_height_at(f.tab_pos)));
        Some(())
    });
    if grown.is_some() { apply_geometry(h, i); }
}

/// The narrowest fence height that keeps its header row, tab row when horizontal, plus a small body.
pub(crate) fn min_fence_height() -> i32 { title_h() + PAD * 2 }
pub(crate) fn min_fence_height_at(pos: TabPos) -> i32 {
    title_h() + if matches!(pos, TabPos::Top | TabPos::Bottom) { tab_row_h() } else { 0 } + PAD * 2
}

/// Keeps the stored size in step with the window on every WM_SIZE, not only at the end of a system resize: a
/// missed WM_EXITSIZEMOVE left f.w stale, the double click hit-tested another cell, and fit_min_width then snapped
/// the fence to its minimum width. Programmatic fold/animation sizing and collapsed windows are ignored: their
/// geometry is runtime only and the stored height stays the expanded one.
pub(crate) fn note_size(h: HWND, i: usize, wp: WPARAM, lp: LPARAM) {
    if in_geometry() { return; }
    let (w, ht) = (lp as u16 as i32, (lp >> 16) as u16 as i32);
    if wp != SIZE_RESTORED as usize || w <= 0 || ht <= 0 { return; }
    let (mut clamped_scroll, mut tab_scroll_changed) = (false, false);
    if let Ok(mut f) = FENCES.lock() {
        if let Some(f) = f.get_mut(i) {
            if f.hwnd.get() != h as isize || f.collapsed { return; }
            f.w = w; f.h = ht;
            let scroll_before = f.scroll.get();
            let _ = sync_fence_scroll(f, w, ht);
            clamped_scroll = f.scroll.get() != scroll_before;
            let tab_before = f.tab_scroll.get();
            let next = ensure_active_visible(w, ht, f.sheets.len(), f.active, tab_before, f.tab_pos);
            if next != tab_before { f.tab_scroll.set(next); tab_scroll_changed = true; }
        }
    }
    let _ = (clamped_scroll, tab_scroll_changed);
}

/// The system move/resize (WM_NCHITTEST's HT edges) ended: keep the new place and size, and persist them.
pub(crate) fn exit_size_move(h: HWND, i: usize) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h, &mut rc); }
    if let Ok(mut f) = FENCES.lock() {
        if let Some(f) = f.get_mut(i) {
            if f.locked || f.collapsed { return; }
            f.x = rc.left; f.y = rc.top; f.w = rc.right - rc.left; f.h = (rc.bottom - rc.top).max(min_fence_height_at(f.tab_pos));
            let _ = sync_fence_scroll(f, f.w, f.h);
        }
    }
    save();
}

/// A tab click becomes a drag only after the system's drag threshold; smaller jitter stays a click.
pub(crate) fn drag_passed(dx: i32, dy: i32, threshold_x: i32, threshold_y: i32) -> bool {
    dx.abs() > threshold_x || dy.abs() > threshold_y
}

/// The final index of a reorder from `from` when the pointer showed insertion slot `slot` among the original tabs.
/// None means it would land where it already is (a click or a wiggle beside the same tab).
pub(crate) fn reorder_index(from: usize, slot: usize) -> Option<usize> {
    let to = if slot > from { slot - 1 } else { slot };
    (to != from).then_some(to)
}

/// Moves one sheet into `dst_f` at final index `at`, or reorders it when source and destination are the same fence.
/// Cross-fence moves follow the active tab to the dropped sheet; the source activates its neighbour at the gap, and
/// an emptied source fence is removed (its window handle is returned for the caller to destroy). None = no-op.
pub(crate) fn move_sheet(fences: &mut Vec<Fence>, src_f: usize, src_s: usize, dst_f: usize, at: usize) -> Option<SheetMove> {
    if src_f >= fences.len() || dst_f >= fences.len() || src_s >= fences[src_f].sheets.len() { return None; }
    if src_f == dst_f {
        let n = fences[src_f].sheets.len();
        if at >= n || at == src_s { return None; }
        let sheet = fences[src_f].sheets.remove(src_s);
        let f = &mut fences[src_f];
        f.sheets.insert(at, sheet);
        f.active = at;
        f.sel.borrow_mut().clear();
        f.scroll.set(0);
        return Some(SheetMove { target: src_f, at, removed_hwnd: 0 });
    }
    if fences[dst_f].sheets.len() >= MAX_SHEETS { return None; }
    let at = at.min(fences[dst_f].sheets.len());
    let sheet = fences[src_f].sheets.remove(src_s);
    if fences[src_f].sheets.is_empty() {
        let removed = fences.remove(src_f);
        let target = if dst_f > src_f { dst_f - 1 } else { dst_f };
        let f = &mut fences[target];
        f.sheets.insert(at, sheet);
        f.active = at;
        f.sel.borrow_mut().clear();
        f.scroll.set(0);
        Some(SheetMove { target, at, removed_hwnd: removed.hwnd.get() })
    } else {
        let src = &mut fences[src_f];
        src.active = src_s.min(src.sheets.len() - 1);
        src.sel.borrow_mut().clear();
        src.scroll.set(0);
        let dst = &mut fences[dst_f];
        dst.sheets.insert(at, sheet);
        dst.active = at;
        dst.sel.borrow_mut().clear();
        dst.scroll.set(0);
        Some(SheetMove { target: dst_f, at, removed_hwnd: 0 })
    }
}

/// Appends every sheet of `src_f` to `dst_f` for a whole-fence merge. The capacity check happens before anything is
/// taken: if the combined fence would exceed `MAX_SHEETS`, both fences stay byte-for-byte unchanged and false is
/// returned. On success the source is left without sheets for the caller to destroy; the target activates the last
/// appended sheet.
pub(crate) fn merge_all_sheets(fences: &mut [Fence], src_f: usize, dst_f: usize) -> bool {
    if src_f == dst_f || src_f >= fences.len() || dst_f >= fences.len() { return false; }
    let (Some(total), false) = (fences[src_f].sheets.len().checked_add(fences[dst_f].sheets.len()), fences[src_f].sheets.is_empty()) else { return false; };
    if total > MAX_SHEETS { return false; }
    let moved = {
        let src = &mut fences[src_f];
        src.active = 0;
        src.sel.borrow_mut().clear();
        std::mem::take(&mut src.sheets)
    };
    let dst = &mut fences[dst_f];
    dst.sheets.extend(moved);
    dst.active = dst.sheets.len() - 1;
    dst.sel.borrow_mut().clear();
    dst.scroll.set(0);
    true
}

/// Takes sheet `src_s` out of `src_f` into a new one-sheet fence at the given rectangle (the last entry of `fences`).
/// The source stays on the neighbour that took the gap; a single-sheet fence cannot be torn further. None = unchanged.
pub(crate) fn detach_sheet_at(fences: &mut Vec<Fence>, src_f: usize, src_s: usize, x: i32, y: i32, w: i32, h: i32) -> Option<usize> {
    let src = fences.get_mut(src_f)?;
    if src.sheets.len() <= 1 || src_s >= src.sheets.len() { return None; }
    let sheet = src.sheets.remove(src_s);
    src.active = src_s.min(src.sheets.len() - 1);
    src.sel.borrow_mut().clear();
    src.scroll.set(0);
    fences.push(Fence::new(vec![sheet], 0, x, y, w, h));
    Some(fences.len() - 1)
}

/// Places a fence torn off at the pointer fully inside the desktop rectangle, keeping the grabbed tab under it.
pub(crate) fn detached_position(want_x: i32, want_y: i32, w: i32, h: i32, left: i32, top: i32, right: i32, bottom: i32) -> (i32, i32) {
    (want_x.clamp(left, (right - w).max(left)), want_y.clamp(top, (bottom - h).max(top)))
}

/// Estimates the rendered pixel width of a single-line item label for hit-testing without needing a DC.
fn approx_label_width(label: &str) -> i32 {
    let units: i32 = label.chars().map(|c| if c.is_ascii() { 7 } else { 13 }).sum();
    sc((units + 12).max(24))
}

/// The item under a client point, icons or list view, or None on the background. `n` items are laid out.
/// Hit-testing is tightened to the actual icon + label bounds so clicking or right-clicking blank space inside a cell
/// or past the end of a list label targets the fence background rather than an adjacent file.
#[cfg(test)]
pub(crate) fn item_at(pt: POINT, sh: &Sheet, w: i32, n: usize) -> Option<usize> { item_at_scroll(pt, sh, test_body(w), n, 0) }

/// The same, inside `body`, with the active sheet scrolled up by `scroll` pixels. Nothing outside the body is hit.
pub(crate) fn item_at_scroll(pt: POINT, sh: &Sheet, body: RECT, n: usize, scroll: i32) -> Option<usize> {
    if pt.x < body.left || pt.x >= body.right || pt.y < body.top || pt.y >= body.bottom { return None; }
    let count = n.min(sh.items.len());
    for i in 0..count {
        match sh.view {
            View::Icons => {
                let (x, y, cw, ch) = icon_slot_scroll(i, body, sh.scale, scroll);
                if pt.x < x || pt.x >= x + cw || pt.y < y || pt.y >= y + ch { continue; }
                let ipx = sc(sh.px());
                let pad = sc(4);
                let ix = x + (cw - ipx) / 2;
                let iy = y + sc(4);
                if pt.x >= ix - pad && pt.x < ix + ipx + pad && pt.y >= iy - pad && pt.y < iy + ipx + pad {
                    return Some(i);
                }
                let label = crate::shown_name(&sh.items[i], true, item_path_and_kind(sh, &sh.items[i]).1);
                let max_lw = desk_alpha::label_max_width(ipx, cw).max(ipx);
                let est_w = approx_label_width(&label);
                let lines = if est_w > max_lw { 2 } else { 1 };
                let lw = est_w.min(max_lw);
                let lx = x + (cw - lw) / 2;
                let ly_area = iy + ipx;
                let avail_h = (y + ch - ly_area).max(sc(16));
                let block_h = (lines * sc(17)).min(avail_h);
                let ly = if block_h < avail_h { ly_area + (avail_h - block_h) / 2 } else { ly_area };
                let vpad = sc(2);
                if pt.x >= lx && pt.x < lx + lw && pt.y >= ly - vpad && pt.y < ly + block_h + vpad {
                    return Some(i);
                }
            }
            View::List => {
                let (ly, ch) = list_slot_scroll(i, body, scroll);
                let (x, cw) = (body.left + PAD, body.right - body.left - PAD * 2);
                if pt.y < ly || pt.y >= ly + ch { continue; }
                let label = crate::shown_name(&sh.items[i], true, item_path_and_kind(sh, &sh.items[i]).1);
                let hit_w = (sc(24) + approx_label_width(&label)).min(cw);
                if pt.x >= x && pt.x < x + hit_w { return Some(i); }
            }
        }
    }
    None
}

/// Items whose laid-out cell intersects the rectangle dragged from `start` to `end` in fence-client pixels. The
/// rectangle is normalized, so dragging in any direction works; an empty or one-dimensional drag selects nothing.
#[cfg(test)]
pub(crate) fn marquee_hits(sheet: &Sheet, client_width: i32, start: POINT, end: POINT) -> Vec<usize> {
    marquee_hits_scroll(sheet, test_body(client_width), start, end, 0)
}

/// The same, inside `body` and taking the active vertical scroll offset.
pub(crate) fn marquee_hits_scroll(sheet: &Sheet, body: RECT, start: POINT, end: POINT, scroll: i32) -> Vec<usize> {
    let (l, r) = (start.x.min(end.x), start.x.max(end.x));
    let (t, b) = (start.y.min(end.y), start.y.max(end.y));
    if l == r || t == b { return vec![]; }
    let mut hits = vec![];
    for k in 0..sheet.items.len() {
        let (x, y, cw, ch) = match sheet.view {
            View::Icons => icon_slot_scroll(k, body, sheet.scale, scroll),
            View::List => (body.left + PAD, list_slot_scroll(k, body, scroll).0, body.right - body.left - PAD * 2, list_slot_scroll(k, body, scroll).1),
        };
        if x < r && x + cw > l && y < b && y + ch > t { hits.push(k); }
    }
    hits
}

/// The final cell index a dragged icon targets at client point `pt` in the active sheet. Icons view maps the floor
/// grid cell (including empty trailing cells, clamped to the last occupied index); list view maps the row. The title
/// strip is not a drop target. None when the sheet is empty or the pointer is above the items.
#[cfg(test)]
pub(crate) fn item_drop_index(sheet: &Sheet, client_width: i32, pt: POINT, n: usize) -> Option<usize> {
    item_drop_index_scroll(sheet, test_body(client_width), pt, n, 0)
}

/// The same, inside `body` and taking the active vertical scroll offset.
pub(crate) fn item_drop_index_scroll(sheet: &Sheet, body: RECT, pt: POINT, n: usize, scroll: i32) -> Option<usize> {
    if n == 0 || pt.x < body.left || pt.x >= body.right || pt.y < body.top || pt.y >= body.bottom { return None; }
    if scroll == 0 && pt.y < body.top + PAD { return None; }
    let raw = match sheet.view {
        View::Icons => {
            let (_, cw, ch) = crate::desk_metrics::desktop_metrics(sheet.scale);
            let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
            let avail = (body.right - body.left - PAD * 2).max(1);
            let cols = (avail / cw).max(1);
            let cell_w = (avail / cols).max(cw);
            let col = ((pt.x - (body.left + PAD)).max(0) / cell_w).min(cols - 1);
            let row = ((pt.y - (body.top + PAD) + scroll) / ch).max(0);
            row * cols + col
        }
        View::List => ((pt.y - (body.top + PAD) + scroll).max(0) / sc(ROW).max(1)).max(0),
    };
    Some((raw.max(0) as usize).min(n - 1))
}

/// Moves the selected items (kept in their display order) so the first lands at final index `target`. Removing the
/// selection first shortens the list, so `target` is clamped to the remaining list length. `target` must be an
/// unselected item: dropping onto the dragged selection itself is a no-op. Returns the selection's new indices.
pub(crate) fn reorder_selected_items(items: &mut Vec<String>, selected: &[usize], target: usize) -> Option<Vec<usize>> {
    let mut wanted: Vec<usize> = selected.iter().copied().filter(|&k| k < items.len()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() || target >= items.len() || wanted.contains(&target) { return None; }
    let moved: Vec<String> = wanted.iter().map(|&k| items[k].clone()).collect();
    for &k in wanted.iter().rev() { items.remove(k); }
    let at = target.min(items.len());
    let count = moved.len();
    let tail = items.split_off(at);
    items.extend(moved);
    items.extend(tail);
    Some((at..at + count).collect())
}