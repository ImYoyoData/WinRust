//! Clipboard history panel geometry, text preview formatting, and hit testing.

use super::*;
use std::borrow::Borrow;

pub(super) const PREVIEW_CHARS: usize = 240;
/// Height of the pinned-category filter chip row under the header, when any category exists.
pub(super) const CHIP_ROW_H: i32 = 30;

/// Height of the header, including the category chip row when there is at least one pinned category.
pub(super) fn head_h(categories_len: usize) -> i32 {
    HEAD_H + if categories_len > 0 { CHIP_ROW_H } else { 0 }
}

/// Header height of the open panel, from its cached category chips.
pub(super) fn panel_head() -> i32 {
    head_h(PANEL.with_borrow(|p| p.as_ref().map_or(0, |s| s.categories.len())))
}

/// Text preview formatted cleanly for multi-line card display (collapses excessive blank lines/tabs): the first four
/// non-blank lines, words joined by one space, cut at `PREVIEW_CHARS` with an ellipsis. Every paint runs this for each
/// visible card and a copy may be a megabyte long, so it stops reading as soon as the card has one character too many.
pub(super) fn preview_text(s: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut lines = 0;
    let mut pending = None;
    for c in s.chars() {
        if c == '\n' {
            if lines == 4 { break; }
            if lines > 0 { pending = Some('\n'); }
        } else if c.is_whitespace() {
            if lines > 0 && pending.is_none() { pending = Some(' '); }
        } else {
            if lines == 0 || pending == Some('\n') { lines += 1; }
            for ch in pending.take().into_iter().chain([c]) {
                if n == PREVIEW_CHARS {
                    trim_dangling_cluster(&mut out);
                    out.push('\u{2026}');
                    return out;
                }
                out.push(ch);
                n += 1;
            }
        }
    }
    out
}

/// Removes a dangling emoji joiner, variation selector, skin-tone modifier or unpaired regional indicator when a
/// preview is cut at the character limit, so an emoji sequence is not displayed half-finished.
fn trim_dangling_cluster(out: &mut String) {
    while let Some(c) = out.chars().last() {
        if c == '\u{200D}' || c == '\u{FE0F}' || c == '\u{FE0E}' || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c) {
            out.pop();
        } else {
            break;
        }
    }
    let trailing = out.chars().rev().take_while(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c)).count();
    if trailing % 2 == 1 { out.pop(); }
}

/// Scales `(w, h)` proportionally to fit inside `(max_w, max_h)`.
pub(super) fn fit_image(w: i32, h: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    if w <= 0 || h <= 0 || max_w <= 0 || max_h <= 0 {
        return (max_w.max(1), max_h.max(1));
    }
    let s = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    (((w as f32 * s).round() as i32).max(1), ((h as f32 * s).round() as i32).max(1))
}

/// Clamps a `(w, h)` popup into the monitor's work area `work` with an 8px margin.
pub(crate) fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = work.top + 8;
    let max_y = (work.bottom - h - 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Logical height of all cards stacked, and panel logical height. `head` is `head_h(categories.len())`.
pub(super) fn content_and_panel_h<E: Borrow<Entry>>(v: &[E], head: i32) -> (i32, i32) {
    if v.is_empty() {
        return (0, head + EMPTY_H);
    }
    let cards: i32 = v.iter().map(|e| e.borrow().card_height() + CARD_GAP).sum::<i32>() + 6;
    let total = (head + cards).clamp(head + TEXT_CARD_H + 18, PANEL_MAX_H.max(head + TEXT_CARD_H + 18));
    (cards, total)
}

pub(super) fn max_scroll<E: Borrow<Entry>>(v: &[E], panel_h: i32, head: i32) -> i32 {
    let (content_h, _) = content_and_panel_h(v, head);
    let view_h = (panel_h - head).max(0);
    (content_h - view_h).max(0)
}

pub(super) fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: crate::sc(l), top: crate::sc(t), right: crate::sc(r), bottom: crate::sc(b) }
}

fn pt_in(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(super) fn close_btn_rect() -> RECT {
    rc(PANEL_W - 34, 6, PANEL_W - 10, 26)
}

/// Right edge aligns flush with the clipboard cards (`PANEL_W - PAD_X`).
pub(super) fn clear_btn_rect() -> RECT {
    rc(PANEL_W - PAD_X - 88, 30, PANEL_W - PAD_X, 56)
}

/// Logical `(top, bottom)` of each card inside the scroll container (before scroll offset).
pub(super) fn card_spans<E: Borrow<Entry>>(v: &[E]) -> Vec<(i32, i32)> {
    let mut y = 2;
    v.iter()
        .map(|e| {
            let h = e.borrow().card_height();
            let span = (y, y + h);
            y += h + CARD_GAP;
            span
        })
        .collect()
}

/// The card Home, End, PageUp or PageDown goes to from `sel` in a view `view_h` tall; a page is at least one card.
pub(super) fn jump(spans: &[(i32, i32)], view_h: i32, sel: usize, vk: u16) -> usize {
    let last = spans.len().saturating_sub(1);
    let Some(&(top, bottom)) = spans.get(sel) else { return last };
    match vk {
        VK_HOME => 0,
        VK_END => last,
        VK_PRIOR => spans.partition_point(|s| s.0 < bottom - view_h).min(sel.saturating_sub(1)),
        _ => spans.partition_point(|s| s.1 <= top + view_h).saturating_sub(1).max(sel + 1).min(last),
    }
}

pub(super) fn card_rects(top: i32, bottom: i32, scroll: i32, head: i32) -> (RECT, RECT, RECT, RECT) {
    let t = head + top - scroll;
    let b = head + bottom - scroll;
    let card = rc(PAD_X, t, PANEL_W - PAD_X, b);
    let rx = PANEL_W - PAD_X - 8 - BTN_SZ;
    let rem = rc(rx, t + 8, rx + BTN_SZ, t + 8 + BTN_SZ);
    let pin = rc(rx, b - 8 - BTN_SZ, rx + BTN_SZ, b - 8);
    let lock = rc(rx - BTN_SZ - 4, b - 8 - BTN_SZ, rx - 4, b - 8);
    (card, rem, pin, lock)
}

/// The category tag rect on a pinned card (inside its bottom-left corner), or None on ordinary history cards.
pub(super) fn category_rect(card: RECT, pinned: bool) -> Option<RECT> {
    if !pinned { return None; }
    let h = crate::sc(18);
    let top = card.bottom - crate::sc(8) - h;
    let left = card.left + crate::sc(12);
    Some(RECT { left, top, right: left + crate::sc(118), bottom: top + h })
}

/// The filter chips: (rect, label), with chip 0 = all entries and the rest the pinned categories in order.
pub(super) fn chip_layout(cats: &[String]) -> Vec<(RECT, String)> {
    let all = winrust_common::t!("Все", "All", ar: "الكل", ja: "すべて", pt: "Todos", zh: "全部", es: "Todo", de: "Alle", fr: "Toutes", tr: "Tümü", tw: "全部", uk: "Усі", pl: "Wszystkie").to_string();
    let mut out = Vec::new();
    let mut x = PAD_X;
    let (y0, y1) = (HEAD_H + 5, HEAD_H + CHIP_ROW_H - 5);
    for label in std::iter::once(all).chain(cats.iter().cloned()) {
        let units: i32 = label.chars().map(|c| if c.is_ascii() { 7 } else { 12 }).sum();
        let w = (units + 20).clamp(38, 120);
        if x + w > PANEL_W - PAD_X && !out.is_empty() { break; }
        out.push((rc(x, y0, x + w, y1), label));
        x += w + 6;
    }
    out
}

pub(super) fn hit_test<E: Borrow<Entry>>(v: &[E], scroll: i32, panel_h: i32, x: i32, y: i32, cats: &[String], head: i32) -> Option<Hit> {
    if pt_in(close_btn_rect(), x, y) {
        return Some(Hit::Close);
    }
    if v.iter().any(|e| !e.borrow().kept()) && pt_in(clear_btn_rect(), x, y) {
        return Some(Hit::Clear);
    }
    if !cats.is_empty() && y >= crate::sc(HEAD_H) && y < crate::sc(head) {
        for (i, (r, _)) in chip_layout(cats).into_iter().enumerate() {
            if pt_in(r, x, y) { return Some(Hit::Chip(i)); }
        }
        return None;
    }
    let view_top = crate::sc(head);
    let view_bot = crate::sc(panel_h);
    if y < view_top || y >= view_bot {
        return None;
    }
    for (i, (top, bottom)) in card_spans(v).into_iter().enumerate() {
        let (card, rem, pin, lock) = card_rects(top, bottom, scroll, head);
        if card.bottom <= view_top || card.top >= view_bot {
            continue;
        }
        if pt_in(rem, x, y) {
            return Some(Hit::Remove(i));
        }
        if pt_in(pin, x, y) {
            return Some(Hit::Pin(i));
        }
        if pt_in(lock, x, y) { return Some(Hit::Protect(i)); }
        if let Some(cat) = category_rect(card, v[i].borrow().pinned) {
            if pt_in(cat, x, y) { return Some(Hit::Category(i)); }
        }
        if pt_in(card, x, y) {
            return Some(Hit::Card(i));
        }
    }
    None
}

/// Insertion index among the pinned entries for a pointer at client y while dragging a pinned card.
pub(super) fn pinned_drop_pos<E: Borrow<Entry>>(v: &[E], scroll: i32, head: i32, y: i32) -> usize {
    let n = v.iter().take_while(|e| Borrow::<Entry>::borrow(*e).pinned).count();
    let spans = card_spans(v);
    let mut pos = 0;
    for i in 0..n {
        let Some(&(top, bottom)) = spans.get(i) else { break };
        let (card, ..) = card_rects(top, bottom, scroll, head);
        if y > (card.top + card.bottom) / 2 { pos = i + 1; } else { break; }
    }
    pos
}

/// Client y of the insertion line for pinned position `pos`.
pub(super) fn pinned_drop_line<E: Borrow<Entry>>(v: &[E], scroll: i32, head: i32, pos: usize) -> Option<i32> {
    let n = v.iter().take_while(|e| Borrow::<Entry>::borrow(*e).pinned).count();
    if n == 0 { return None; }
    let spans = card_spans(v);
    let idx = pos.min(n);
    let y = if idx == 0 {
        let (card, ..) = card_rects(spans[0].0, spans[0].1, scroll, head);
        card.top - crate::sc(CARD_GAP / 2)
    } else {
        let (top, bottom) = spans[idx - 1];
        let (card, ..) = card_rects(top, bottom, scroll, head);
        card.bottom + crate::sc(CARD_GAP / 2)
    };
    Some(y)
}

