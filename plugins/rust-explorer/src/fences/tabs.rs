use super::*;

// ---------- title bar layout: pinned controls and scrolling tabs ----------

/// Blank, grabbable title-bar gap kept between the tab strip and the pinned title controls.
pub(crate) const TAB_DRAG_GAP: i32 = 14;
/// One title-bar control button width (fold, lock, "+"), DIP.
pub(crate) const CTRL_W: i32 = 22;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TitleControl { Fold, Lock, Plus }

#[derive(Clone)]
pub(crate) struct TitleLayout {
    /// The visible tab viewport; tabs are clipped to it.
    pub(crate) strip: RECT,
    pub(crate) scroll: i32,
    pub(crate) max_scroll: i32,
    /// Full rects of every sheet tab, including those scrolled off the viewport.
    pub(crate) tabs: Vec<RECT>,
    pub(crate) controls: [(TitleControl, RECT); 3],
}

/// The width of a sheet tab in the title bar (the same rule for painting and for hit testing).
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

/// Pure: the title bar at client width `w`: the tab viewport, every tab's rect at `scroll`, and the pinned controls.
/// Every control stays visible at any width and tab count; extra tabs scroll inside the viewport instead of widening
/// the fence or pushing the fold/lock/add buttons out of reach.
pub(crate) fn title_layout(w: i32, sheets: usize, scroll: i32) -> TitleLayout {
    let controls = control_rects(w);
    let strip_left = sc(TITLE_INSET);
    let strip_right = (controls_left(w) - sc(TAB_DRAG_GAP)).max(strip_left);
    let strip = RECT { left: strip_left, top: 0, right: strip_right, bottom: title_h() };
    let tw = tab_width(0);
    let gap = sc(TAB_GAP);
    let stride = tw + gap;
    let total = if sheets == 0 { 0 } else { sheets as i32 * stride - gap };
    let max_scroll = (total - (strip.right - strip.left)).max(0);
    let scroll = scroll.clamp(0, max_scroll);
    let tabs = (0..sheets).map(|k| {
        let left = strip.left + k as i32 * stride - scroll;
        RECT { left, top: sc(4), right: left + tw, bottom: title_h() - sc(4) }
    }).collect();
    TitleLayout { strip, scroll, max_scroll, tabs, controls }
}

/// The tab under a title-bar x at client width `w` (client pixels), or None on the gaps, the controls and blank bar.
pub(crate) fn tab_at(layout: &TitleLayout, x: i32) -> Option<usize> {
    if x < layout.strip.left || x >= layout.strip.right { return None; }
    layout.tabs.iter().position(|r| x >= r.left && x < r.right)
}

/// The insertion slot for a title-bar pointer position: before the first tab whose centre lies to its right.
/// Works with the scrolled viewport, so a drag over a clipped tab still lands in the sheet under the pointer.
pub(crate) fn insert_slot(layout: &TitleLayout, x: i32) -> usize {
    let tw = tab_width(0);
    (0..layout.tabs.len()).take_while(|&k| x > layout.tabs[k].left + tw / 2).count()
}

/// The centre line of the gap before tab `slot`, clamped to the visible strip.
pub(crate) fn marker_x(layout: &TitleLayout, slot: usize) -> i32 {
    let gap = sc(TAB_GAP);
    let x = layout.strip.left + slot as i32 * (tab_width(0) + gap) - gap / 2 - layout.scroll;
    x.clamp(layout.strip.left, layout.strip.right)
}

/// The scroll offset that keeps `active` fully inside the tab viewport when possible.
pub(crate) fn ensure_active_visible(w: i32, sheets: usize, active: usize, scroll: i32) -> i32 {
    let layout = title_layout(w, sheets, scroll);
    if active >= layout.tabs.len() || layout.max_scroll == 0 { return layout.scroll; }
    let tab = layout.tabs[active];
    let mut s = layout.scroll;
    if tab.left < layout.strip.left { s -= layout.strip.left - tab.left; }
    else if tab.right > layout.strip.right { s += tab.right - layout.strip.right; }
    title_layout(w, sheets, s).scroll
}

/// The pinned title-bar control under a client point, if any.
pub(crate) fn control_at(layout: &TitleLayout, pt: POINT) -> Option<TitleControl> {
    layout.controls.iter().find_map(|&(c, r)| (pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom).then_some(c))
}

/// The rect of a pinned control, for painting and tests.
#[cfg(test)]
pub(crate) fn control_rect(layout: &TitleLayout, c: TitleControl) -> RECT {
    layout.controls.iter().find(|&&(k, _)| k == c).map(|&(_, r)| r).unwrap_or(RECT { left: 0, top: 0, right: 0, bottom: 0 })
}

/// The narrowest fence that still shows one tab, all pinned controls and a blank drag gap. Extra tabs scroll, so a
/// fence with many categories never has to be wider than the screen and can always be folded or moved.
pub(crate) fn min_fence_width(_sheets: usize) -> i32 {
    let controls = 3 * sc(CTRL_W) + 2 * sc(TAB_GAP);
    sc(TITLE_INSET) + tab_width(0) + sc(TAB_GAP) + sc(TAB_DRAG_GAP) + controls + sc(EDGE).max(6) + sc(TITLE_INSET)
}
