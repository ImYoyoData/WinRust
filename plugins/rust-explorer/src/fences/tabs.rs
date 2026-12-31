use super::*;

// ---------- title row, sheet tabs (any side), and the content body ----------

/// Blank, grabbable title-row gap kept between the title text and the pinned title controls.
pub(crate) const TAB_DRAG_GAP: i32 = 14;
/// One title-row control button width (fold, lock, "+"), DIP.
pub(crate) const CTRL_W: i32 = 22;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TitleControl { Fold, Lock, Plus }

/// Computed geometry of one fence window: title row, pinned controls, tab viewport/tabs, and the content body.
#[derive(Clone)]
pub(crate) struct TitleLayout {
    /// Main fence title text area on the first row (left of the pinned controls).
    pub(crate) title: RECT,
    /// The visible tab viewport; tabs are clipped to it.
    pub(crate) strip: RECT,
    pub(crate) scroll: i32,
    pub(crate) max_scroll: i32,
    /// Full rects of every sheet tab, including those scrolled off the viewport.
    pub(crate) tabs: Vec<RECT>,
    pub(crate) controls: [(TitleControl, RECT); 3],
    /// Content area below the title row (and clear of a bottom or side tab strip).
    pub(crate) body: RECT,
    /// True for a horizontal tab row (Top/Bottom), false for a vertical Left/Right column.
    pub(crate) horizontal: bool,
    pub(crate) tab_w: i32,
    pub(crate) tab_h: i32,
}

/// Height of one tab pill.
pub(crate) fn tab_height() -> i32 { (title_h() - sc(8)).max(sc(16)) }
/// Height of the horizontal tab row (tab plus a small top/bottom air gap).
pub(crate) fn tab_row_h() -> i32 { tab_height() + sc(4) }
/// Width of the vertical tab column on Left/Right positions.
pub(crate) fn tab_col_w(w: i32) -> i32 { (w / 3).clamp(sc(56), sc(120)) }

/// The width of a sheet tab in a horizontal tab row (the same rule for painting and hit testing).
pub(crate) fn tab_width(_k: usize) -> i32 { sc(64).min(ui::sc(64) + 24) }

fn control_rects(w: i32) -> [(TitleControl, RECT); 3] {
    let (top, bottom) = (sc(4), title_h() - sc(4));
    let gap = sc(TAB_GAP);
    let bw = sc(CTRL_W);
    let right = w - sc(EDGE).max(6) - sc(TITLE_INSET);
    let plus = RECT { left: right - bw, top, right, bottom };
    let lock = RECT { left: plus.left - gap - bw, top, right: plus.left - gap, bottom };
    let fold = RECT { left: lock.left - gap - bw, top, right: lock.left - gap, bottom };
    [(TitleControl::Fold, fold), (TitleControl::Lock, lock), (TitleControl::Plus, plus)]
}

fn controls_left(w: i32) -> i32 { control_rects(w)[0].1.left }

/// The content area available to a fence's items at the given size and tab position.
pub(crate) fn body_rect(w: i32, h: i32, pos: TabPos) -> RECT {
    let th = title_h();
    match pos {
        TabPos::Top => RECT { left: 0, top: th + tab_row_h(), right: w, bottom: h },
        TabPos::Bottom => RECT { left: 0, top: th, right: w, bottom: (h - tab_row_h()).max(th) },
        TabPos::Left => RECT { left: tab_col_w(w), top: th, right: w, bottom: h },
        TabPos::Right => RECT { left: 0, top: th, right: (w - tab_col_w(w)).max(0), bottom: h },
    }
}

/// Pure: the layout at size `w` x `h` with `sheets` tabs, `scroll` along the tab axis, at tab position `pos`.
pub(crate) fn fence_layout(w: i32, h: i32, sheets: usize, scroll: i32, pos: TabPos) -> TitleLayout {
    let controls = control_rects(w);
    let title = RECT { left: sc(TITLE_INSET), top: 0, right: (controls_left(w) - sc(TAB_DRAG_GAP)).max(sc(TITLE_INSET)), bottom: title_h() };
    let horizontal = matches!(pos, TabPos::Top | TabPos::Bottom);
    let th = tab_height();
    let tw = tab_width(0);
    let gap = sc(TAB_GAP);
    let stride = (if horizontal { tw } else { th }) + gap;
    let strip = match pos {
        TabPos::Top => RECT { left: sc(TITLE_INSET), top: title_h(), right: w - sc(TITLE_INSET), bottom: title_h() + tab_row_h() },
        TabPos::Bottom => RECT { left: sc(TITLE_INSET), top: (h - tab_row_h()).max(title_h()), right: w - sc(TITLE_INSET), bottom: h },
        TabPos::Left => RECT { left: 0, top: title_h(), right: tab_col_w(w), bottom: h },
        TabPos::Right => RECT { left: (w - tab_col_w(w)).max(0), top: title_h(), right: w, bottom: h },
    };
    let (view_main, view_h) = if horizontal { (strip.right - strip.left, strip.bottom - strip.top) } else { (strip.bottom - strip.top, strip.right - strip.left) };
    let len = if sheets == 0 { 0 } else { sheets as i32 * stride - gap };
    let max_scroll = (len - view_main).max(0);
    let scroll = scroll.clamp(0, max_scroll);
    let tabs = (0..sheets).map(|k| {
        let off = k as i32 * stride - scroll;
        if horizontal {
            let left = strip.left + off;
            RECT { left, top: strip.top + sc(2), right: left + tw, bottom: strip.top + sc(2) + th }
        } else {
            let top = strip.top + off;
            RECT { left: strip.left + sc(4), top, right: strip.right - sc(4), bottom: top + th }
        }
    }).collect();
    let _ = view_h;
    TitleLayout { title, strip, scroll, max_scroll, tabs, controls, body: body_rect(w, h, pos), horizontal, tab_w: tw, tab_h: th }
}

/// Legacy helper: the layout at width `w` with tabs at the top (used by layout-only tests and helpers).
pub(crate) fn title_layout(w: i32, sheets: usize, scroll: i32) -> TitleLayout {
    fence_layout(w, 0, sheets, scroll, TabPos::Top)
}

/// The tab under a title-bar client point, or None on the gaps, the controls and blank bar.
pub(crate) fn tab_at(layout: &TitleLayout, pt: POINT) -> Option<usize> {
    if pt.x < layout.strip.left || pt.x >= layout.strip.right || pt.y < layout.strip.top || pt.y >= layout.strip.bottom { return None; }
    layout.tabs.iter().position(|r| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom)
}

/// The sheet a hover over the tab strip should switch to: a tab other than `active` under `pt` when hover switching
/// is enabled. None on gaps, controls and the active tab itself.
pub(crate) fn hover_switch_index(layout: &TitleLayout, active: usize, pt: POINT, enabled: bool) -> Option<usize> {
    if !enabled { return None; }
    let k = tab_at(layout, pt)?;
    (k != active).then_some(k)
}

/// The insertion slot for a pointer over the tab strip: before the first tab whose centre lies past it on the tab axis.
pub(crate) fn insert_slot(layout: &TitleLayout, pt: POINT) -> usize {
    let axis = if layout.horizontal { pt.x } else { pt.y };
    let half = if layout.horizontal { layout.tab_w } else { layout.tab_h } / 2;
    (0..layout.tabs.len()).take_while(|&k| {
        let r = layout.tabs[k];
        axis > (if layout.horizontal { r.left } else { r.top }) + half
    }).count()
}

/// The thin caret marker for insertion slot `slot`, inside the tab strip.
pub(crate) fn marker_rect(layout: &TitleLayout, slot: usize) -> RECT {
    let gap = sc(TAB_GAP);
    let thick = sc(2).max(2);
    if layout.horizontal {
        let x = layout.strip.left + slot as i32 * (layout.tab_w + gap) - gap / 2 - layout.scroll;
        let x = x.clamp(layout.strip.left, layout.strip.right);
        RECT { left: x - thick / 2, top: layout.strip.top + sc(2), right: x - thick / 2 + thick, bottom: layout.strip.bottom - sc(2) }
    } else {
        let y = layout.strip.top + slot as i32 * (layout.tab_h + gap) - gap / 2 - layout.scroll;
        let y = y.clamp(layout.strip.top, layout.strip.bottom);
        RECT { left: layout.strip.left + sc(4), top: y - thick / 2, right: layout.strip.right - sc(4), bottom: y - thick / 2 + thick }
    }
}

/// The scroll offset that keeps `active` fully inside the tab viewport when possible.
pub(crate) fn ensure_active_visible(w: i32, h: i32, sheets: usize, active: usize, scroll: i32, pos: TabPos) -> i32 {
    let layout = fence_layout(w, h, sheets, scroll, pos);
    if active >= layout.tabs.len() || layout.max_scroll == 0 { return layout.scroll; }
    let tab = layout.tabs[active];
    let mut s = layout.scroll;
    if layout.horizontal {
        if tab.left < layout.strip.left { s -= layout.strip.left - tab.left; }
        else if tab.right > layout.strip.right { s += tab.right - layout.strip.right; }
    } else {
        if tab.top < layout.strip.top { s -= layout.strip.top - tab.top; }
        else if tab.bottom > layout.strip.bottom { s += tab.bottom - layout.strip.bottom; }
    }
    fence_layout(w, h, sheets, s, pos).scroll
}

/// The pinned title-row control under a client point, if any.
pub(crate) fn control_at(layout: &TitleLayout, pt: POINT) -> Option<TitleControl> {
    layout.controls.iter().find_map(|&(c, r)| (pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom).then_some(c))
}

/// The rect of a pinned control, for painting and tests.
#[cfg(test)]
pub(crate) fn control_rect(layout: &TitleLayout, c: TitleControl) -> RECT {
    layout.controls.iter().find(|&&(k, _)| k == c).map(|&(_, r)| r).unwrap_or(RECT { left: 0, top: 0, right: 0, bottom: 0 })
}

/// The narrowest fence that still shows the title row, one tab and all pinned controls; extra tabs scroll.
pub(crate) fn min_fence_width(_sheets: usize) -> i32 {
    let controls = 3 * sc(CTRL_W) + 2 * sc(TAB_GAP);
    sc(TITLE_INSET) + sc(48) + sc(TAB_DRAG_GAP) + controls + sc(EDGE).max(6) + sc(TITLE_INSET)
}

/// Minimum width for the chosen tab position (a vertical tab column needs its own room beside the body).
pub(crate) fn min_fence_width_at(pos: TabPos) -> i32 {
    let base = min_fence_width(1);
    if matches!(pos, TabPos::Left | TabPos::Right) { base + sc(48) + sc(64) } else { base }
}
