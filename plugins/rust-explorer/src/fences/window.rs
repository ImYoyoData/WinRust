use super::*;
use windows::Win32::System::Ole::RevokeDragDrop;

// ---------- the window ----------

/// Hovering a sheet tab switches to that sheet while the fence allows it, unless a capture (drag/marquee/scroll),
/// an open inline name box or the folded seam is in the way.
unsafe fn hover_switch_tab(h: HWND, i: usize, pt: POINT) {
    unsafe {
    if !GetCapture().is_null() || tab_edit_open() { return; }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
    if w <= 0 || ht <= fold_strip_h() { return; }
    let switched = FENCES.lock().ok().is_some_and(|mut fences| {
        let Some(f) = fences.get_mut(i) else { return false; };
        if !f.hover_switch { return false; }
        let active = f.active;
        let scroll = ensure_active_visible(w, ht, f.sheets.len(), active, f.tab_scroll.get(), f.tab_pos);
        if scroll != f.tab_scroll.get() { f.tab_scroll.set(scroll); }
        let layout = fence_layout(w, ht, f.sheets.len(), scroll, f.tab_pos);
        let Some(k) = hover_switch_index(&layout, active, pt, f.hover_switch) else { return false; };
        f.active = k;
        f.sel.borrow_mut().clear();
        f.scroll.set(0);
        slide_sheet(&*f, k as i32 - active as i32);
        true
    });
    if switched {
        save();
        ensure_timer(h);
        InvalidateRect(h, ptr::null(), 0);
    }
    }
}

pub(crate) unsafe extern "system" fn fence_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::ui::at_dpi_of(h, || unsafe { fence_message(h, m, wp, lp) }) // at the scale of the fence's own monitor
}
unsafe fn fence_message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
    let i = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
    match m {
        // the popup menus are owner-drawn: their rows are measured and painted through the host window
        WM_DRAWITEM | WM_MEASUREITEM if menu::message(h, m, lp) => 1,
        WM_TIMER if wp == ANIM_TIMER_ID => { tick(h, i); 0 }
        WM_MOUSEWHEEL => {
            let screen = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            let mut pt = screen;
            ScreenToClient(h, &mut pt);
            let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
            if wheel_at(h, i, pt, delta) { return 0; }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_MOUSELEAVE => { on_mouse_leave(h, i); 0 }
        // the rename box is a popup owned by the fence: its WM_CTLCOLOREDIT comes here, not to the edit's subclass
        WM_CTLCOLOREDIT => {
            let c = colors();
            let dc = wp as HDC;
            SetTextColor(dc, c.text);
            SetBkColor(dc, rename_bg(&c));
            EDIT_BRUSH.get() as LRESULT
        }
        // resizing goes through the system's own non-client hit test: the edges then answer regardless of what the
        // layered pixels hold there. lParam is in SCREEN coordinates, while the window size is in client pixels.
        // Only the outer grip resizes; the title bar stays client area for the fence's own move tracking (a drag
        // that ends over another fence merges into it), including the blank space after the tabs and "+".
        // Activation from a click or SetFocus may try to raise an owned popup above normal applications. A fence is a
        // wallpaper-level widget: clamp every z-order change back to the bottom of the non-bottommost windows.
        WM_WINDOWPOSCHANGING => {
            if lp != 0 {
                let pos = &mut *(lp as *mut WINDOWPOS);
                if pos.flags & SWP_NOZORDER == 0 { pos.hwndInsertAfter = HWND_BOTTOM; }
            }
            0
        }
        WM_NCHITTEST => {
            let fixed = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.locked || f.collapsed)).unwrap_or(false);
            if fixed { return HTCLIENT as LRESULT; }
            let screen = mouse_point(lp);
            let mut origin = POINT { x: 0, y: 0 };
            ClientToScreen(h, &mut origin);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            fence_hit_test(screen, origin, rc.right - rc.left, rc.bottom - rc.top, sc(EDGE).max(6)) as LRESULT
        }
        WM_GETMINMAXINFO => {
            if lp != 0 {
                let mm = &mut *(lp as *mut MINMAXINFO);
                let min_w = FENCES.lock().map(|f| f.get(i).map(|f| min_fence_width_at(f.tab_pos)).unwrap_or_else(|| min_fence_width(1))).unwrap_or_else(|_| min_fence_width(1));
                mm.ptMinTrackSize.x = min_w;
            }
            0
        }
        WM_SIZING => handle_fence_sizing(i, wp, lp),
        // the bar's colour or opacity changed: repaint at once (the broadcast reaches owned popups too)
        m if m == winrust_common::style::msg() => { winrust_common::style::reload(); menu::invalidate(); InvalidateRect(h, ptr::null(), 0); 0 }
        // the system move/resize ended, and every size change in between: keep the stored geometry in step
        WM_EXITSIZEMOVE => { exit_size_move(h, i); 0 }
        WM_SIZE => { note_size(h, i, wp, lp); 0 }
        WM_DISPLAYCHANGE => { reconcile_monitors(); 0 }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF) as u32;
            if new_dpi > 0 {
                let mut changed = false;
                if let Ok(mut fences) = FENCES.lock() {
                    if let Some(f) = fences.get_mut(i) {
                        let old = f.dpi.get();
                        let ratio = if old > 0 && old != new_dpi { new_dpi as f32 / old as f32 } else { 1.0 };
                        // Keep the fence's logical size across monitors with different scaling, and use Windows'
                        // suggested position (clamped to the new monitor) so coordinates stay physical virtual-screen.
                        let fw = ((f.w as f32) * ratio).round().max(min_fence_width_at(f.tab_pos) as f32) as i32;
                        let fh = ((f.h as f32) * ratio).round().max(min_fence_height_at(f.tab_pos) as f32) as i32;
                        let (nx, ny) = if lp != 0 {
                            let sug = &*(lp as *const RECT);
                            let m = monitors();
                            place_in_monitors(sug.left, sug.top, fw, fh, &m, false)
                        } else {
                            let m = monitors();
                            place_in_monitors(f.x, f.y, fw, fh, &m, true)
                        };
                        f.x = nx; f.y = ny; f.w = fw; f.h = fh;
                        f.dpi.set(new_dpi);
                        let _ = sync_fence_scroll(f, f.w, f.h);
                        changed = true;
                    }
                }
                if changed { save(); apply_geometry(h, i); InvalidateRect(h, ptr::null(), 0); }
            }
            0
        }
        WM_RENAME_TAB => { match lp { 1 => open_fence_title_edit(h, wp), 2 => open_rule_edit(h, wp), _ => open_tab_edit(h, wp) } 0 }
        WM_PAINT => {
            // a layered window: the paint validates the region and draws the whole surface through UpdateLayeredWindow
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            EndPaint(h, &ps);
            if !dc.is_null() { paint(h, i); }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            lower_fence(h); // focus must not bring a fence over application windows
            let pt = mouse_point(lp);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            // the live client size, not the saved one: the two drift apart while a drag is in progress
            let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
            // the folded seam only waits to be hovered: its invisible rows must not press controls or rename the fence
            if ht <= fold_strip_h() { return 0; }
            let n = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.items.len())).unwrap_or(0);
            // the edges resize through WM_NCHITTEST (the system), so only the client area arrives here
            clear_selections(); // pressing a tab, a control, blank title/body or the tab strip cancels item highlights
            let (nsheets, active, tab_scroll, locked, tab_pos) = FENCES.lock().map(|f| f.get(i).map(|f| (f.sheets.len(), f.active, f.tab_scroll.get(), f.locked, f.tab_pos)).unwrap_or((0, 0, 0, false, TabPos::Top))).unwrap_or((0, 0, 0, false, TabPos::Top));
            let scrolled = ensure_active_visible(w, ht, nsheets, active, tab_scroll, tab_pos);
            if scrolled != tab_scroll { if let Ok(f) = FENCES.lock() { if let Some(f) = f.get(i) { f.tab_scroll.set(scrolled); } } }
            let layout = fence_layout(w, ht, nsheets, scrolled, tab_pos);
            if let Some(ctrl) = control_at(&layout, pt) {
                match ctrl {
                    TitleControl::Fold => toggle_collapsed(h, i),
                    TitleControl::Lock => {
                        if let Ok(mut f) = FENCES.lock() { if let Some(f) = f.get_mut(i) { f.locked = !f.locked; } }
                        save();
                        InvalidateRect(h, ptr::null(), 0);
                    }
                    TitleControl::Plus if !locked => {
                        trace("down plus");
                        let added = FENCES.lock().ok().and_then(|mut f| {
                            let f = f.get_mut(i)?;
                            if f.sheets.len() >= MAX_SHEETS { return None; }
                            let n = f.sheets.len() + 1;
                            f.sheets.push(Sheet::new(&default_sheet_title(n)));
                            f.active = f.sheets.len() - 1;
                            f.sel.borrow_mut().clear();
                            f.scroll.set(0);
                            Some(())
                        });
                        if added.is_some() { fit_min_width(h, i); save(); InvalidateRect(h, ptr::null(), 0); }
                    }
                    _ => {}
                }
                return 0;
            }
            if let Some(k) = tab_at(&layout, pt) {
                trace(&format!("fence{i} down tab{k}"));
                // commit an open rename before the active tab changes, else its deferred focus-loss commit would land on tab k
                close_tab_edit(true);
                let switched = FENCES.lock().ok().is_some_and(|mut f| f.get_mut(i).is_some_and(|f| {
                    let old = f.active;
                    let switched = old != k;
                    f.active = k;
                    f.sel.borrow_mut().clear();
                    f.scroll.set(0);
                    if switched { slide_sheet(f, k as i32 - old as i32); }
                    switched
                }));
                if switched { save(); ensure_timer(h); } // remember where each fence was left, beyond this session
                InvalidateRect(h, ptr::null(), 0);
                if !locked {
                    // a plain click switches here; moving past the drag threshold turns the press into a sheet drag
                    let mut sp = pt; ClientToScreen(h, &mut sp);
                    *SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(SheetDrag {
                        fence: i, from: k, start_x: sp.x, start_y: sp.y,
                        grab_x: pt.x - layout.tabs[k].left, grab_y: pt.y - layout.tabs[k].top, dragging: false, target: None,
                    });
                    SetCapture(h);
                }
                return 0;
            }
            if pt.y < title_h() {
                if locked { return 0; }
                // the title row: move the fence. The track stores SCREEN coordinates: the window moves under the
                // pointer during the drag, so client coordinates would shift with every step and the fence lagged
                let mut sp = pt; ClientToScreen(h, &mut sp);
                let mut origin = POINT { x: 0, y: 0 };
                let mut wr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetWindowRect(h, &mut wr);
                origin.x = wr.left; origin.y = wr.top;
                *TRACK.lock().unwrap_or_else(|e| e.into_inner()) = Some((h as isize, 0, sp.x, sp.y, origin.x, origin.y, 0));
                SetCapture(h);
                return 0;
            }
            // a gap inside the tab strip (not a tab) or the side tab column's padding does nothing
            if pt.x >= layout.strip.left && pt.x < layout.strip.right && pt.y >= layout.strip.top && pt.y < layout.strip.bottom { return 0; }
            if !layout.horizontal && (pt.x < layout.body.left || pt.x >= layout.body.right) && pt.y >= title_h() { return 0; }
            if begin_scroll_drag(h, i, pt) { SetCapture(h); return 0; }
            let scroll = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.scroll.get())).unwrap_or(0);
            let item_hit = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).and_then(|sh| item_at_scroll(pt, sh, layout.body, n, scroll)));
            if let Some(k) = item_hit {
                trace(&format!("fence{i} down item{k}"));
                let ctrl = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL as i32) < 0;
                let shift = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT as i32) < 0;
                if let Some(mut d) = press_item(i, k, ctrl, shift) {
                    let mut sp = pt; ClientToScreen(h, &mut sp);
                    d.start_x = sp.x; d.start_y = sp.y;
                    // pointer offset inside the first selected item's cell so the floating selection stays under the pointer
                    let (gx, gy) = FENCES.lock().ok().and_then(|f| {
                        let f = f.get(i)?;
                        let sh = f.sheets.get(f.active)?;
                        let anchor = f.sel.borrow().items.iter().copied().min().unwrap_or(k);
                        let (x, y, ..) = match sh.view {
                            View::Icons => icon_slot_scroll(anchor, layout.body, sh.scale, scroll),
                            View::List => { let (y, _) = list_slot_scroll(anchor, layout.body, scroll); (layout.body.left + PAD, y, 0, 0) }
                        };
                        Some((pt.x - x, pt.y - y))
                    }).unwrap_or((0, 0));
                    d.grab_offset = (gx, gy);
                    d.last_pt = pt;
                    *ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
                    SetCapture(h);
                }
                InvalidateRect(h, ptr::null(), 0);
                return 0;
            }
            if pt.x < layout.body.left || pt.x >= layout.body.right || pt.y < layout.body.top || pt.y >= layout.body.bottom { return 0; }
            clear_selections(); // blank body of a fence: same as clicking its chrome
            // Holding the left button on blank space starts a rubber-band selection over the active sheet's items.
            let start = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            *MARQUEE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Marquee { fence: i, start, current: start });
            SetCapture(h);
            trace(&format!("fence{i} down background -> marquee start ({},{})", start.x, start.y));
            InvalidateRect(h, ptr::null(), 0);
            0
        }
        WM_LBUTTONDBLCLK => {
            let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            // the live client size, exactly like the press and the paint: a saved width left behind by a resize
            // maps the same cell to another index, so the tail icon opened a different file
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
            if ht <= fold_strip_h() { return 0; }
            let (nsheets, active, tab_scroll, tab_pos) = FENCES.lock().map(|f| f.get(i).map(|f| (f.sheets.len(), f.active, f.tab_scroll.get(), f.tab_pos)).unwrap_or((0, 0, 0, TabPos::Top))).unwrap_or((0, 0, 0, TabPos::Top));
            let scrolled = ensure_active_visible(w, ht, nsheets, active, tab_scroll, tab_pos);
            let layout = fence_layout(w, ht, nsheets, scrolled, tab_pos);
            if control_at(&layout, pt).is_some() { return 0; }
            if tab_at(&layout, pt).is_some() { open_tab_edit(h, i); return 0; }
            // a double click on the main title row renames the fence (the fold control still folds it)
            if pt.y < title_h() { open_fence_title_edit(h, i); return 0; }
            if pt.x >= layout.strip.left && pt.x < layout.strip.right && pt.y >= layout.strip.top && pt.y < layout.strip.bottom { return 0; }
            let n = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.items.len())).unwrap_or(0);
            let hit = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| {
                f.sheets.get(f.active).and_then(|sh| item_at_scroll(pt, sh, layout.body, n, f.scroll.get()))
            }));
            if let Some(k) = hit {
                let target = (|| {
                    let f = FENCES.lock().ok()?;
                    let f = f.get(i)?;
                    let s = f.sheets.get(f.active)?;
                    let name = s.items.get(k)?.clone();
                    let path = item_path(s, &name);
                    let is_dir = path.is_dir();
                    pulse_item(f, k);
                    Some((path, is_dir))
                })();
                if let Some((path, is_dir)) = target {
                    ensure_timer(h);
                    InvalidateRect(h, ptr::null(), 0);
                    activate(h, path, is_dir);
                }
            }
            0
        }
        WM_RBUTTONUP => { context_menu(h, i, POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 }); 0 }
        // a right click on the title bar or an edge (non-client after WM_NCHITTEST) opens the same menu
        WM_NCRBUTTONUP => {
            let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(h, &mut pt);
            context_menu(h, i, pt);
            0
        }
        WM_SETCURSOR => {
            let sheet_dragging = SHEET_DRAG.lock().map(|d| d.as_ref().is_some_and(|d| d.dragging)).unwrap_or(false);
            let item_dragging = ITEM_DRAG.lock().map(|d| d.as_ref().is_some_and(|d| d.dragging)).unwrap_or(false);
            if sheet_dragging || item_dragging { SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL)); 1 } else { DefWindowProcW(h, m, wp, lp) }
        }
        WM_MOUSEMOVE => {
            note_hover_move(h, i);
            hover_switch_tab(h, i, mouse_point(lp));
            if scroll_drag_active() {
                let pt = mouse_point(lp);
                if update_scroll_drag(h, i, pt.y) { return 0; }
            }
            if update_marquee_move(h, i, lp) { return 0; }
            if update_item_drag_move(h, i, lp) { return 0; }
            if update_sheet_drag_move(h, i, lp) { return 0; }
            // re-entrancy guard: SetWindowPos below can dispatch messages back into this proc while the track state
            // is away; the async position change keeps the sync SendMessage path out of the drag entirely
            if IN_MOVE.swap(true, Relaxed) { return 0; }
            let track = TRACK.lock().unwrap_or_else(|e| e.into_inner()).take();
            // only the move is tracked by hand (a drag that ends over another fence merges into it); the resize
            // is the system's (WM_NCHITTEST's HT edges), (x0,y0) = the pointer's screen point at press,
            // (w0,h0) = the window's screen origin then
            if let Some((hwnd, mode, x0, y0, w0, h0, _)) = track {
                let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                let mut sp = pt; ClientToScreen(h, &mut sp);
                let (nx, ny) = snapped_move_origin(h, i, w0 + (sp.x - x0), h0 + (sp.y - y0));
                let _ = SetWindowPos(h, ptr::null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS);
                if let Ok(mut f) = FENCES.lock() { if let Some(f) = f.get_mut(i) { f.x = nx; f.y = ny; } }
                TRACK.lock().unwrap_or_else(|e| e.into_inner()).replace((hwnd, mode, x0, y0, w0, h0, 0));
                IN_MOVE.store(false, Relaxed);
                return 0;
            }
            IN_MOVE.store(false, Relaxed);
            0
        }
        WM_KEYDOWN => {
            let vk = wp as u16;
            let ctrl = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL as i32) < 0;
            if vk == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN {
                let selected = selection_indices(i);
                if !selected.is_empty() { open_items(h, i, &selected); return 0; }
            } else if vk == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE {
                clear_selections();
                return 0;
            } else if ctrl && vk == b'A' as u16 {
                select_all_items(i);
                return 0;
            } else if !ctrl {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(h, &mut rc);
                let (scroll, max) = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| (f.scroll.get(), max_scroll_of(f, rc.right, rc.bottom)))).unwrap_or((0, 0));
                if max > 0 {
                    if let Some(next) = scroll_after_key(scroll, vk, max) {
                        if next != scroll { if let Ok(f) = FENCES.lock() { if let Some(f) = f.get(i) { f.scroll.set(next); } } InvalidateRect(h, ptr::null(), 0); }
                        return 0;
                    }
                }
            }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => { clear_selections(); DefWindowProcW(h, m, wp, lp) }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            trace(&format!("up/capturechanged msg={m}"));
            if end_scroll_drag() {
                if m == WM_LBUTTONUP { ReleaseCapture(); }
                return 0;
            }
            // ReleaseCapture() dispatches WM_CAPTURECHANGED synchronously back into this proc: both states are taken
            // and every lock dropped BEFORE releasing, so the re-entrant arm does not deadlock or finish twice.
            let marquee = MARQUEE.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(q) = marquee {
                if q.fence == i {
                    if m == WM_LBUTTONUP { ReleaseCapture(); on_capture_released(h, i); }
                    return 0;
                }
            }
            let item_drag = ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(d) = item_drag {
                if m == WM_LBUTTONUP {
                    if d.dragging {
                        let pt = mouse_point(lp);
                        let mut drop = pt; ClientToScreen(h, &mut drop);
                        // Over an unselected cell of this same fence: manually reposition the dragged selection.
                        // Over the dragged cells themselves: no-op. Outside all fences on the desktop: release.
                        if let Some(target) = item_reorder_target(i, pt, drop) { reorder_items_at(h, i, target); }
                        else { finish_item_drag(h, i, drop); }
                        // live drag reordering already changed the sheet order; always persist the final arrangement
                        save();
                    } else if d.collapse_on_up {
                        if let Ok(mut fences) = FENCES.lock() {
                            if let Some(f) = fences.get_mut(i) { f.sel.borrow_mut().select_only(d.item); }
                        }
                        InvalidateRect(h, ptr::null(), 0);
                    }
                    ReleaseCapture();
                    on_capture_released(h, i);
                } else if d.dragging {
                    invalidate_fence(i);
                }
                return 0;
            }
            let sheet = SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(d) = sheet {
                if let Some(SheetDrop::Fence { fence, .. }) = d.target { if fence != i { invalidate_fence(fence); } }
                if m == WM_LBUTTONUP {
                    if d.dragging {
                        let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                        let mut drop = pt;
                        ClientToScreen(h, &mut drop);
                        let destroyed = drop_dragged_sheet(h, i, d, drop);
                        if !destroyed { ReleaseCapture(); }
                    } else {
                        ReleaseCapture();
                    }
                    if GetCapture().is_null() { on_capture_released(h, i); }
                } else if d.dragging {
                    invalidate_fence(i);
                }
                return 0;
            }
            let track = TRACK.lock().unwrap_or_else(|e| e.into_inner()).take();
            if m == WM_LBUTTONUP {
                if let Some((_, mode, _, _, wx, wy, _)) = track {
                    // a move that ends over another fence merges into it: the sheets go there, this fence goes away.
                    // An over-capacity merge is refused and already restored to (wx, wy); persist that original place.
                    match if mode == 0 { merge_if_over(h, i, (wx, wy)) } else { MergeAttempt::NoTarget } {
                        MergeAttempt::Merged => return 0,
                        MergeAttempt::Full => { save(); ReleaseCapture(); on_capture_released(h, i); return 0; }
                        MergeAttempt::NoTarget => {}
                    }
                    save();
                    ReleaseCapture();
                    on_capture_released(h, i);
                }
            }
            0
        }
        WM_DESTROY => { trace("fence destroy"); let _ = RevokeDragDrop(windows::Win32::Foundation::HWND(h)); 0 }
        _ => DefWindowProcW(h, m, wp, lp),
    }
    }
}
