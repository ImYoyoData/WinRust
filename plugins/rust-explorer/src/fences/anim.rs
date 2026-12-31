use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};

// ---------- fence animations: fold/hover expand, sheet slide, click pulse ----------

pub(crate) const ANIM_TIMER_ID: usize = 0xFA11;
const FOLD_MS: f32 = 180.0;
const SLIDE_MS: f32 = 140.0;
const PULSE_MS: f32 = 280.0;
const ITEM_SHIFT_MS: f32 = 150.0;
const FRAME_MS: u32 = 16;

thread_local! {
    static IN_GEOMETRY: Cell<bool> = const { Cell::new(false) };
    static TRACK_ARMED: Cell<isize> = const { Cell::new(0) };
}

/// True while the fence applies its own animated window rectangle: WM_SIZE must not write the intermediate height
/// back into the stored (expanded) geometry.
pub(crate) fn in_geometry() -> bool { IN_GEOMETRY.with(|c| c.get()) }

#[derive(Clone, Debug)]
pub(crate) struct Anim {
    /// Linear 0..1 fold progress: 0 = thin seam only, 1 = fully expanded. Always 1 unless a collapsed fence animates.
    pub(crate) fold: f32,
    /// Temporary expansion while the pointer is over a collapsed fence.
    pub(crate) hover_expand: bool,
    /// False right after a manual collapse while the pointer is still inside: leaving the window re-arms hover expand.
    pub(crate) hover_armed: bool,
    /// 1..0 remaining progress of a sheet-switch slide, with its direction (+1 = next tab, -1 = previous).
    pub(crate) sheet_slide: f32,
    pub(crate) slide_dir: i32,
    /// Double-click pulse on an item cell.
    pub(crate) pulse_item: Option<usize>,
    pub(crate) pulse_t: f32,
    /// Live reorder animation: per item name, the remaining pixel offset from its old cell to its new one.
    pub(crate) item_shifts: std::collections::HashMap<String, (f32, f32)>,
    pub(crate) last_ms: u64,
}

impl Default for Anim {
    fn default() -> Anim {
        Anim { fold: 1.0, hover_expand: false, hover_armed: true, sheet_slide: 0.0, slide_dir: 0, pulse_item: None, pulse_t: 1.0, item_shifts: std::collections::HashMap::new(), last_ms: 0 }
    }
}

/// Pure: the target fold progress of a fence.
pub(crate) fn fold_target(collapsed: bool, hover_expand: bool) -> f32 {
    if collapsed && !hover_expand { 0.0 } else { 1.0 }
}

/// Pure: move a linear progress value toward `target` at a fixed duration, interruptible at any point.
pub(crate) fn step_toward(cur: f32, target: f32, dt_ms: f32, duration_ms: f32) -> f32 {
    if duration_ms <= 0.0 { return target; }
    let d = (dt_ms / duration_ms).clamp(0.0, 1.0);
    if cur < target { (cur + d).min(target) } else if cur > target { (cur - d).max(target) } else { cur }
}

/// Height of a collapsed fence: a thin seam at the top of where the fence sits, hover expands it back.
pub(crate) fn fold_strip_h() -> i32 { sc(6).max(3) }

/// Pure: the visible window height for a stored height at fold progress (eased). Collapsed is a thin seam.
pub(crate) fn fold_height(stored_h: i32, progress: f32) -> i32 {
    let min = fold_strip_h();
    if stored_h <= min { return stored_h; }
    let p = ui::ease(progress.clamp(0.0, 1.0));
    min + (((stored_h - min) as f32) * p).round() as i32
}

/// Pure: the window's current display rect (top-anchored; collapsed is a thin seam at the fence's top edge).
pub(crate) fn display_rect(stored: RECT, progress: f32) -> RECT {
    let h = fold_height(stored.bottom - stored.top, progress).max(fold_strip_h().min(stored.bottom - stored.top));
    RECT { left: stored.left, top: stored.top, right: stored.right, bottom: stored.top + h }
}

fn stored_rect(f: &Fence) -> RECT { RECT { left: f.x, top: f.y, right: f.x + f.w, bottom: f.y + f.h } }

/// Applies the fence's animated display rect to its window. No fence lock is held while SetWindowPos runs.
pub(crate) fn apply_geometry(h: HWND, i: usize) {
    let rect = {
        let Ok(fences) = FENCES.lock() else { return };
        let Some(f) = fences.get(i) else { return };
        display_rect(stored_rect(f), f.anim.borrow().fold)
    };
    let mut cur: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(h, &mut cur) } == 0 { return; }
    if cur.left == rect.left && cur.top == rect.top && cur.right == rect.right && cur.bottom == rect.bottom { return; }
    IN_GEOMETRY.with(|c| c.set(true));
    unsafe { SetWindowPos(h, ptr::null_mut(), rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, SWP_NOZORDER | SWP_NOACTIVATE); }
    IN_GEOMETRY.with(|c| c.set(false));
}

pub(crate) fn ensure_timer(h: HWND) {
    unsafe { SetTimer(h, ANIM_TIMER_ID, FRAME_MS, None); }
}

/// Prepares the runtime animation state after a fence window was created or loaded.
pub(crate) fn init_anim(f: &Fence) {
    let mut a = f.anim.borrow_mut();
    a.fold = if f.collapsed { 0.0 } else { 1.0 };
    a.hover_expand = false;
    a.hover_armed = true;
    a.sheet_slide = 0.0;
    a.pulse_item = None;
    a.pulse_t = 1.0;
    a.item_shifts.clear();
    a.last_ms = ui::now();
}

fn inside_window(h: HWND) -> bool {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut p) == 0 { return false; }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 { return false; }
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
}

/// Arms the window's leave tracking and expands a collapsed fence when the pointer enters it.
pub(crate) unsafe fn note_hover_move(h: HWND, i: usize) {
    if TRACK_ARMED.with(|c| c.get()) != h as isize {
        let mut tme: TRACKMOUSEEVENT = unsafe { std::mem::zeroed() };
        tme.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
        tme.dwFlags = TME_LEAVE;
        tme.hwndTrack = h;
        if unsafe { TrackMouseEvent(&mut tme) } != 0 { TRACK_ARMED.with(|c| c.set(h as isize)); }
    }
    let mut expand = false;
    if let Ok(mut fences) = FENCES.lock() {
        if let Some(f) = fences.get_mut(i) {
            let mut a = f.anim.borrow_mut();
            if f.collapsed && a.hover_armed && !a.hover_expand {
                a.hover_expand = true;
                a.last_ms = ui::now();
                expand = true;
            }
        }
    }
    if expand {
        ensure_timer(h);
        unsafe { InvalidateRect(h, ptr::null(), 0); }
    }
}

pub(crate) unsafe fn on_mouse_leave(h: HWND, i: usize) {
    unsafe {
        if TRACK_ARMED.with(|c| c.get()) == h as isize { TRACK_ARMED.with(|c| c.set(0)); }
        let mut start = false;
        if let Ok(mut fences) = FENCES.lock() {
            if let Some(f) = fences.get_mut(i) {
                let mut a = f.anim.borrow_mut();
                a.hover_armed = true;
                if f.collapsed && a.hover_expand && GetCapture().is_null() {
                    a.hover_expand = false;
                    a.last_ms = ui::now();
                    start = true;
                }
            }
        }
        if start { ensure_timer(h); }
    }
}

/// After a capture (drag/marquee) ends: if the pointer is outside a collapsed fence, collapse it now.
pub(crate) unsafe fn on_capture_released(h: HWND, i: usize) {
    if inside_window(h) { return; }
    if TRACK_ARMED.with(|c| c.get()) == h as isize { TRACK_ARMED.with(|c| c.set(0)); }
    let mut start = false;
    if let Ok(mut fences) = FENCES.lock() {
        if let Some(f) = fences.get_mut(i) {
            let mut a = f.anim.borrow_mut();
            a.hover_armed = true;
            if f.collapsed && a.hover_expand {
                a.hover_expand = false;
                a.last_ms = ui::now();
                start = true;
            }
        }
    }
    if start { ensure_timer(h); }
}

/// Toggles a fence between collapsed (thin seam, hover expands) and expanded; persists the choice.
pub(crate) unsafe fn toggle_collapsed(h: HWND, i: usize) {
    unsafe {
        if let Ok(mut fences) = FENCES.lock() {
            if let Some(f) = fences.get_mut(i) {
                f.collapsed = !f.collapsed;
                let mut a = f.anim.borrow_mut();
                a.hover_expand = false;
                a.hover_armed = false;
                a.last_ms = ui::now();
            }
        }
        save();
        ensure_timer(h);
        InvalidateRect(h, ptr::null(), 0);
    }
}

/// Starts the slide animation of a freshly activated sheet; direction is the tab order delta.
pub(crate) fn slide_sheet(f: &Fence, dir: i32) {
    let mut a = f.anim.borrow_mut();
    a.sheet_slide = if dir == 0 { 0.0 } else { 1.0 };
    a.slide_dir = dir.signum();
    a.last_ms = ui::now();
}

/// Starts a short accent pulse on an item cell (double click / activation feedback).
pub(crate) fn pulse_item(f: &Fence, k: usize) {
    let mut a = f.anim.borrow_mut();
    a.pulse_item = Some(k);
    a.pulse_t = 0.0;
    a.last_ms = ui::now();
}

/// Advances one animation frame. Applies animated geometry outside the state lock; stops the timer when settled.
pub(crate) unsafe fn tick(h: HWND, i: usize) {
    let now = ui::now();
    let outside = !inside_window(h);
    let captured = !unsafe { GetCapture() }.is_null();
    let mut geometry = false;
    let mut changed = false;
    let active;
    {
        let Ok(mut fences) = FENCES.lock() else { return };
        let Some(f) = fences.get_mut(i) else { return };
        let mut a = f.anim.borrow_mut();
        let dt = now.saturating_sub(a.last_ms).clamp(0, 50) as f32;
        a.last_ms = now;
        if outside && !captured {
            if !a.hover_armed { a.hover_armed = true; changed = true; }
            if f.collapsed && a.hover_expand { a.hover_expand = false; changed = true; }
        }
        let target = fold_target(f.collapsed, a.hover_expand);
        if a.fold != target {
            let before = a.fold;
            a.fold = step_toward(a.fold, target, dt, FOLD_MS);
            if a.fold != before { geometry = true; changed = true; }
        }
        if a.sheet_slide > 0.0 {
            a.sheet_slide = (a.sheet_slide - dt / SLIDE_MS).max(0.0);
            changed = true;
        }
        if a.pulse_item.is_some() {
            a.pulse_t += dt / PULSE_MS;
            if a.pulse_t >= 1.0 { a.pulse_t = 1.0; a.pulse_item = None; }
            changed = true;
        }
        if !a.item_shifts.is_empty() {
            let k = (dt / ITEM_SHIFT_MS).clamp(0.0, 1.0);
            for (dx, dy) in a.item_shifts.values_mut() {
                *dx *= 1.0 - k;
                *dy *= 1.0 - k;
            }
            a.item_shifts.retain(|_, (dx, dy)| dx.abs() > 0.5 || dy.abs() > 0.5);
            changed = true;
        }
        active = a.fold != target || a.sheet_slide > 0.0 || a.pulse_item.is_some() || !a.item_shifts.is_empty();
    }
    if geometry { apply_geometry(h, i); }
    if changed { unsafe { InvalidateRect(h, ptr::null(), 0); } }
    if !active { unsafe { KillTimer(h, ANIM_TIMER_ID); } }
}
