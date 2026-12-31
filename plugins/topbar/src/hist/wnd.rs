//! Clipboard history popup keyboard handling and WndProc.

use super::*;
use super::clipboard::*;
use super::draw::paint;
use super::layout::*;
use super::panel::*;
use super::store::*;

/// What is under the pointer. A card is named by its place in the panel, which a search makes another than its place
/// in the history: `search::real` has that one.
unsafe fn current_hit(x: i32, y: i32) -> Option<Hit> {
    let head = panel_head();
    let cats = PANEL.with_borrow(|p| p.as_ref().map(|s| s.categories.clone()).unwrap_or_default());
    search::with_view(|v| {
        let (_, ph) = content_and_panel_h(v, head);
        let (scroll, side_scroll) = PANEL.with_borrow(|p| p.as_ref().map_or((0, 0), |s| (s.scroll, s.side_scroll)));
        hit_test(v, scroll, side_scroll, ph, x, y, &cats, head)
    })
}

/// The same for what is done to a card: with its place in the history.
unsafe fn acted_hit(x: i32, y: i32) -> Option<Hit> {
    Some(match current_hit(x, y)? {
        Hit::Card(i) => Hit::Card(search::real(i)?),
        Hit::Remove(i) => Hit::Remove(search::real(i)?),
        Hit::Protect(i) => Hit::Protect(search::real(i)?),
        Hit::Pin(i) => Hit::Pin(search::real(i)?),
        Hit::Category(i) => Hit::Category(search::real(i)?),
        other => other,
    })
}

/// Typing in the inline category editor on a pinned card.
unsafe fn edit_category_key(hw: HWND, vk: u16, lp: isize) {
    let commit = match vk {
        VK_ESCAPE => { PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.cat_edit = None; }); false }
        VK_RETURN => true,
        _ => {
            let typed = if vk == VK_BACK {
                Vec::new()
            } else {
                let target = PANEL.with_borrow(|p| p.as_ref().map_or(null_mut(), |st| st.target));
                search::chars(target, vk, lp)
            };
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    if let Some(ed) = st.cat_edit.as_mut() {
                        if vk == VK_BACK {
                            ed.text.pop();
                        } else {
                            for c in typed {
                                if c.is_control() { continue; }
                                if ed.text.chars().count() < MAX_CATEGORY_CHARS { ed.text.push(c); }
                            }
                        }
                    }
                }
            });
            false
        }
    };
    if commit {
        let edited = PANEL.with_borrow_mut(|p| p.as_mut().and_then(|st| st.cat_edit.take()));
        if let Some(ed) = edited {
            edit(hw, |v| set_category(v, ed.idx, &ed.text));
        }
    }
    InvalidateRect(hw, null(), 0);
}

unsafe fn on_key(hw: HWND, vk: u16, lp: isize) {
    if PANEL.with_borrow(|p| p.as_ref().is_some_and(|st| st.cat_edit.is_some())) {
        edit_category_key(hw, vk, lp);
        return;
    }
    let len = search::with_view(|v| v.len());
    let searching = PANEL.with_borrow(|p| p.as_ref().is_some_and(|st| !st.query.is_empty()));
    match vk {
        VK_ESCAPE if searching => retype(hw, |q| { q.clear(); true }), // the first Esc gives the search up, the second the panel
        VK_ESCAPE => close_panel(),
        VK_BACK => retype(hw, |q| search::typed(q, '\u{8}')),
        VK_UP if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = st.sel.saturating_sub(1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_DOWN if len > 0 => {
            let next = PANEL.with_borrow_mut(|p| {
                let st = p.as_mut()?;
                st.sel = (st.sel + 1).min(len - 1);
                Some(st.sel)
            });
            if let Some(s) = next {
                ensure_visible(s);
                InvalidateRect(hw, null(), 0);
            }
        }
        VK_HOME | VK_END | VK_PRIOR | VK_NEXT if len > 0 => {
            let Some(sel) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)) else { return };
            let head = panel_head();
            let to = search::with_view(|v| jump(&view_spans(v), content_and_panel_h(v, head).1 - head, sel, vk));
            PANEL.with_borrow_mut(|p| if let Some(st) = p.as_mut() { st.sel = to });
            ensure_visible(to);
            InvalidateRect(hw, null(), 0);
        }
        VK_RETURN if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)).and_then(search::real) {
                paste_index(s);
            }
        }
        VK_DELETE if len > 0 => {
            if let Some(s) = PANEL.with_borrow(|p| p.as_ref().map(|st| st.sel)).and_then(search::real) {
                edit(hw, |v| remove(v, s));
            }
        }
        VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_RETURN | VK_DELETE => {} // nothing on show to go to
        _ => {
            let target = PANEL.with_borrow(|p| p.as_ref().map_or(null_mut(), |st| st.target));
            let typed = search::chars(target, vk, lp);
            retype(hw, |q| typed.iter().fold(false, |any, &c| search::typed(q, c) || any));
        }
    }
}

/// The search text changes: the first card that is left is the selected one, at the top.
unsafe fn retype(hw: HWND, change: impl FnOnce(&mut String) -> bool) {
    let changed = PANEL.with_borrow_mut(|p| {
        let st = p.as_mut()?;
        change(&mut st.query).then(|| (st.sel, st.scroll) = (0, 0))
    });
    if changed.is_some() {
        resize_and_repaint(hw);
    }
}

pub(super) unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    let y = ((lp >> 16) & 0xffff) as i16 as i32;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT, // a click (or hover activation) must never focus us
        WM_TIMER if wp == CLOSE_TIMER => {
            // A no-activate panel never gets WA_INACTIVE, so light-dismiss by polling for a click
            // outside our rect. Skip while dragging: the pointer legitimately leaves the rect then.
            let (dragging, target, card_drag) = PANEL.with_borrow(|p| p.as_ref().map_or((false, null_mut(), false), |s| (s.dragging, s.target, s.drag.is_some())));
            let fg = GetForegroundWindow();
            if !fg.is_null() && fg != target && !target.is_null() && crate::layout_state::pid_of(target) != std::process::id() {
                close_panel(); // Alt+Tab, or a window that opened: the keys and the paste belong to it now
                return 0;
            }
            if clicked() && !dragging && !card_drag {
                let mut pt: POINT = zeroed();
                let mut rc: RECT = zeroed();
                if GetCursorPos(&mut pt) != 0 && GetWindowRect(hw, &mut rc) != 0 && PtInRect(&rc, pt) == 0 {
                    close_panel();
                }
            }
            0
        }
        KEY => {
            on_key(hw, wp as u16, lp);
            0
        }
        WM_MOUSEMOVE => {
            if PANEL.with_borrow(|p| p.as_ref().is_some_and(|s| s.drag.is_some())) {
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        if let Some(d) = st.drag.as_mut() {
                            d.cur_y = y;
                            if (y - d.start_y).abs() > crate::sc(4) { d.moved = true; }
                        }
                    }
                });
                InvalidateRect(hw, null(), 0);
                return 0;
            }
            let hit = current_hit(x, y);
            let mut need_paint = false;
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    if !st.tracking {
                        let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
                        TrackMouseEvent(&mut tme);
                        st.tracking = true;
                    }
                    if st.hover != hit {
                        st.hover = hit;
                        need_paint = true;
                    }
                }
            });
            if need_paint {
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        crate::WM_MOUSELEAVE => {
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    st.tracking = false;
                    st.hover = None;
                }
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            // Clicking empty space in the header lets the user drag the panel smoothly.
            if current_hit(x, y).is_none() && y < crate::sc(HEAD_H) {
                ReleaseCapture();
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.dragging = true;
                    }
                });
                SendMessageW(hw, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0); // modal until the drag ends
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        st.dragging = false;
                    }
                });
            } else if let Some(Hit::Card(i)) = current_hit(x, y) {
                let hist_idx = search::real(i);
                let can_drag = PANEL.with_borrow(|p| p.as_ref().is_some_and(|s| s.filter.is_none() && s.query.is_empty()));
                let pinned = hist_idx.is_some_and(|k| HIST.with_borrow(|v| v.get(k).is_some_and(|e| e.pinned)));
                if can_drag && pinned {
                    if let Some(idx) = hist_idx {
                        PANEL.with_borrow_mut(|p| {
                            if let Some(st) = p.as_mut() {
                                st.cat_edit = None;
                                st.drag = Some(CardDrag { from: idx, start_y: y, cur_y: y, moved: false });
                            }
                        });
                        SetCapture(hw);
                    }
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let drag = PANEL.with_borrow_mut(|p| p.as_mut().and_then(|st| st.drag.take()));
            if let Some(d) = drag {
                ReleaseCapture();
                if d.moved {
                    let head = panel_head();
                    let to = search::with_view(|v| {
                        let side_scroll = PANEL.with_borrow(|p| p.as_ref().map_or(0, |s| s.side_scroll));
                        pinned_drop_pos(v, side_scroll, head, d.cur_y)
                    });
                    edit(hw, |v| { let _ = reorder_pinned(v, d.from, to); });
                } else {
                    paste_index(d.from);
                }
                return 0;
            }
            match acted_hit(x, y) {
                Some(Hit::Close) => close_panel(),
                Some(Hit::Clear) => {
                    edit(hw, clear);
                }
                Some(Hit::Remove(i)) => {
                    edit(hw, |v| remove(v, i));
                }
                Some(Hit::Protect(i)) => {
                    edit(hw, |v| toggle_protection(v, i));
                }
                Some(Hit::Pin(i)) => {
                    edit(hw, |v| toggle_pin(v, i));
                }
                Some(Hit::Chip(i)) => {
                    let next = if i == 0 { None } else { PANEL.with_borrow(|p| p.as_ref().and_then(|st| st.categories.get(i - 1).cloned())) };
                    PANEL.with_borrow_mut(|p| {
                        if let Some(st) = p.as_mut() {
                            st.filter = next;
                            st.sel = 0;
                            st.scroll = 0;
                            st.cat_edit = None;
                        }
                    });
                    resize_and_repaint(hw);
                }
                Some(Hit::Category(i)) => {
                    let text = HIST.with_borrow(|v| v.get(i).map(|e| e.category.clone()).unwrap_or_default());
                    PANEL.with_borrow_mut(|p| {
                        if let Some(st) = p.as_mut() {
                            st.cat_edit = Some(CategoryEdit { idx: i, text });
                        }
                    });
                    InvalidateRect(hw, null(), 0);
                }
                Some(Hit::Card(i)) => paste_index(i),
                None => {}
            }
            0
        }
        WM_CAPTURECHANGED => {
            PANEL.with_borrow_mut(|p| {
                if let Some(st) = p.as_mut() {
                    st.drag = None;
                }
            });
            0
        }
        WM_RBUTTONUP => {
            let hit = acted_hit(x, y);
            if let Some(Hit::Protect(i)) = hit {
                edit(hw, |v| toggle_protection(v, i));
            } else if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i)) = hit {
                edit(hw, |v| toggle_pin(v, i));
            }
            0
        }
        WM_MBUTTONUP => {
            if let Some(Hit::Card(i) | Hit::Pin(i) | Hit::Remove(i) | Hit::Protect(i)) = acted_hit(x, y) {
                edit(hw, |v| remove(v, i));
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(hw, &mut pt);
            let side = in_side_column(pt.x);
            let head = panel_head();
            search::with_view(|v| {
                let (_, ph) = content_and_panel_h(v, head);
                PANEL.with_borrow_mut(|p| {
                    if let Some(st) = p.as_mut() {
                        if side {
                            let ms = max_side_scroll(v, ph, head);
                            st.side_scroll = (st.side_scroll - delta / 3).clamp(0, ms);
                        } else {
                            let ms = max_scroll(v, ph, head);
                            st.scroll = (st.scroll - delta / 3).clamp(0, ms);
                        }
                    }
                });
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        winrust_common::touch::WM_GESTURENOTIFY => {
            winrust_common::touch::allow_vertical_pan(hw);
            DefWindowProcW(hw, msg, wp, lp)
        }
        winrust_common::touch::WM_GESTURE => {
            if let Some(dy) = winrust_common::touch::vertical_pan_logical(hw, lp, crate::sc(96).max(96) as u32) {
                if dy != 0 {
                    let head = panel_head();
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    ScreenToClient(hw, &mut pt);
                    let side = in_side_column(pt.x);
                    search::with_view(|v| {
                        let (_, ph) = content_and_panel_h(v, head);
                        PANEL.with_borrow_mut(|p| {
                            if let Some(st) = p.as_mut() {
                                if side {
                                    let ms = max_side_scroll(v, ph, head);
                                    st.side_scroll = st.side_scroll.saturating_add(dy).clamp(0, ms);
                                } else {
                                    let ms = max_scroll(v, ph, head);
                                    st.scroll = st.scroll.saturating_add(dy).clamp(0, ms);
                                }
                            }
                        });
                    });
                    InvalidateRect(hw, null(), 0);
                }
                0
            } else {
                DefWindowProcW(hw, msg, wp, lp)
            }
        }
        WM_KEYDOWN => {
            on_key(hw, wp as u16, search::pack((lp >> 16) as u8 as u16, GetKeyState(VK_SHIFT as i32) < 0, false));
            0
        }
        WM_DESTROY => {
            PANEL.with_borrow_mut(|p| {
                if p.as_ref().is_some_and(|s| s.hwnd == hw) {
                    *p = None;
                    PANEL_HW.store(0, Ordering::SeqCst);
                }
            });
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

/// A change the user makes in the panel; the whole history is persisted when anything changed.
unsafe fn edit(hw: HWND, change: impl FnOnce(&mut Vec<Entry>)) {
    let changed = HIST.with_borrow_mut(|v| {
        let before = saved::pack(v);
        change(v);
        saved::pack(v) != before
    });
    if changed {
        HIST.with_borrow(|v| saved::write(v));
    }
    resize_and_repaint(hw);
}
