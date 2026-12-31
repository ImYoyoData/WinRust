use super::*;

// ---------- vertical scrolling inside a fence, and tab-strip scrolling ----------

/// The wheel step in DIP (about three list rows), and one keyboard line step in DIP.
const WHEEL_STEP: i32 = 60;
const LINE_STEP: i32 = 28;

/// Pure: the scrollable content height inside `body` (the area left of any side tabs), including its padding.
pub(crate) fn content_height(sheet: &Sheet, body: RECT) -> i32 {
    let n = sheet.items.len() as i32;
    let w = (body.right - body.left).max(0);
    match sheet.view {
        View::Icons => {
            let (_, cw, ch) = crate::desk_metrics::desktop_metrics(sheet.scale);
            let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
            let cols = (((w - PAD * 2).max(0)) / cw).max(1);
            let rows = (n + cols - 1) / cols;
            rows * ch + PAD * 2
        }
        View::List => n * sc(ROW) + PAD * 2,
    }
}

/// Pure: the largest scroll offset that still keeps the last row in view.
pub(crate) fn max_scroll(sheet: &Sheet, body: RECT) -> i32 {
    let view_h = (body.bottom - body.top).max(0);
    (content_height(sheet, body) - view_h).max(0)
}

/// Pure: wheel notches from the accumulated wheel rest, like the folder view's own wheel accumulator.
pub(crate) fn wheel_notches(rest: i32, delta: i32) -> (i32, i32) {
    let sum = if rest.signum() == delta.signum() { rest + delta } else { delta };
    (sum / 120, sum % 120)
}

/// Pure: scroll offset after `notches` of the wheel (positive = wheel forward / away from the user = scroll up;
/// negative = wheel toward the user = scroll down, which increases the offset).
pub(crate) fn scroll_after_wheel(scroll: i32, notches: i32, max: i32) -> i32 {
    (scroll - notches * sc(WHEEL_STEP)).clamp(0, max)
}

/// Pure: scroll offset after a keyboard step. `vk` is a virtual key; only the scrolling keys answer.
pub(crate) fn scroll_after_key(scroll: i32, vk: u16, max: i32) -> Option<i32> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let page = (sc(ROW) * 8).max(sc(LINE_STEP) * 3);
    let line = (sc(ROW)).max(sc(LINE_STEP) / 2);
    let next = match vk {
        VK_UP => scroll - line,
        VK_DOWN => scroll + line,
        VK_PRIOR => scroll - page,
        VK_NEXT => scroll + page,
        VK_HOME => 0,
        VK_END => max,
        _ => return None,
    };
    Some(next.clamp(0, max))
}

/// Pure: the vertical thumb inside a track of length `track_len`; returns (offset from track start, thumb length).
/// A zero range has no scrollbar. The thumb keeps a readable minimum length and moves linearly with `scroll`.
pub(crate) fn thumb_geometry(track_len: i32, view_len: i32, content_len: i32, scroll: i32) -> Option<(i32, i32)> {
    if track_len <= 0 || content_len <= view_len || view_len <= 0 { return None; }
    let frac = (view_len as f32 / content_len as f32).clamp(0.0, 1.0);
    let min_thumb = sc(24).max(1).min(track_len);
    let len = ((track_len as f32) * frac).round() as i32;
    let len = len.clamp(min_thumb, track_len);
    let span = track_len - len;
    let max_scroll = (content_len - view_len).max(1);
    let pos = (scroll.clamp(0, max_scroll) as f32 / max_scroll as f32 * span as f32).round() as i32;
    Some((pos.clamp(0, span), len))
}

/// The scrollbar track and thumb in client pixels for the active body, or None when everything fits.
/// The track is the full body height minus a small bottom/top inset; the hit band is widened for the mouse.
pub(crate) fn scrollbar_rects(body: RECT, content_h: i32, scroll: i32) -> Option<(RECT, RECT, RECT)> {
    let top = body.top + sc(2);
    let bottom = body.bottom - sc(2);
    let track_len = (bottom - top).max(0);
    let view_len = (body.bottom - body.top).max(0);
    let (off, len) = thumb_geometry(track_len, view_len, content_h, scroll)?;
    let bar_w = sc(4).max(2);
    let right = body.right - sc(2);
    let left = right - bar_w;
    let track = RECT { left, top, right, bottom };
    let thumb = RECT { left, top: top + off, right, bottom: top + off + len };
    let hit = RECT { left: left - sc(4), top, right: right + sc(2), bottom };
    Some((track, thumb, hit))
}

/// Pure: clamped scroll offset for the current fence width, stored height, tab position and active sheet.
pub(crate) fn clamp_scroll(scroll: i32, sheet: Option<&Sheet>, w: i32, h: i32, pos: TabPos) -> i32 {
    let body = body_rect(w, h, pos);
    let max = sheet.map_or(0, |s| max_scroll(s, body));
    scroll.clamp(0, max)
}

/// Drops/updates the stored scroll for a fence after a size, sheet or item change, and returns the new value.
pub(crate) fn sync_fence_scroll(f: &Fence, w: i32, h: i32) -> i32 {
    let cur = f.scroll.get();
    let next = clamp_scroll(cur, f.sheets.get(f.active), w, h, f.tab_pos);
    if next != cur { f.scroll.set(next); }
    next
}

/// Wheel over the fence at client point `pt`: the tab strip scrolls its tabs when they overflow (horizontally for
/// Top/Bottom, vertically for Left/Right); the body scrolls its items. Returns true when the message was consumed
/// (so the desktop does not scroll behind the fence).
pub(crate) unsafe fn wheel_at(h: HWND, i: usize, pt: POINT, delta: i32) -> bool {
    unsafe {
        let mut changed = false;
        let mut consumed = false;
        {
            let Ok(fences) = FENCES.lock() else { return false };
            let Some(f) = fences.get(i) else { return false };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            let (w, ht) = (rc.right, rc.bottom);
            let layout = fence_layout(w, ht, f.sheets.len(), f.tab_scroll.get(), f.tab_pos);
            let in_rect = |r: RECT, p: POINT| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
            if in_rect(layout.strip, pt) {
                consumed = true;
                if layout.max_scroll > 0 && delta != 0 {
                    let notches = delta / 120;
                    let stride = if layout.horizontal { layout.tab_w } else { layout.tab_h } + sc(TAB_GAP);
                    let next = (layout.scroll - notches * stride).clamp(0, layout.max_scroll);
                    if next != f.tab_scroll.get() { f.tab_scroll.set(next); changed = true; }
                }
            } else if in_rect(layout.body, pt) {
                let max = max_scroll_of(f, w, ht);
                if max > 0 {
                    consumed = true;
                    let (notches, rest) = wheel_notches(f.wheel_rest.get(), delta);
                    f.wheel_rest.set(rest);
                    if notches != 0 {
                        let next = scroll_after_wheel(f.scroll.get(), notches, max);
                        if next != f.scroll.get() { f.scroll.set(next); changed = true; }
                    }
                }
            }
        }
        if changed { InvalidateRect(h, ptr::null(), 0); }
        consumed
    }
}

pub(crate) fn max_scroll_of(f: &Fence, w: i32, h: i32) -> i32 {
    let body = body_rect(w, h, f.tab_pos);
    f.sheets.get(f.active).map_or(0, |s| max_scroll(s, body))
}

/// Routes a desktop-loop wheel message to the fence under the pointer (when that fence is the top window there).
/// This makes the wheel work over an unfocused fence while the desktop owns the keyboard focus.
pub(crate) unsafe fn handle_wheel_message(msg: &MSG) -> bool {
    unsafe {
        if !desk() { return false; }
        let vertical = match msg.message {
            WM_MOUSEWHEEL => true,
            WM_MOUSEHWHEEL => false,
            _ => return false,
        };
        let x = msg.lParam as i16 as i32;
        let y = (msg.lParam >> 16) as i16 as i32;
        let screen = POINT { x, y };
        let hit = WindowFromPoint(screen);
        if hit.is_null() { return false; }
        let root = GetAncestor(hit, GA_ROOT);
        let Some(i) = FENCES.lock().ok().and_then(|f| f.iter().position(|f| f.hwnd.get() as HWND == root)) else { return false };
        let hw = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.hwnd.get())).unwrap_or(0);
        if hw == 0 { return false; }
        let h = hw as HWND;
        let mut pt = screen;
        ScreenToClient(h, &mut pt);
        let raw = ((msg.wParam >> 16) & 0xFFFF) as i16 as i32;
        // horizontal wheel: send it to the tab strip when the pointer is over the tabs
        if !vertical {
            let mut changed = false;
            {
                let Ok(fences) = FENCES.lock() else { return false };
                let Some(f) = fences.get(i) else { return false };
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(h, &mut rc);
                let layout = fence_layout(rc.right, rc.bottom, f.sheets.len(), f.tab_scroll.get(), f.tab_pos);
                let in_strip = pt.x >= layout.strip.left && pt.x < layout.strip.right && pt.y >= layout.strip.top && pt.y < layout.strip.bottom;
                if in_strip && layout.max_scroll > 0 && raw != 0 {
                    let stride = if layout.horizontal { layout.tab_w } else { layout.tab_h } + sc(TAB_GAP);
                    let next = (layout.scroll + (raw * stride) / 120).clamp(0, layout.max_scroll);
                    if next != f.tab_scroll.get() { f.tab_scroll.set(next); changed = true; }
                }
            }
            if changed { InvalidateRect(h, ptr::null(), 0); }
            return changed;
        }
        wheel_at(h, i, pt, raw)
    }
}

// ---------- scrollbar drag ----------

static SCROLL_DRAG: std::sync::Mutex<Option<(usize, i32)>> = std::sync::Mutex::new(None); // (fence, pointer offset inside the thumb)

/// Starts a scrollbar interaction at client point `pt` if it lies on the active fence's scroll bar.
pub(crate) unsafe fn begin_scroll_drag(h: HWND, i: usize, pt: POINT) -> bool {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(h, &mut rc); }
    let (offset, jump) = {
        let Ok(fences) = FENCES.lock() else { return false };
        let Some(f) = fences.get(i) else { return false };
        let body = body_rect(rc.right, rc.bottom, f.tab_pos);
        let content = f.sheets.get(f.active).map_or(0, |s| content_height(s, body));
        let max = max_scroll_of(f, rc.right, rc.bottom);
        let Some((track, thumb, hit)) = scrollbar_rects(body, content, f.scroll.get()) else { return false };
        if pt.x < hit.left || pt.x >= hit.right || pt.y < hit.top || pt.y >= hit.bottom { return false; }
        let thumb_h = (thumb.bottom - thumb.top).max(1);
        if pt.y >= thumb.top && pt.y < thumb.bottom {
            (pt.y - thumb.top, None)
        } else {
            // a click on the track jumps the thumb to the pointer (centred on it)
            let track_h = (track.bottom - track.top).max(0);
            let span = (track_h - thumb_h).max(1);
            let rel = (pt.y - track.top - thumb_h / 2).clamp(0, span);
            let next = if max > 0 { (rel as f32 * max as f32 / span as f32).round() as i32 } else { 0 };
            (thumb_h / 2, Some(next.clamp(0, max)))
        }
    };
    let mut changed = false;
    if let Some(next) = jump {
        if let Ok(fences) = FENCES.lock() {
            if let Some(f) = fences.get(i) {
                if next != f.scroll.get() { f.scroll.set(next); changed = true; }
            }
        }
    }
    *SCROLL_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some((i, offset));
    if changed { unsafe { InvalidateRect(h, ptr::null(), 0); } }
    true
}

/// Continues a scrollbar drag for `i` with the pointer at client y `pt_y`.
pub(crate) unsafe fn update_scroll_drag(h: HWND, i: usize, pt_y: i32) -> bool {
    let Some(offset) = SCROLL_DRAG.lock().unwrap_or_else(|e| e.into_inner()).filter(|&(k, _)| k == i).map(|(_, o)| o) else { return false };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(h, &mut rc); }
    let mut changed = false;
    {
        let Ok(fences) = FENCES.lock() else { return true };
        let Some(f) = fences.get(i) else { return true };
        let body = body_rect(rc.right, rc.bottom, f.tab_pos);
        let content = f.sheets.get(f.active).map_or(0, |s| content_height(s, body));
        let max = max_scroll_of(f, rc.right, rc.bottom);
        let Some((track, thumb, _)) = scrollbar_rects(body, content, f.scroll.get()) else { return true };
        let thumb_h = (thumb.bottom - thumb.top).max(1);
        let track_h = (track.bottom - track.top).max(0);
        let span = (track_h - thumb_h).max(1);
        let thumb_top = (pt_y - offset).clamp(track.top, track.top + span);
        let rel = thumb_top - track.top;
        let next = if max > 0 { (rel as f32 * max as f32 / span as f32).round() as i32 } else { 0 };
        let next = next.clamp(0, max);
        if next != f.scroll.get() { f.scroll.set(next); changed = true; }
    }
    if changed { unsafe { InvalidateRect(h, ptr::null(), 0); } }
    true
}

pub(crate) fn end_scroll_drag() -> bool { SCROLL_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() }
pub(crate) fn scroll_drag_active() -> bool { SCROLL_DRAG.lock().unwrap_or_else(|e| e.into_inner()).is_some() }
