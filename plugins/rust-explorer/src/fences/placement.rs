use super::*;

// ---------- multi-monitor placement ----------

/// The work area of every active monitor and the title-bar height at that monitor's DPI.
pub(crate) fn monitors() -> Vec<(RECT, i32)> {
    unsafe extern "system" fn collect(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, lp: LPARAM) -> windows_sys::core::BOOL {
        let out = unsafe { &mut *(lp as *mut Vec<RECT>) };
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 { out.push(mi.rcWork); }
        1
    }
    let mut works: Vec<RECT> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(collect), &mut works as *mut Vec<RECT> as LPARAM); }
    works.into_iter().map(|w| {
        let (cx, cy) = (w.left + (w.right - w.left) / 2, w.top + (w.bottom - w.top) / 2);
        let dpi = crate::ui::dpi_at(cx, cy);
        let th = crate::ui::at_dpi(dpi, title_h);
        (w, th)
    }).collect()
}

fn overlap_area(a: &RECT, b: &RECT) -> i64 {
    let w = (a.right.min(b.right) - a.left.max(b.left)).max(0) as i64;
    let h = (a.bottom.min(b.bottom) - a.top.max(b.top)).max(0) as i64;
    w * h
}

fn dist_to_rect_sq(pt: (i64, i64), r: &RECT) -> i64 {
    let dx = if pt.0 < r.left as i64 { r.left as i64 - pt.0 } else if pt.0 >= r.right as i64 { pt.0 - r.right as i64 + 1 } else { 0 };
    let dy = if pt.1 < r.top as i64 { r.top as i64 - pt.1 } else if pt.1 >= r.bottom as i64 { pt.1 - r.bottom as i64 + 1 } else { 0 };
    dx * dx + dy * dy
}

/// Clamps `(x, y)` so the fence's title bar and, when it fits, its whole rectangle stay inside `work`.
/// If the fence is larger than the monitor, only its top-left/title strip is kept inside.
fn clamp_inside(x: i32, y: i32, fw: i32, fh: i32, title_h: i32, work: RECT) -> (i32, i32) {
    let (ww, wh) = ((work.right - work.left).max(1), (work.bottom - work.top).max(1));
    let keep_w = fw.clamp(1, ww);
    let keep_h = if fh <= wh { fh.max(title_h).min(wh) } else { title_h.min(wh) };
    let max_x = (work.right - keep_w).max(work.left);
    let max_y = (work.bottom - keep_h).max(work.top);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

/// Pure: places a fence stored at virtual-screen `(x, y)` with size `(fw, fh)` inside one of `monitors`
/// `(work_area, title_h)`.
///
/// - A fence whose title bar is already fully visible on any monitor stays exactly where it is (a monitor layout
///   that added a display to the left/top keeps existing coordinates valid).
/// - A fence partly outside a monitor that it intersects is clamped into that monitor's work area, so its tab bar
///   and controls are reachable.
/// - A fence on a monitor that is gone picks the nearest active monitor. With `modulo` the saved coordinate wraps into
///   the monitor's work area instead of stacking every fence of the lost monitor at one edge.
pub(crate) fn place_in_monitors(x: i32, y: i32, fw: i32, fh: i32, monitors: &[(RECT, i32)], modulo: bool) -> (i32, i32) {
    if monitors.is_empty() { return (x, y); }
    let (fw, fh) = (fw.max(1), fh.max(1));
    for (work, th) in monitors {
        let th = (*th).max(1);
        let (ww, wh) = ((work.right - work.left).max(1), (work.bottom - work.top).max(1));
        let inside_w = x >= work.left && (fw > ww || x.saturating_add(fw) <= work.right);
        let inside_h = y >= work.top && (fh > wh || y.saturating_add(fh) <= work.bottom);
        let title_ok = y.saturating_add(th) <= work.bottom;
        if inside_w && inside_h && title_ok { return (x, y); }
    }
    let probe = RECT { left: x, top: y, right: x.saturating_add(fw), bottom: y.saturating_add(fh) };
    let mut best: Option<(&RECT, i32, i64)> = None;
    for (work, th) in monitors {
        let a = overlap_area(work, &probe);
        if a > 0 && best.is_none_or(|b| a > b.2) { best = Some((work, (*th).max(1), a)); }
    }
    if let Some((work, th, _)) = best {
        return clamp_inside(x, y, fw, fh, th, *work);
    }
    let center = ((x as i64) + (fw as i64) / 2, (y as i64) + (fh as i64) / 2);
    let Some(&(work, th)) = monitors.iter().min_by_key(|(w, _)| dist_to_rect_sq(center, w)) else { return (x, y) };
    let th = th.max(1);
    if modulo {
        let (ww, wh) = ((work.right - work.left).max(1), (work.bottom - work.top).max(1));
        let nx = work.left + x.saturating_sub(work.left).rem_euclid(ww);
        let ny = work.top + y.saturating_sub(work.top).rem_euclid(wh);
        clamp_inside(nx, ny, fw, fh, th, work)
    } else {
        clamp_inside(x, y, fw, fh, th, work)
    }
}

/// Re-checks every fence after a display/monitor layout change and moves any fence whose saved rectangle is no longer
/// visible onto an active monitor, persisting the new place. Locked fences move too: a lock must not strand them
/// outside every screen.
pub(crate) fn reconcile_monitors() {
    let mons = monitors();
    if mons.is_empty() { return; }
    let mut moved: Vec<usize> = Vec::new();
    if let Ok(mut fences) = FENCES.lock() {
        for (i, f) in fences.iter_mut().enumerate() {
            let (nx, ny) = place_in_monitors(f.x, f.y, f.w, f.h, &mons, true);
            if nx != f.x || ny != f.y { f.x = nx; f.y = ny; moved.push(i); }
            let hw = f.hwnd.get();
            if hw != 0 {
                // keep the runtime DPI marker current for the window's current monitor
                let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw as HWND) };
                if dpi != 0 { f.dpi.set(dpi); }
            }
        }
    }
    if moved.is_empty() { return; }
    save();
    for i in moved {
        let hw = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.hwnd.get())).unwrap_or(0);
        if hw != 0 {
            apply_geometry(hw as HWND, i);
            unsafe { InvalidateRect(hw as HWND, ptr::null(), 0); }
        }
    }
}
