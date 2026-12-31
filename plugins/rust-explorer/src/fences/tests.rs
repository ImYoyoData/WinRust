    use super::*;
    use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE};

    fn fence_with(items: &[&str]) -> Fence {
        let mut s = Sheet::new("f");
        s.items = items.iter().map(|s| s.to_string()).collect();
        Fence::new(vec![s], 0, 10, 20, 300, 260)
    }

    fn fence_titles(titles: &[&str]) -> Fence {
        let mut f = fence_with(&[]);
        f.sheets = titles.iter().map(|t| Sheet::new(t)).collect();
        f
    }

    fn titles(f: &Fence) -> Vec<String> { f.sheets.iter().map(|s| s.title.clone()).collect() }

    #[test]
    fn dragging_items_to_another_fence_moves_their_names() {
        let names = |f: &Fence, s: usize| f.sheets[s].items.clone();
        let mut fences = vec![fence_with(&["a", "b", "c"]), fence_with(&["x", "b"])];
        // before "x" in the other fence; "b" is already there, so it only leaves the source
        assert_eq!(move_items(&mut fences, 0, &[1, 0], 1, 0, Some(0)), 2);
        assert_eq!(names(&fences[0], 0), ["c"]);
        assert_eq!(names(&fences[1], 0), ["a", "x", "b"]);
        // the same sheet, a sheet that is not there and a folder mirror take nothing
        assert_eq!(move_items(&mut fences, 0, &[0], 0, 0, None), 0);
        assert_eq!(move_items(&mut fences, 0, &[0], 1, 5, None), 0);
        fences[1].sheets.push(Sheet::new("tab"));
        fences[1].sheets[1].folder = Some(std::path::PathBuf::from("C:\\x"));
        assert_eq!(move_items(&mut fences, 0, &[0], 1, 1, None), 0);
        assert_eq!(names(&fences[0], 0), ["c"]);
        // another tab of the same fence, appended
        fences[1].sheets[1].folder = None;
        assert_eq!(move_items(&mut fences, 1, &[0], 1, 1, None), 1);
        assert_eq!(names(&fences[1], 1), ["a"]);
    }

    #[test]
    fn only_a_tab_itself_is_a_drop_tab() {
        ui::set_dpi(96);
        let layout = title_layout(400, 2, 0);
        let at = |r: RECT| POINT { x: r.left + 1, y: r.top + 1 };
        assert_eq!(tab_at(&layout, at(layout.tabs[0])), Some(0));
        assert_eq!(tab_at(&layout, at(layout.tabs[1])), Some(1));
        assert_eq!(tab_at(&layout, POINT { x: 0, y: 0 }), None);
        let plus = control_rect(&layout, TitleControl::Plus);
        assert_eq!(tab_at(&layout, at(plus)), None);
        assert_eq!(control_at(&layout, POINT { x: plus.left + 2, y: plus.top + 2 }), Some(TitleControl::Plus));
        assert_eq!(control_at(&layout, POINT { x: layout.tabs[0].left + 2, y: layout.tabs[0].top + 2 }), None);
    }

    #[test]
    fn each_fence_remembers_its_active_sheet_and_old_files_keep_the_last() {
        ui::set_dpi(96);
        let mut a = fence_titles(&["A", "B", "C"]);
        a.active = 1;
        let mut b = fence_titles(&["X", "Y"]);
        b.active = 0;
        b.w = 400;
        let text = save_text(&[a, b]);
        assert!(text.contains("fence\t10\t20\t300\t260\nactive\t1\nsheet\tA"));
        assert!(text.contains("fence\t10\t20\t400\t260\nactive\t0\nsheet\tX"));
        let back = load_text(&text);
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].active, titles(&back[0])), (1, vec!["A".to_string(), "B".into(), "C".into()]));
        assert_eq!((back[1].active, titles(&back[1])), (0, vec!["X".to_string(), "Y".into()]));
        // a stale index is clamped to a real tab
        assert_eq!(load_text(&text.replacen("active\t1", "active\t99", 1))[0].active, 2);
        // files written before the active line existed keep the old last-sheet behaviour
        let old = "fence\t10\t20\t400\t300\nsheet\tA\titems\ticons\t100\nsheet\tB\titems\ticons\t100\n";
        assert_eq!(load_text(old)[0].active, 1);
    }

    #[test]
    fn tabs_reorder_within_their_own_fence() {
        ui::set_dpi(96);
        let mut f = fence_titles(&["A", "B", "C", "D"]);
        f.active = 0;
        let mut fences = vec![f];
        let moved = move_sheet(&mut fences, 0, 0, 0, 2).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (0, 2, 0));
        assert_eq!(titles(&fences[0]), ["B", "C", "A", "D"]);
        assert_eq!(fences[0].active, 2); // selection follows the moved sheet
        let moved = move_sheet(&mut fences, 0, 2, 0, 0).unwrap();
        assert_eq!(moved.at, 0);
        assert_eq!(titles(&fences[0]), ["A", "B", "C", "D"]);
        assert_eq!(fences[0].active, 0);
        assert!(move_sheet(&mut fences, 0, 1, 0, 1).is_none());
        assert!(move_sheet(&mut fences, 0, 1, 0, 4).is_none());
        assert_eq!(titles(&fences[0]), ["A", "B", "C", "D"]);
    }

    #[test]
    fn a_dragged_tab_can_join_another_fence_and_takes_the_focus_there() {
        let mut a = fence_titles(&["A", "B", "C"]);
        a.active = 1;
        a.hwnd.set(11);
        let b = Fence { hwnd: std::cell::Cell::new(22), ..fence_titles(&["X", "Y"]) };
        let mut fences = vec![a, b];
        let moved = move_sheet(&mut fences, 0, 1, 1, 1).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (1, 1, 0));
        assert_eq!(titles(&fences[0]), ["A", "C"]);
        assert_eq!(fences[0].active, 1); // the next sheet takes the gap left behind
        assert_eq!(titles(&fences[1]), ["X", "B", "Y"]);
        assert_eq!(fences[1].active, 1);
        // moving the last sheet back to the end of the first fence
        let moved = move_sheet(&mut fences, 1, 2, 0, 2).unwrap();
        assert_eq!(moved.target, 0);
        assert_eq!(titles(&fences[0]), ["A", "C", "Y"]);
        assert_eq!(fences[0].active, 2);
        assert_eq!(titles(&fences[1]), ["X", "B"]);
        assert_eq!(fences[1].active, 1);
    }

    #[test]
    fn a_single_sheet_fence_moves_as_a_whole_into_another() {
        let a = Fence { hwnd: std::cell::Cell::new(123), ..fence_titles(&["S"]) };
        let b = Fence { hwnd: std::cell::Cell::new(456), ..fence_titles(&["X", "Y"]) };
        let mut fences = vec![a, b];
        let moved = move_sheet(&mut fences, 0, 0, 1, 2).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (0, 2, 123));
        assert_eq!(fences.len(), 1);
        assert_eq!(titles(&fences[0]), ["X", "Y", "S"]);
        assert_eq!(fences[0].active, 2);
        assert_eq!(fences[0].hwnd.get(), 456);
    }

    #[test]
    fn a_full_fence_refuses_a_dropped_sheet_without_changing_either() {
        let mut src = fence_titles(&["A", "B"]);
        src.active = 1;
        let mut full = fence_with(&[]);
        full.sheets = (0..MAX_SHEETS).map(|k| Sheet::new(&format!("T{k}"))).collect();
        let mut fences = vec![src, full];
        assert!(move_sheet(&mut fences, 0, 1, 1, 0).is_none());
        assert_eq!(titles(&fences[0]), ["A", "B"]);
        assert_eq!(fences[0].active, 1);
        assert_eq!(fences[1].sheets.len(), MAX_SHEETS);
        // reordering inside a full fence still works
        assert!(move_sheet(&mut fences, 1, 0, 1, MAX_SHEETS - 1).is_some());
        assert_eq!(fences[1].active, MAX_SHEETS - 1);
    }

    #[test]
    fn tearing_a_sheet_off_makes_a_new_fence_and_keeps_the_neighbour_active() {
        let mut f = fence_titles(&["A", "B", "C"]);
        f.active = 1;
        f.w = 500;
        f.h = 400;
        let mut fences = vec![f];
        let idx = detach_sheet_at(&mut fences, 0, 1, 100, 200, 500, 400).unwrap();
        assert_eq!(idx, 1);
        assert_eq!(titles(&fences[0]), ["A", "C"]);
        assert_eq!(fences[0].active, 1);
        assert_eq!(titles(&fences[1]), ["B"]);
        assert_eq!(fences[1].active, 0);
        assert_eq!((fences[1].x, fences[1].y, fences[1].w, fences[1].h), (100, 200, 500, 400));
        // tearing the other draggable sheet leaves [A] alone; a one-sheet fence cannot be torn further
        let idx2 = detach_sheet_at(&mut fences, 0, 1, 10, 20, 500, 400).unwrap();
        assert_eq!(titles(&fences[0]), ["A"]);
        assert_eq!(fences[0].active, 0);
        assert_eq!(titles(&fences[idx2]), ["C"]);
        assert!(detach_sheet_at(&mut fences, 0, 0, 0, 0, 500, 400).is_none());
        assert_eq!(fences.len(), 3);
        assert_eq!(titles(&fences[0]), ["A"]);
        let mut single = vec![fence_titles(&["only"])];
        assert!(detach_sheet_at(&mut single, 0, 0, 0, 0, 320, 260).is_none());
        assert_eq!(single.len(), 1);
    }

    #[test]
    fn drop_slots_use_tab_centres_and_tear_off_fences_stay_on_screen() {
        ui::set_dpi(96);
        let layout = title_layout(400, 3, 0);
        let centre = |k: usize| POINT { x: layout.tabs[k].left + tab_width(k) / 2, y: layout.tabs[k].top + 2 };
        assert_eq!(insert_slot(&layout, POINT { x: 0, y: layout.tabs[0].top + 2 }), 0);
        assert_eq!(insert_slot(&layout, centre(0)), 0);
        assert_eq!(insert_slot(&layout, POINT { x: centre(0).x + 1, y: centre(0).y }), 1);
        assert_eq!(insert_slot(&layout, POINT { x: centre(1).x - 1, y: centre(1).y }), 1);
        assert_eq!(insert_slot(&layout, POINT { x: centre(2).x + 1, y: centre(2).y }), 3);
        assert_eq!(insert_slot(&layout, POINT { x: 10_000, y: centre(2).y }), 3);
        assert_eq!(reorder_index(0, 0), None);
        assert_eq!(reorder_index(0, 1), None);
        assert_eq!(reorder_index(0, 2), Some(1));
        assert_eq!(reorder_index(2, 0), Some(0));
        assert_eq!(reorder_index(2, 2), None);
        assert_eq!(reorder_index(2, 3), None);
        let mx = |s| marker_rect(&layout, s).left;
        assert!(mx(0) < mx(1) && mx(1) < mx(3));
        assert!(!drag_passed(4, -4, 4, 4));
        assert!(drag_passed(5, 0, 4, 4));
        assert!(drag_passed(0, -5, 4, 4));
        assert_eq!(detached_position(-100, -50, 400, 300, 0, 0, 1920, 1080), (0, 0));
        assert_eq!(detached_position(1800, 1000, 400, 300, 0, 0, 1920, 1080), (1520, 780));
        assert_eq!(detached_position(500, 400, 2500, 1400, 0, 0, 1920, 1080), (0, 0));
    }

    #[test]
    fn only_the_grip_resizes_and_each_side_uses_its_own_axis() {
        ui::set_dpi(96);
        let (w, h, edge) = (400, 300, 6);
        // a real on-screen window origin: WM_NCHITTEST reports screen coordinates, not client ones
        let origin = POINT { x: 820, y: 224 };
        let hit = |x: i32, y: i32| fence_hit_test(POINT { x: origin.x + x, y: origin.y + y }, origin, w, h, edge);
        assert_eq!(hit(200, 150), HTCLIENT);
        assert_eq!(hit(w / 2, h / 2), HTCLIENT);
        assert_eq!(hit(w - edge - 1, h / 2), HTCLIENT);
        assert_eq!(hit(w - edge, h / 2), HTRIGHT);
        assert_eq!(hit(w - 1, h - edge - 1), HTRIGHT);
        assert_eq!(hit(w / 2, h - edge), HTBOTTOM);
        assert_eq!(hit(w - edge - 1, h - 1), HTBOTTOM);
        assert_eq!(hit(w / 2, 0), HTTOP);
        assert_eq!(hit(0, h / 2), HTLEFT);
        assert_eq!(hit(0, 0), HTTOPLEFT);
        assert_eq!(hit(w - 1, 0), HTTOPRIGHT);
        assert_eq!(hit(0, h - 1), HTBOTTOMLEFT);
        assert_eq!(hit(w - 1, h - 1), HTBOTTOMRIGHT);
        assert_eq!(hit(w - edge, h - edge), HTBOTTOMRIGHT);
        // the blank title bar stays client area: it drags the fence and shows the arrow, never a resize pointer
        assert_eq!(hit(w - 90, 15), HTCLIENT);
        assert_eq!(hit(w - edge - 1, 15), HTCLIENT);
        assert_eq!(hit(10, 15), HTCLIENT);
        assert_eq!(hit(w - edge, 15), HTRIGHT);
    }

    #[test]
    fn minimum_width_is_bounded_and_many_tabs_scroll_instead_of_pushing_controls_out() {
        ui::set_dpi(96);
        let controls = 3 * sc(CTRL_W) + 2 * sc(TAB_GAP);
        let expected = sc(TITLE_INSET) + sc(48) + sc(TAB_DRAG_GAP) + controls + sc(EDGE).max(6) + sc(TITLE_INSET);
        assert_eq!(min_fence_width(1), expected);
        assert_eq!(min_fence_width(5), expected, "extra tabs never widen the fence");
        assert_eq!(min_fence_width(32), expected);
        assert!(min_fence_width_at(TabPos::Left) > expected && min_fence_width_at(TabPos::Right) > expected);
        // every pinned control stays reachable even when 32 categories overflow the strip
        let layout = title_layout(expected, 32, 0);
        assert!(layout.max_scroll > 0, "many tabs overflow into the scrollable strip");
        for c in [TitleControl::Fold, TitleControl::Lock, TitleControl::Plus] {
            let r = control_rect(&layout, c);
            assert!(r.left >= sc(TITLE_INSET), "{c:?} inside the title row");
            assert!(r.right <= expected - sc(EDGE).max(6), "{c:?} clear of the right resize grip");
        }
        assert_eq!(control_at(&layout, POINT { x: layout.controls[0].1.left + 1, y: layout.controls[0].1.top + 1 }), Some(TitleControl::Fold));
        // the whole tab bar is one tab plus the controls: a many-category fence fits a narrow screen
        ui::set_dpi(192);
        assert_eq!(min_fence_width(32), 2 * expected);
        // horizontal tabs sit in a second row below the title, not inside it
        ui::set_dpi(96);
        let l = fence_layout(400, 300, 2, 0, TabPos::Top);
        assert!(l.tabs[0].top >= title_h(), "tabs start below the title row");
        assert!(l.body.top >= l.tabs[0].bottom, "body starts below the tab row");
        let side = fence_layout(400, 300, 2, 0, TabPos::Left);
        assert!(side.tabs[0].left < side.body.left && side.body.left > 0);
        let right = fence_layout(400, 300, 2, 0, TabPos::Right);
        assert!(right.tabs[0].right > right.body.right && right.body.right < 400);
        let bottom = fence_layout(400, 300, 2, 0, TabPos::Bottom);
        assert!(bottom.tabs[0].top >= bottom.body.bottom);
    }

    #[test]
    fn a_narrow_saved_fence_widens_to_its_tab_bar() {
        ui::set_dpi(96);
        let mut s = String::from("fence\t10\t20\t40\t20\n");
        for k in 0..5 { s.push_str(&format!("sheet\t{k}\titems\ticons\t100\n")); }
        let fences = load_text(&s);
        assert_eq!(fences.len(), 1);
        assert_eq!(fences[0].w, min_fence_width_at(TabPos::Top));
        assert_eq!(fences[0].h, sc(80));
    }

    #[test]
    fn fences_survive_a_save_load_round_trip() {
        let mut s = Sheet::new("资料");
        s.folder = Some(PathBuf::from(r"D:\docs"));
        s.view = View::List;
        s.scale = 125;
        let mut f = fence_with(&["微信.lnk", "报告.docx"]);
        f.x = 12; f.y = 34; f.w = 400; f.h = 300;
        f.opacity = Some(40);
        f.locked = true;
        f.collapsed = true;
        f.sheets.push(s);
        let back = load_text(&save_text(&[f]));
        assert_eq!(back.len(), 1);
        let f = &back[0];
        assert_eq!((f.x, f.y, f.w, f.h), (12, 34, 400, 300));
        assert_eq!((f.opacity, f.locked, f.collapsed), (Some(40), true, true));
        assert_eq!(f.sheets.len(), 2);
        assert_eq!(f.sheets[0].items, ["微信.lnk", "报告.docx"]);
        assert_eq!(f.sheets[0].scale, desktop::desktop_scale()); // a new sheet starts at the desktop's size
        assert_eq!(f.sheets[1].folder.as_deref(), Some(Path::new(r"D:\docs")));
        assert_eq!(f.sheets[1].view, View::List);
        assert_eq!(f.sheets[1].scale, 125);
    }

    #[test]
    fn an_empty_file_loads_nothing_and_bad_lines_are_skipped() {
        assert!(load_text("").is_empty());
        assert!(load_text("fence\t1\t2\nsheet\nitem\nrubbish").iter().all(|f| f.sheets.is_empty()));
    }

    #[test]
    fn old_pixel_sizes_map_onto_the_desktop_presets() {
        assert_eq!(parse_scale("16"), 75);
        assert_eq!(parse_scale("32"), 100);
        assert_eq!(parse_scale("48"), 125);
        assert_eq!(parse_scale("85"), 85);
        assert_eq!(parse_scale("junk"), 100);
    }

    #[test]
    fn a_bar_colour_is_dark_or_light_by_its_luminance() {
        assert!(luminance(0x101010) < 0.5);
        assert!(luminance(0xF0F0F0) > 0.5);
    }

    #[test]
    fn a_whole_fence_merge_is_atomic_when_the_combined_tab_count_exceeds_the_limit() {
        let mut src = fence_titles(&["A", "B"]);
        src.active = 1;
        src.sel.borrow_mut().select_only(1);
        let mut dst = fence_titles(&[]);
        dst.sheets = (0..MAX_SHEETS - 1).map(|k| Sheet::new(&format!("T{k}"))).collect(); // 31 sheets: one slot left
        dst.active = MAX_SHEETS - 2;
        let before_dst = titles(&dst);
        let mut fences = vec![src, dst];
        // 31 + 2 = 33 > 32: neither side loses or reorders anything.
        assert!(!merge_all_sheets(&mut fences, 0, 1));
        assert_eq!(titles(&fences[0]), ["A", "B"]);
        assert_eq!((fences[0].active, fences[0].sel.borrow().items.clone()), (1, vec![1]));
        assert_eq!(titles(&fences[1]), before_dst);
        assert_eq!(fences[1].active, MAX_SHEETS - 2);
        assert!(!merge_all_sheets(&mut fences, 1, 1)); // a fence never merges into itself
        assert_eq!(titles(&fences[1]), before_dst);
        // With exactly enough room the whole source is appended, in order, and the target activates its last sheet.
        fences[1].sheets.pop(); // 30 + 2 = 32
        assert!(merge_all_sheets(&mut fences, 0, 1));
        assert!(fences[0].sheets.is_empty());
        assert_eq!(fences[0].active, 0);
        let merged = titles(&fences[1]);
        assert_eq!(merged.len(), MAX_SHEETS);
        assert_eq!(&merged[merged.len() - 2..], ["A", "B"]);
        assert_eq!(fences[1].active, MAX_SHEETS - 1);
    }

    #[test]
    fn fence_item_drops_report_only_a_non_destructive_allowed_copy() {
        use windows::Win32::System::Ole::{DROPEFFECT_LINK, DROPEFFECT_MOVE};
        let all = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        assert_eq!(fence_drop_effect(all.0, true), DROPEFFECT_COPY);
        assert_eq!(fence_drop_effect(DROPEFFECT_COPY.0, true), DROPEFFECT_COPY);
        assert_eq!(fence_drop_effect(DROPEFFECT_MOVE.0, true), DROPEFFECT_NONE); // MOVE-only source: refuse, never claim MOVE
        assert_eq!(fence_drop_effect(DROPEFFECT_LINK.0, true), DROPEFFECT_NONE);
        assert_eq!(fence_drop_effect(all.0, false), DROPEFFECT_NONE); // duplicate, folder-mirror sheet or ineligible target
        let existing = vec!["A".to_string(), "B".to_string()];
        let incoming = vec!["B".to_string(), "C".to_string(), "C".to_string(), "D".to_string()];
        assert_eq!(new_names(&existing, &incoming), ["C", "D"]);
        let only_duplicates = vec!["B".to_string(), "A".to_string()];
        assert!(new_names(&existing, &only_duplicates).is_empty());
    }

    #[test]
    fn folder_drops_offer_copy_and_move_in_a_floating_menu() {
        use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE};
        ui::set_dpi(96);
        let (w, h) = menu_size();
        let rects = choice_rects(w, h);
        assert_eq!(rects.map(|(a, _)| a), [DropAction::Copy, DropAction::Move]);
        let (copy_r, move_r) = (rects[0].1, rects[1].1);
        assert!(copy_r.bottom < move_r.top, "the rows are stacked in the floating window");
        assert!(copy_r.left >= 0 && copy_r.top > 0 && move_r.right <= w && move_r.bottom <= h);
        let c = POINT { x: (copy_r.left + copy_r.right) / 2, y: (copy_r.top + copy_r.bottom) / 2 };
        let m = POINT { x: (move_r.left + move_r.right) / 2, y: (move_r.top + move_r.bottom) / 2 };
        assert_eq!(choice_hit(w, h, c), Some(DropAction::Copy));
        assert_eq!(choice_hit(w, h, m), Some(DropAction::Move));
        assert_eq!(choice_hit(w, h, POINT { x: c.x, y: copy_r.top - 1 }), None);
        assert_eq!(choice_hit(w, h, POINT { x: -1, y: c.y }), None);
        assert!(DropAction::Copy.allowed(DROPEFFECT_COPY.0));
        assert!(!DropAction::Copy.allowed(DROPEFFECT_MOVE.0));
        assert!(DropAction::Copy.allowed(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0));
        assert!(DropAction::Move.allowed(DROPEFFECT_MOVE.0));
        assert!(!DropAction::Move.allowed(DROPEFFECT_COPY.0));
    }

    #[test]
    fn the_menu_goes_right_of_a_list_row_and_meets_an_icon_folder_at_its_center_corner() {
        ui::set_dpi(96);
        let work = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        let size = menu_size();
        let icon = RECT { left: 15, top: 206, right: 31, bottom: 222 };
        let p = place_menu(View::List, icon, POINT { x: 20, y: 210 }, size, work);
        assert_eq!(p, (icon.right + sc(4), icon.top), "list mode puts the menu directly right of the list icon");
        assert!(p.0 + size.0 <= work.right);
        let center = RECT { left: 500, top: 300, right: 501, bottom: 301 };
        let p = place_menu(View::Icons, center, POINT { x: 500, y: 300 }, size, work);
        assert!(p.0 == 500 || p.0 + size.0 == 500, "a corner meets the icon center's x");
        assert!(p.1 == 300 || p.1 + size.1 == 300, "a corner meets the icon center's y");
        assert!(p.0 >= 0 && p.1 >= 0 && p.0 + size.0 <= 1000 && p.1 + size.1 <= 800);
        assert_eq!(place_menu(View::Icons, center, POINT { x: 480, y: 280 }, size, work), (500, 300), "away from the pointer");
        assert_eq!(place_menu(View::Icons, center, POINT { x: 520, y: 320 }, size, work), (500 - size.0, 300 - size.1));
        let edge = RECT { left: 980, top: 300, right: 981, bottom: 301 };
        let p = place_menu(View::Icons, edge, POINT { x: 979, y: 300 }, size, work);
        assert!(p.0 >= 0 && p.0 + size.0 <= 1000 && p.1 >= 0 && p.1 + size.1 <= 800, "flip to a corner that fits");
        assert!(p.0 == 980 || p.0 + size.0 == 980);
        assert!(p.1 == 300 || p.1 + size.1 == 300);
    }
    #[test]
    fn folder_drops_go_to_a_folder_item_or_the_mapped_folder() {
        ui::set_dpi(96);
        let (w, h) = (400, 300);
        let mut sh = Sheet::new("items");
        sh.items = vec!["docs".into(), "notes.txt".into()];
        let is_dir = |p: &Path| p.ends_with("docs");
        let (x, y, cw, ch) = icon_slot(0, w, sh.scale);
        let on_docs = POINT { x: x + cw / 2, y: y + ch / 2 };
        let got = folder_for_drop(&sh, w, h, on_docs, is_dir).unwrap();
        assert_eq!(got.0, item_path(&sh, "docs"));
        let px = sc(sh.px());
        assert_eq!((got.1.left, got.1.top), (x + (cw - px) / 2 + px / 2, y + sc(4) + px / 2), "the anchor is the icon graphic's centre");
        assert_eq!((got.1.right - got.1.left, got.1.bottom - got.1.top), (1, 1));
        sh.view = View::List;
        let got = folder_for_drop(&sh, w, h, POINT { x: PAD + 2, y: list_slot(0).0 + 2 }, is_dir).unwrap();
        assert_eq!(got.0, item_path(&sh, "docs"));
        let (ly, lh) = list_slot(0);
        let (lx, lpx) = (PAD + sc(3), sc(16));
        assert_eq!((got.1.left, got.1.top, got.1.right, got.1.bottom), (lx, ly + (lh - lpx) / 2, lx + lpx, ly + (lh + lpx) / 2), "list mode anchors on the 16 px list icon, not the whole row");
        sh.view = View::Icons;
        let (x, y, cw, ch) = icon_slot(1, w, sh.scale);
        let on_file = POINT { x: x + cw / 2, y: y + ch / 2 };
        assert!(folder_for_drop(&sh, w, h, on_file, is_dir).is_none());
        assert!(folder_for_drop(&sh, w, h, POINT { x: w - 1, y: h - 1 }, is_dir).is_none());
        let mut mirror = Sheet::new("mirror");
        mirror.items = vec!["leaf".into()];
        mirror.folder = Some(PathBuf::from(r"Z:\mirror"));
        let pt = POINT { x: w - 1, y: h - 1 };
        let got = folder_for_drop(&mirror, w, h, pt, is_dir).unwrap();
        assert_eq!(got.0, mirror.folder.clone().unwrap());
        assert_eq!((got.1.left, got.1.top), (pt.x, pt.y));
        assert!(folder_for_drop(&mirror, w, h, POINT { x: 10, y: title_h() - 1 }, is_dir).is_none());
    }

    #[test]
    fn a_choice_panel_opens_only_for_an_allowed_effect_and_clears_again() {
        drop_choice::close_all();
        let anchor = RECT { left: 20, top: 30, right: 100, bottom: 120 };
        let pointer = POINT { x: 25, y: 60 };
        assert!(!begin(0, PathBuf::from(r"C:\f"), anchor, pointer, windows::Win32::System::Ole::DROPEFFECT_LINK.0));
        assert!(state(0).is_none());
        let allowed = DROPEFFECT_COPY.0 | windows::Win32::System::Ole::DROPEFFECT_MOVE.0;
        assert!(begin(0, PathBuf::from(r"C:\f"), anchor, pointer, allowed));
        assert_eq!(state(0).map(|s| s.hot), Some(None));
        assert!(state(1).is_none());
        assert!(set_hot(0, Some(DropAction::Copy)));
        assert_eq!(state(0).and_then(|s| s.hot), Some(DropAction::Copy));
        assert!(!set_hot(0, Some(DropAction::Copy)));
        // sweeping onto another folder re-targets the same floating menu and clears the old hover
        let anchor2 = RECT { left: 140, top: 30, right: 220, bottom: 120 };
        assert!(begin(0, PathBuf::from(r"C:\g"), anchor2, pointer, allowed));
        let s = state(0).unwrap();
        assert_eq!(s.folder, PathBuf::from(r"C:\g"));
        assert_eq!((s.anchor.left, s.anchor.top), (anchor2.left, anchor2.top));
        assert_eq!(s.hot, None);
        assert!(!close(1));
        assert!(state(0).is_some());
        assert!(close(0));
        assert!(state(0).is_none());
    }

    #[test]
    fn a_drop_never_copies_a_folder_into_itself_or_moves_what_is_already_there() {
        let to = Path::new(r"C:\dest");
        let paths = [PathBuf::from(r"C:\dest\a.txt"), PathBuf::from(r"C:\other\b.txt"), PathBuf::from(r"C:\dest\inner"), PathBuf::from(r"C:\dest")];
        assert_eq!(operable_paths(&paths, to, true), vec![paths[0].clone(), paths[1].clone(), paths[2].clone()]);
        assert_eq!(operable_paths(&paths, to, false), vec![paths[1].clone()]);
        assert!(operable_paths(&[], to, true).is_empty());
    }

    #[test]
    fn item_selection_supports_multiple_toggle_ranges_and_release() {
        let mut s = Selection::default();
        assert!(s.items.is_empty()); // a fresh fence highlights nothing
        s.select_only(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2][..], Some(2)));
        s.toggle(4);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2, 4][..], Some(4))); // Ctrl-click adds
        s.toggle(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[4][..], Some(2))); // Ctrl-click removes again
        s.extend_to(1);
        assert_eq!((s.items.as_slice(), s.anchor), (&[1, 2][..], Some(2))); // Shift replaces the selection with the anchored range
        s.extend_to(3);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2, 3][..], Some(2)));
        s.clear();
        assert!(s.items.is_empty() && s.anchor.is_none());
        s.select_all(4);
        assert_eq!((s.items.as_slice(), s.anchor), (&[0, 1, 2, 3][..], Some(0)));
        s.retain(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[0, 1][..], Some(0)));

        let mut items: Vec<String> = ["A", "B", "C", "D", "E"].into_iter().map(String::from).collect();
        assert_eq!(release_names(&mut items, &[3, 0, 3, 99]), 2); // unsorted, duplicate and stale indexes are safe
        assert_eq!(items, ["B", "C", "E"]);
        assert_eq!(release_names(&mut items, &[]), 0);
    }

    #[test]
    fn marquee_selects_items_whose_cells_intersect_the_dragged_rectangle() {
        ui::set_dpi(96);
        let mut sh = Sheet::new("range");
        sh.view = View::List;
        sh.items = (0..5).map(|k| format!("item{k}")).collect();
        let w = 400;
        let y0 = list_slot(0).0;
        let start = POINT { x: 100, y: y0 + 2 };
        let end = POINT { x: 150, y: list_slot(2).0 + 2 };
        assert_eq!(marquee_hits(&sh, w, start, end), [0, 1, 2]);
        assert_eq!(marquee_hits(&sh, w, end, start), [0, 1, 2], "dragging up-left selects the same range");
        assert!(marquee_hits(&sh, w, start, start).is_empty(), "a plain click is not a band");
        assert!(marquee_hits(&sh, w, POINT { x: 100, y: y0 + 2 }, POINT { x: 150, y: y0 + 2 }).is_empty());
        assert!(marquee_hits(&sh, w, POINT { x: 100, y: list_slot(4).0 + 30 }, POINT { x: 150, y: list_slot(4).0 + 60 }).is_empty());
    }

    #[test]
    fn mirrored_folder_populates_and_refreshes_its_sheet_from_disk() {
        let base = std::env::temp_dir().join(format!("winrust-fence-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("子目录")).unwrap();
        fs::write(base.join("Beta.txt"), b"b").unwrap();
        fs::write(base.join("alpha.txt"), b"a").unwrap();
        fs::write(base.join("中文.txt"), b"zh").unwrap();
        let mut sh = Sheet::new("资料");
        sh.folder = Some(base.clone());
        assert!(refresh_sheet_folder(&mut sh));
        assert_eq!(sh.items, ["alpha.txt", "Beta.txt", "中文.txt", "子目录"]);
        assert!(!refresh_sheet_folder(&mut sh), "unchanged folder contents do not churn the sheet or selection");
        fs::write(base.join("new.txt"), b"n").unwrap();
        assert!(refresh_sheet_folder(&mut sh));
        assert!(sh.items.iter().any(|n| n == "new.txt"));
        fs::remove_file(base.join("new.txt")).unwrap();
        assert!(refresh_sheet_folder(&mut sh));
        assert!(!sh.items.iter().any(|n| n == "new.txt"));
        // An unavailable folder keeps the last good listing rather than blanking it on a transient error.
        let before = sh.items.clone();
        sh.folder = Some(base.join("missing"));
        assert!(!refresh_sheet_folder(&mut sh));
        assert_eq!(sh.items, before);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn mouse_packets_decode_signed_x_and_y_independently() {
        let pack = |x: i16, y: i16| (((y as u16 as u32) << 16) | x as u16 as u32) as isize;
        let p = mouse_point(pack(123, 456));
        assert_eq!((p.x, p.y), (123, 456)); // the old marquee bug reused x for y
        let p = mouse_point(pack(-20, -30)); // captured drags outside the window have negative client coordinates
        assert_eq!((p.x, p.y), (-20, -30));
        let p = mouse_point(pack(-20, 456));
        assert_eq!((p.x, p.y), (-20, 456));
    }

    #[test]
    fn cached_rgba_shell_icon_is_copied_to_the_scratch_surface_without_losing_color() {
        crate::ui::gdiplus_start();
        unsafe {
            use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateBitmapFromScan0, GdipDisposeImage, GpBitmap, GpImage};
            let px = 32;
            let mut bits = vec![0xFF09_94DDu32; (px * px) as usize]; // premultiplied opaque Notepad-- blue, like the Shell cache
            let mut bitmap: *mut GpBitmap = ptr::null_mut();
            assert_eq!(GdipCreateBitmapFromScan0(px, px, px * 4, 0x000E_200Bu32 as i32, bits.as_mut_ptr() as *mut u8, &mut bitmap), 0);
            assert!(!bitmap.is_null());
            let scratch = Scratch::new(px, px).unwrap();
            draw_cached_icon_gp(scratch.dc, bitmap, px);
            let out = scratch.pixels();
            drop(scratch);
            assert_eq!(out[(px * px / 2) as usize], 0xFF09_94DD, "direct cached draw keeps the icon's fill and RGBA color");
            GdipDisposeImage(bitmap as *mut GpImage);
        }
    }

    #[test]
    fn premultiplied_text_is_unpremultiplied_once_before_source_over() {
        let mut surf = Surface::new(1, 1);
        surf.fill_round(RECT { left: 0, top: 0, right: 1, bottom: 1 }, 0xFFFF_FFFF, 0);
        // 50 % coverage of a white brush in a premultiplied scratch buffer: RGB already equals the coverage.
        surf.over_premultiplied(&[0x8080_8080], 1, 1, 0, 0);
        assert_eq!(surf.px[0], 0xFFFF_FFFF, "multiplying by alpha twice would turn this into a dark gray edge");
    }

    #[test]
    fn icon_captions_wrap_like_desktop_labels_and_expand_without_truncation_when_selected() {
        crate::ui::set_dpi(96);
        assert_eq!(desk_alpha::label_max_width(48, 78), 66); // 100 % desktop Medium tile, inside its 4 px side padding
        assert_eq!(desk_alpha::label_max_width(32, 76), 58); // 75 % Small preset
        unsafe {
            let scratch = Scratch::new(320, 64).unwrap();
            let w = 102; // a two-column-width caption area: wide enough to show realistic word breaks
            for label in ["示例应用", "SampleTool Alpha.bat", "SampleTool 示例.bat", "SampleProject_TechnicalSpecification_TestFixture_Revision_2026.docx"] {
                let lines = wrapped_icon_label(scratch.dc, label, w, MAX_ICON_LABEL_LINES);
                assert!((1..=MAX_ICON_LABEL_LINES).contains(&lines.len()));
                assert!(lines.iter().all(|line| measure_fence_text(scratch.dc, line).0 <= w), "{lines:?} overflows {w}");
                if !lines.last().is_some_and(|l| l.ends_with('\u{2026}')) {
                    let rejoined = lines.join(" ");
                    assert!(rejoined == label || rejoined.replace(' ', "") == label.replace(' ', ""), "text lost without an ellipsis: {label:?} => {lines:?}");
                }
            }
            let short = wrapped_icon_label(scratch.dc, "示例应用", w, MAX_ICON_LABEL_LINES);
            assert_eq!(short, ["示例应用"], "a short caption uses one line and is not padded or truncated");
            // Long mixed names must spell the desktop's single Unicode ellipsis on the final line, never a third line.
            let full_name = "SampleProject_TechnicalSpecification_TestFixture_Revision_2026.docx";
            let long = wrapped_icon_label(scratch.dc, full_name, w, MAX_ICON_LABEL_LINES);
            assert_eq!(long.len(), 2);
            assert!(long[1].ends_with('\u{2026}') && long[1].matches('\u{2026}').count() == 1, "{long:?}");
            // A selected icon expands the same wrap to every line, with no ellipsis and no character lost.
            let all = wrapped_icon_label(scratch.dc, full_name, w, usize::MAX);
            assert!(all.len() > MAX_ICON_LABEL_LINES, "{all:?}");
            assert_eq!(all.concat(), full_name);
            assert!(all.iter().all(|line| !line.contains('\u{2026}')), "{all:?}");
            assert!(all.iter().all(|line| measure_fence_text(scratch.dc, line).0 <= w), "{all:?}");
            let spaced_name = "SampleTool 示例.bat";
            let spaced = wrapped_icon_label(scratch.dc, spaced_name, w, usize::MAX);
            // A line may break at the space, which then ends neither line.
            assert_eq!(spaced.concat().replace(' ', ""), spaced_name.replace(' ', ""), "expanded wrapping keeps the complete caption at any font width: {spaced:?}");
            assert!(spaced.iter().all(|line| !line.contains('\u{2026}')), "{spaced:?}");
        }
    }

    #[test]
    fn directwrite_renders_native_grayscale_coverage_for_fence_text() {
        crate::ui::set_dpi(96);
        unsafe {
            let scratch = Scratch::new(160, 48).unwrap();
            let r = RECT { left: 4, top: 4, right: 156, bottom: 44 };
            assert!(draw_text_native(scratch.dc, "13:34 Sample Text", r, 0x001A_1A1A, false));
            let px = scratch.pixels();
            let covered: Vec<u32> = px.iter().copied().filter(|p| p >> 24 != 0).collect();
            assert!(covered.len() > 20, "the native renderer must produce visible glyph coverage");
            assert!(covered.iter().all(|p| { let a = p >> 24; let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255); r == g && g == b && r <= a + 1 }), "grayscale premultiplied coverage, not ClearType color fringes");
            assert!(covered.iter().any(|p| { let a = p >> 24; a > 32 && a < 240 }), "antialiased edge coverage must be present");
        }
    }

    #[test]
    fn light_mode_icon_shadows_are_low_alpha_neutral_gray_while_dark_mode_keeps_black() {
        let source = [0xFF26_2626u32, 0x8012_3456, 0x0000_0000];
        let light = icon_shadow_pixels(&source, false);
        assert_eq!((light[0] >> 24, light[0] & 0x00FF_FFFF), (64, 0x0080_8080)); // quarter strength, neutral gray
        assert_eq!((light[1] >> 24, light[1] & 0x00FF_FFFF), (32, 0x0080_8080)); // scales with antialiased coverage
        assert_eq!(light[2], 0);
        assert!(light[0] >> 24 < source[0] >> 24, "the shadow must stay much lighter than its glyph");
        let dark = icon_shadow_pixels(&source, true);
        assert_eq!(dark[0], 127 << 24); // existing near-black half-alpha halo for white-on-dark text
        assert_eq!(dark[1], 64 << 24);
        assert_eq!(dark[2], 0);
    }

    #[test]
    fn a_mapped_sheet_defaults_its_title_to_the_folder_name() {
        assert_eq!(folder_sheet_title(Path::new(r"D:\Example\示例资料")).as_deref(), Some("示例资料"));
        assert_eq!(folder_sheet_title(Path::new(r"D:\Example\示例资料\")).as_deref(), Some("示例资料"));
        assert_eq!(folder_sheet_title(Path::new(r"C:\")), None); // drive roots have no final component
        assert!(looks_auto_sheet_title("Fence 6") && looks_auto_sheet_title("Вкладка 6") && looks_auto_sheet_title("Фенс 6"));
        assert!(looks_auto_sheet_title("收纳格 12") && looks_auto_sheet_title(&default_sheet_title(3)));
        assert!(!looks_auto_sheet_title("Fence Project"));
        assert!(!looks_auto_sheet_title("我的示例资料"));
        // Mirrors saved before default naming migrate from an auto title; deliberate custom titles survive reload.
        let old = "fence\t10\t20\t400\t300\nsheet\tFence 6\tfolder\tD:\\Example\\示例资料\ticons\t75\n";
        assert_eq!(load_text(old)[0].sheets[0].title, "示例资料");
        let custom = "fence\t10\t20\t400\t300\nsheet\t我的示例\tfolder\tD:\\Example\\示例资料\ticons\t75\n";
        assert_eq!(load_text(custom)[0].sheets[0].title, "我的示例");
    }

    #[test]
    fn manual_item_reorder_moves_single_or_group_and_updates_selection() {
        let base = || ["A", "B", "C", "D", "E"].into_iter().map(String::from).collect::<Vec<_>>();
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[1], 3), Some(vec![3]));
        assert_eq!(items, ["A", "C", "D", "B", "E"]);
        assert_eq!(reorder_selected_items(&mut items, &[3], 4), Some(vec![4]));
        assert_eq!(items, ["A", "C", "D", "E", "B"]); // empty trailing cell clamps to the last visible position
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[3, 1], 4), Some(vec![3, 4]));
        assert_eq!(items, ["A", "C", "E", "B", "D"]); // a dragged multi-selection keeps its relative order
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[1, 3], 3), None); // dropped on itself: no-op
        assert_eq!(items, base());
        assert_eq!(reorder_selected_items(&mut items, &[], 2), None);
        assert_eq!(reorder_selected_items(&mut items, &[1], 99), None);
    }

    #[test]
    fn drop_index_maps_icon_grid_and_list_rows() {
        ui::set_dpi(96);
        let mut sh = Sheet::new("drag");
        sh.view = View::Icons;
        sh.scale = 100;
        sh.items = (0..30).map(|k| format!("I{k}")).collect();
        let w = 800;
        let body = body_rect(w, 600, TabPos::Top);
        let (_, cw, ch) = crate::desk_metrics::desktop_metrics(sh.scale);
        let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
        let avail = ((body.right - body.left) - PAD * 2).max(1);
        let cols = (avail / cw).max(1) as usize;
        let cell_w = (avail / cols as i32).max(cw);
        let top = body.top + PAD;
        assert!(cols >= 2);
        let x0 = body.left + PAD;
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 1, y: top + 1 }, 30), Some(0));
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + cell_w + 1, y: top + 1 }, 30), Some(1));
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 1, y: top + ch + 1 }, 30), Some(cols));
        assert_eq!(item_drop_index(&sh, w, POINT { x: body.right - 1, y: top + ch * 50 }, 30), Some(29)); // empty trailing cell -> end
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 2, y: body.top - 1 }, 30), None); // header is not a drop target
        sh.view = View::List;
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 200, y: top + 2 }, 30), Some(0));
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 200, y: top + sc(ROW) * 2 + 2 }, 30), Some(2));
        assert_eq!(item_drop_index(&sh, w, POINT { x: x0 + 200, y: top + sc(ROW) * 99 }, 30), Some(29));
    }

    #[test]
    fn the_open_hit_test_needs_the_paint_width_not_a_stale_saved_one() {
        ui::set_dpi(192);
        let mut sh = Sheet::new("工作");
        sh.scale = 125;
        sh.items = (0..9).map(|k| format!("I{k}")).collect();
        // a fence widened to 1200 px (6 columns) whose saved width lagged at the 640 px new-fence default (3 columns)
        let (live, stale) = (1200, 640);
        let (x, y, cw, ch) = icon_slot(8, live, sh.scale);
        let tail = POINT { x: x + cw / 2, y: y + ch / 2 };
        assert_eq!(item_at(tail, &sh, live, 9), Some(8), "the paint width resolves the tail icon to itself");
        assert_eq!(item_at(tail, &sh, stale, 9), Some(5), "a stale saved width opens another file: the double click must hit-test the live client width");
        // with many tabs the minimum width stays bounded: the fence never was forced wider than the screen
        assert_eq!(min_fence_width(6), min_fence_width(1));
        assert!(min_fence_width(6) < stale && stale < live);
    }

    #[test]
    fn sheet_sort_matches_desktop_rules_and_mirror_order_round_trips() {
        let base = std::env::temp_dir().join(format!("winrust-fence-sort-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("zeta_dir")).unwrap();
        fs::create_dir_all(base.join("alpha_dir")).unwrap();
        for (name, size, stamp) in [("Alpha.txt", 1, 300u64), ("beta.txt", 3, 100), ("gamma.txt", 2, 200)] {
            let p = base.join(name);
            fs::write(&p, vec![b'x'; size]).unwrap();
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + stamp);
            fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        let mut sh = Sheet::new("资料");
        sh.folder = Some(base.clone());
        assert!(refresh_sheet_folder(&mut sh));
        assert!(sort_sheet_items(&mut sh, 0));
        assert_eq!(sh.items, ["alpha_dir", "zeta_dir", "Alpha.txt", "beta.txt", "gamma.txt"]);
        assert!(sort_sheet_items(&mut sh, 3));
        assert_eq!(sh.items, ["alpha_dir", "zeta_dir", "Alpha.txt", "gamma.txt", "beta.txt"]);
        assert!(sort_sheet_items(&mut sh, 1));
        assert_eq!(&sh.items[sh.items.len() - 3..], ["beta.txt", "gamma.txt", "Alpha.txt"]);
        let order = sh.items.clone();
        let mut f = fence_titles(&["placeholder"]);
        f.sheets[0] = sh;
        let back = load_text(&save_text(&[f]));
        assert_eq!(back[0].sheets[0].folder.as_deref(), Some(base.as_path()));
        assert_eq!(back[0].sheets[0].items, order, "a mirror's manual/sorted order survives save and load");
        let mut back_sh = back.into_iter().next().unwrap().sheets.into_iter().next().unwrap();
        assert!(!refresh_sheet_folder(&mut back_sh), "folder polling preserves the saved manual order");
        assert_eq!(back_sh.items, order);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn item_hit_testing_ignores_blank_space_in_icon_and_list_views() {
        ui::set_dpi(96);
        let mut sh = Sheet::new("Fence 1");
        sh.items = vec!["a.txt".into()];
        let w = 340;
        let (x, y, cw, ch) = icon_slot(0, w, sh.scale);
        let ipx = sc(sh.px());
        // Icon view: center of the icon hits, far side/corner blank space misses
        assert_eq!(item_at(POINT { x: x + cw / 2, y: y + sc(4) + ipx / 2 }, &sh, w, 1), Some(0));
        assert_eq!(item_at(POINT { x: x + 1, y: y + 1 }, &sh, w, 1), None);
        assert_eq!(item_at(POINT { x: x + cw - 1, y: y + ch - 1 }, &sh, w, 1), None);
        assert_eq!(item_at(POINT { x: w - 20, y: y + sc(4) + ipx / 2 }, &sh, w, 1), None);

        // List view: clicking on the icon/label hits, clicking trailing blank space on the right misses
        sh.view = View::List;
        let (ly, lh) = list_slot(0);
        assert_eq!(item_at(POINT { x: PAD + sc(28), y: ly + lh / 2 }, &sh, w, 1), Some(0));
        assert_eq!(item_at(POINT { x: w - PAD - 4, y: ly + lh / 2 }, &sh, w, 1), None);
    }

    #[test]
    fn active_tab_visual_helpers_distinguish_multi_sheet_tabs() {
        let c = Colors {
            body: 0x001E_1816,
            tab: 0x002B_2523,
            tab_active: 0x0052_4D4B,
            accent: 0x00FA_A560,
            text: 0x00FF_FFFF,
            dim: 0x0090_9090,
            line: 0x0040_4040,
            dark: true,
        };
        let active_multi = tab_fill_argb(&c, 96, None, true, true, false);
        let inactive_multi = tab_fill_argb(&c, 96, None, false, true, false);
        assert!(
            (active_multi >> 24) > (inactive_multi >> 24),
            "active tab pill should have stronger opacity than inactive tabs in multi-sheet fences"
        );
        assert_eq!(tab_text_color(&c, true, true, false), c.text);
        assert_ne!(tab_text_color(&c, false, true, false), c.text);
        assert_eq!(tab_text_color(&c, true, false, false), c.text);

        let tab = RECT { left: 10, top: 4, right: 90, bottom: 28 };
        let ind = tab_indicator_rect(tab, true, true, false, true).expect("multi-sheet active tab gets an accent indicator");
        assert!(ind.left > tab.left && ind.right < tab.right);
        assert_eq!(ind.bottom, tab.bottom);
        assert!(ind.bottom > ind.top);
        assert!(tab_indicator_rect(tab, false, true, false, true).is_none());
        assert!(tab_indicator_rect(tab, true, false, false, true).is_none());
        assert!(tab_indicator_rect(tab, true, true, true, true).is_none());
    }

    #[test]
    fn fence_zero_independent_removes_every_tab_tint_but_follow_keeps_the_lift() {
        let c = Colors { body: 0x001E_1816, tab: 0x002B_2523, tab_active: 0x0052_4D4B, accent: 0x00FA_A560, text: 0x00FF_FFFF, dim: 0x0090_9090, line: 0x0040_4040, dark: true };
        let alpha = |setting: Option<u8>, bar: u8, active: bool, picked: bool| -> u32 {
            let body_a = fence_body_alpha(effective_fence_opacity_for(setting, bar));
            tab_fill_argb(&c, body_a, setting, active, true, picked) >> 24
        };
        assert_eq!(alpha(None, 100, true, false), 235);
        assert_eq!(alpha(None, 100, false, false), 170);
        assert_eq!(alpha(None, 0, true, false), 140);
        assert_eq!(alpha(None, 0, false, false), 0);
        assert_eq!(alpha(Some(0), 100, true, false), 0);
        assert_eq!(alpha(Some(0), 100, false, false), 0);
        assert_eq!(alpha(Some(0), 0, true, false), 0);
        assert_eq!(alpha(Some(0), 0, false, false), 0);
        assert_eq!(alpha(Some(50), 100, true, false), 217);
        assert_eq!(alpha(Some(50), 100, false, false), 84);
        assert_eq!(alpha(Some(0), 100, true, true), fence_drag_alpha(0) as u32);
        let tab = RECT { left: 10, top: 4, right: 90, bottom: 28 };
        assert!(tab_indicator_rect(tab, true, true, false, true).is_some());
    }

    #[test]
    fn move_snapping_aligns_edges_within_threshold_and_preserves_size() {
        let r = RECT { left: 206, top: 95, right: 506, bottom: 295 };
        let snapped = snap_move_rect(r, &[0, 200, 1920], &[0, 100, 1040], 10);
        assert_eq!((snapped.left, snapped.top, snapped.right, snapped.bottom), (200, 100, 500, 300));

        // Right/bottom edges snap too while keeping width and height intact.
        let r2 = RECT { left: 1612, top: 834, right: 1912, bottom: 1034 };
        let snapped2 = snap_move_rect(r2, &[0, 1920], &[0, 1040], 10);
        assert_eq!((snapped2.left, snapped2.top, snapped2.right, snapped2.bottom), (1620, 840, 1920, 1040));

        // Beyond threshold: untouched.
        let far = RECT { left: 250, top: 250, right: 550, bottom: 450 };
        let same = snap_move_rect(far, &[0, 200, 1920], &[0, 100, 1040], 10);
        assert_eq!((same.left, same.top, same.right, same.bottom), (250, 250, 550, 450));
    }

    #[test]
    fn sizing_snapping_only_moves_dragged_edges_and_respects_minimums() {
        // Dragging bottom-right corner snaps right & bottom only, leaving left & top untouched.
        let mut r = RECT { left: 105, top: 104, right: 394, bottom: 293 };
        snap_sizing_rect(&mut r, WMSZ_BOTTOMRIGHT, &[100, 400], &[100, 300], 10, 120, 80);
        assert_eq!((r.left, r.top, r.right, r.bottom), (105, 104, 400, 300));

        // Never shrinks below min_w/min_h even when a snap target lies inside the minimum.
        let mut tight = RECT { left: 100, top: 100, right: 222, bottom: 182 };
        snap_sizing_rect(&mut tight, WMSZ_BOTTOMRIGHT, &[215], &[175], 10, 120, 80);
        assert_eq!((tight.right, tight.bottom), (222, 182));
    }

    #[test]
    fn fence_opacity_defaults_to_the_bar_and_overrides_it_independently() {
        // absent, empty and "follow" all mean: the fence takes the bar's opacity, as before this setting existed
        assert_eq!(parse_fence_opacity(""), None);
        assert_eq!(parse_fence_opacity("follow\n"), None);
        assert_eq!(parse_fence_opacity("junk"), None);
        assert_eq!(effective_fence_opacity_for(None, 70), 70);
        assert_eq!(effective_fence_opacity_for(None, 0), 0);
        // an explicit value stands on its own whatever the bar does: 0% fences over a solid bar, and the reverse
        assert_eq!(parse_fence_opacity("0\n"), Some(0));
        assert_eq!(parse_fence_opacity("150"), Some(100));
        assert_eq!(parse_fence_opacity("-5"), Some(0));
        assert_eq!(effective_fence_opacity_for(Some(0), 100), 0);
        assert_eq!(effective_fence_opacity_for(Some(100), 0), 100);
        assert_eq!(effective_fence_opacity_for(Some(40), 90), 40);
        assert_eq!(format_fence_opacity(None), "follow\n");
        assert_eq!(format_fence_opacity(Some(0)), "0\n");
        assert_eq!(format_fence_opacity(Some(250)), "100\n");
        assert_eq!(FENCE_OPACITY_STEPS, [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100]);
        assert_eq!(effective_fence_opacity_for_own(Some(40), None, 90), 40);
        assert_eq!(effective_fence_opacity_for_own(Some(0), Some(100), 100), 0);
        assert_eq!(effective_fence_opacity_for_own(None, Some(70), 10), 70);
        assert_eq!(effective_fence_opacity_for_own(None, None, 70), 70);
        for step in FENCE_OPACITY_STEPS {
            let id = FENCE_OPACITY_BASE_ID + 1 + FENCE_OPACITY_STEPS.iter().position(|&v| v == step).unwrap();
            assert_eq!(opacity_choice_for_id(id), Some(Some(step)));
        }
        assert_eq!(opacity_choice_for_id(FENCE_OPACITY_BASE_ID), Some(None));
        assert_eq!(opacity_choice_for_id(FENCE_OPACITY_BASE_ID + 100), None);
        assert_eq!(fence_body_alpha(0), 0);
        assert_eq!(fence_body_alpha(50), 127);
        assert_eq!(fence_body_alpha(100), 255);
        assert_eq!(fence_hit_alpha(0), 1); // a fully transparent body must still take the mouse
        assert_eq!(fence_hit_alpha(9), 9);
        assert!(fence_selection_alpha(0) > 0); // a selection stays visible on a transparent body
        assert!(fence_active_cue(0) && !fence_active_cue(255));
    }

    #[test]
    fn fence_opacity_persists_in_its_own_file_and_reports_write_errors() {
        let dir = std::env::temp_dir().join(format!("winrust-fence-opacity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join(FENCE_OPACITY_FILE);
        assert_eq!(load_fence_opacity_in(&path), None); // a missing file is the follow-the-bar default
        save_fence_opacity_in(&path, Some(0)).unwrap();
        assert_eq!(load_fence_opacity_in(&path), Some(0));
        assert_eq!(fs::read_to_string(&path).unwrap(), "0\n");
        save_fence_opacity_in(&path, None).unwrap();
        assert_eq!(load_fence_opacity_in(&path), None);
        assert_eq!(fs::read_to_string(&path).unwrap(), "follow\n");
        // the atomic write renames its temp file over the target: nothing but the choice itself is left behind
        let mut names: Vec<String> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, vec![FENCE_OPACITY_FILE.to_string()]);
        // a parent that is a plain file makes the write fail, and the caller hears about it instead of losing the choice silently
        let blocked = dir.join("blocked");
        fs::write(&blocked, b"x").unwrap();
        assert!(save_fence_opacity_in(&blocked.join(FENCE_OPACITY_FILE), Some(25)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fence_opacity_zero_shows_the_wallpaper_but_keeps_the_cues() {
        ui::set_dpi(96);
        let (body, tab, tab_active, accent, sel) = (0x0020_2020u32, 0x0030_3030u32, 0x0040_4040u32, 0x00E0_7000u32, 0x0050_5050u32);
        let wallpaper = (200i32, 100i32, 50i32); // (r, g, b) behind the fence
        let pct = effective_fence_opacity_for(Some(0), 100); // fence at 0% while the bar is solid: the reported case
        assert_eq!(pct, 0);
        let body_a = fence_body_alpha(pct);
        let mut surf = Surface::new(80, 40);
        surf.fill_round(RECT { left: 0, top: 0, right: 80, bottom: 40 }, desk_icons::argb(fence_hit_alpha(body_a), body), 0);
        let inactive = RECT { left: 4, top: 4, right: 36, bottom: 20 };
        let active = RECT { left: 40, top: 4, right: 72, bottom: 20 };
        surf.fill_round(inactive, desk_icons::argb(body_a, tab), 4);
        surf.fill_round(active, desk_icons::argb(body_a, tab_active), 4);
        if fence_active_cue(body_a) {
            let cue = RECT { left: active.left + 4, top: active.bottom - 2, right: active.right - 4, bottom: active.bottom };
            surf.fill_round(cue, desk_icons::argb(255, accent), 0);
        }
        let selected = RECT { left: 4, top: 24, right: 36, bottom: 38 };
        surf.fill_round(selected, desk_icons::argb(fence_selection_alpha(body_a), sel), 4);
        surf.premultiply();
        // what the compositor shows: the premultiplied pixel over the wallpaper
        let over = |x: i32, y: i32| -> (i32, (i32, i32, i32)) {
            let p = surf.px[(y * surf.w + x) as usize];
            let a = ((p >> 24) & 255) as i32;
            let ch = |c: u32, wp: i32| c as i32 + (wp * (255 - a) + 127) / 255;
            (a, (ch(p & 255, wallpaper.0), ch((p >> 8) & 255, wallpaper.1), ch((p >> 16) & 255, wallpaper.2)))
        };
        let near_wallpaper = |rgb: (i32, i32, i32)| (rgb.0 - wallpaper.0).abs() <= 2 && (rgb.1 - wallpaper.1).abs() <= 2 && (rgb.2 - wallpaper.2).abs() <= 2;
        let (a, rgb) = over(38, 10); // bare body between the tabs
        assert_eq!(a, 1);
        assert!(near_wallpaper(rgb), "the body shows the wallpaper, got {rgb:?}");
        let (_, rgb) = over(20, 12); // an inactive tab: no tint either
        assert!(near_wallpaper(rgb), "an inactive tab shows the wallpaper, got {rgb:?}");
        let (_, rgb) = over(56, 10); // the active tab's own fill is transparent too
        assert!(near_wallpaper(rgb), "the active tab's fill shows the wallpaper, got {rgb:?}");
        let (_, rgb) = over(56, 19); // ...but its cue line marks it out
        assert!(!near_wallpaper(rgb) && [(rgb.0 - wallpaper.0).abs(), (rgb.1 - wallpaper.1).abs(), (rgb.2 - wallpaper.2).abs()].iter().max().copied().unwrap_or(0) > 40, "the active tab cue stays visible, got {rgb:?}");
        let (_, rgb) = over(20, 31); // and a selected item keeps its wash
        assert!((rgb.0 - wallpaper.0).abs() > 10, "the selection stays visible, got {rgb:?}");
        // the reverse independence: a solid fence over a transparent bar paints its own colour
        let mut solid = Surface::new(4, 4);
        solid.fill_round(RECT { left: 0, top: 0, right: 4, bottom: 4 }, desk_icons::argb(fence_hit_alpha(fence_body_alpha(effective_fence_opacity_for(Some(100), 0))), body), 0);
        solid.premultiply();
        let p = solid.px[0];
        assert_eq!((p >> 24) & 255, 255);
        assert_eq!((p & 255, (p >> 8) & 255, (p >> 16) & 255), (0x20, 0x20, 0x20));
    }

    #[test]
    fn fence_blur_drag_and_shadow_decisions() {
        // following the bar keeps the upstream blur rule exactly: on whenever the bar is under 100 %
        assert!(fence_blur_enabled(None, 0));
        assert!(fence_blur_enabled(None, 99));
        assert!(!fence_blur_enabled(None, 100));
        assert!(!fence_blur_enabled(None, 250));
        // an independent fence: no blur fully transparent (the wallpaper itself, not a frosted copy) or solid
        assert!(!fence_blur_enabled(Some(0), 0));
        assert!(!fence_blur_enabled(Some(0), 100));
        assert!(fence_blur_enabled(Some(25), 0));
        assert!(fence_blur_enabled(Some(75), 100));
        assert!(!fence_blur_enabled(Some(100), 0));
        // the dragging cues keep a visible floor instead of quartering away to nothing at 0 %
        assert_eq!(fence_drag_alpha(0), 48);
        assert_eq!(fence_drag_alpha(128), 48);
        assert_eq!(fence_drag_alpha(192), 48);
        assert_eq!(fence_drag_alpha(200), 50);
        assert_eq!(fence_drag_alpha(255), 63);
        // the text halo is a translucent-body device only
        assert!(fence_text_shadow(0) && fence_text_shadow(127) && !fence_text_shadow(128) && !fence_text_shadow(255));
    }

    #[test]
    fn fence_drag_cues_stay_visible_on_a_transparent_body() {
        ui::set_dpi(96);
        let wallpaper = (200i32, 100i32, 50i32);
        let body_a = fence_body_alpha(effective_fence_opacity_for(Some(0), 100));
        assert_eq!(body_a, 0);
        let mut surf = Surface::new(80, 40);
        surf.fill_round(RECT { left: 0, top: 0, right: 80, bottom: 40 }, desk_icons::argb(fence_hit_alpha(body_a), 0x0020_2020), 0);
        // the picked tab's placeholder and the selection being dragged, at their drag alphas
        surf.fill_round(RECT { left: 4, top: 4, right: 36, bottom: 20 }, desk_icons::argb(fence_drag_alpha(body_a), 0x0040_4040), 4);
        surf.fill_round(RECT { left: 4, top: 24, right: 36, bottom: 38 }, desk_icons::argb(fence_drag_alpha(body_a), 0x0050_5050), 4);
        surf.premultiply();
        let over = |x: i32, y: i32| -> (i32, i32, i32) {
            let p = surf.px[(y * surf.w + x) as usize];
            let a = ((p >> 24) & 255) as i32;
            let ch = |c: u32, wp: i32| c as i32 + (wp * (255 - a) + 127) / 255;
            (ch(p & 255, wallpaper.0), ch((p >> 8) & 255, wallpaper.1), ch((p >> 16) & 255, wallpaper.2))
        };
        for (x, y, what) in [(20, 12, "the picked tab placeholder"), (20, 31, "the dragged selection")] {
            let rgb = over(x, y);
            let diff = [(rgb.0 - wallpaper.0).abs(), (rgb.1 - wallpaper.1).abs(), (rgb.2 - wallpaper.2).abs()].iter().max().copied().unwrap_or(0);
            assert!(diff > 8, "{what} stays visible at 0%, got {rgb:?}");
        }
    }

    #[test]
    fn fence_text_halo_contrasts_on_bright_and_dark_wallpaper() {
        ui::set_dpi(96);
        // the mask itself: coverage kept, colour flipped to the opposite shade, empty pixels stay empty
        assert_eq!(text_shadow_pixels(&[0xFFFF_FFFF], true), vec![0xFF00_0000]);
        assert_eq!(text_shadow_pixels(&[0xFF00_0000], false), vec![0xFFFF_FFFF]);
        assert_eq!(text_shadow_pixels(&[0x0000_0000], true), vec![0]);
        assert_eq!(text_shadow_pixels(&[0x8040_4040], true), vec![0x8000_0000]);
        // a solid glyph block stamped the painter's way (halo one pixel to every side, glyph on top) over a
        // transparent body: the outline pixel beside the glyph must read against either wallpaper shade, where
        // the glyph's own colour matches it
        let render = |wallpaper: (i32, i32, i32), text: u32| -> ((i32, i32, i32), (i32, i32, i32)) {
            let mut glyph = vec![0u32; 40 * 40];
            for y in 10..20 { for x in 10..20 { glyph[(y * 40 + x) as usize] = desk_icons::argb(255, text); } }
            let shadow = text_shadow_pixels(&glyph, luminance(text) >= 0.5);
            let mut surf = Surface::new(40, 40);
            surf.fill_round(RECT { left: 0, top: 0, right: 40, bottom: 40 }, desk_icons::argb(fence_hit_alpha(0), 0x0020_2020), 0);
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] { surf.over(&shadow, 40, 40, dx, dy); }
            surf.over(&glyph, 40, 40, 0, 0);
            surf.premultiply();
            let over = |x: i32, y: i32| -> (i32, i32, i32) {
                let p = surf.px[(y * surf.w + x) as usize];
                let a = ((p >> 24) & 255) as i32;
                let ch = |c: u32, wp: i32| c as i32 + (wp * (255 - a) + 127) / 255;
                (ch(p & 255, wallpaper.0), ch((p >> 8) & 255, wallpaper.1), ch((p >> 16) & 255, wallpaper.2))
            };
            (over(15, 15), over(15, 9)) // inside the glyph, and the halo pixel just above it
        };
        let (inside, halo) = render((240, 240, 240), 0x00FF_FFFF); // light text on a bright wallpaper
        assert!(inside.0 > 230 && inside.1 > 230, "the light glyph itself paints, got {inside:?}");
        assert!(halo.0 < 80 && halo.1 < 80 && halo.2 < 80, "its black halo reads on the bright wallpaper, got {halo:?}");
        let (inside, halo) = render((15, 15, 15), 0x0000_0000); // dark text on a dark wallpaper
        assert!(inside.0 < 40 && inside.1 < 40, "the dark glyph itself paints, got {inside:?}");
        assert!(halo.0 > 170 && halo.1 > 170 && halo.2 > 170, "its white halo reads on the dark wallpaper, got {halo:?}");
    }
    #[test]
    fn scrolling_helpers_cover_wheel_keys_thumb_and_scrolled_hit_testing() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_END, VK_HOME, VK_RETURN};
        ui::set_dpi(96);
        let mut sh = Sheet::new("long");
        sh.view = View::List;
        sh.items = (0..40).map(|k| format!("item{k}")).collect();
        let w = 300;
        let h = title_h() + tab_row_h() + sc(ROW) * 6 + PAD * 2;
        let body = body_rect(w, h, TabPos::Top);
        let content = content_height(&sh, body);
        let max = max_scroll(&sh, body);
        assert!(max > 0);
        let (n0, rest) = wheel_notches(0, 60);
        assert_eq!((n0, rest), (0, 60), "part of a notch accumulates");
        assert_eq!(wheel_notches(60, 60), (1, 0));
        assert_eq!(scroll_after_wheel(0, 1, max), sc(60).min(max));
        assert_eq!(scroll_after_wheel(max, 5, max), max);
        assert_eq!(scroll_after_wheel(0, -1, max), 0);
        assert_eq!(scroll_after_key(max, VK_HOME, max), Some(0));
        assert_eq!(scroll_after_key(0, VK_END, max), Some(max));
        assert!(scroll_after_key(0, VK_DOWN, max).unwrap() > 0);
        assert_eq!(scroll_after_key(0, VK_RETURN, max), None);
        let (p0, l0) = thumb_geometry(sc(100), sc(50), sc(200), 0).unwrap();
        let (p1, l1) = thumb_geometry(sc(100), sc(50), sc(200), max).unwrap();
        assert_eq!(l0, l1);
        assert!(l0 >= sc(24));
        assert_eq!(p0, 0);
        assert_eq!(p1, sc(100) - l0);
        assert!(thumb_geometry(sc(100), sc(100), sc(100), 0).is_none(), "no scrollbar when everything fits");
        assert!(scrollbar_rects(body, content, 0).is_some());
        let scroll = clamp_scroll(list_slot(10).0 - body.top - sc(4), Some(&sh), w, h, TabPos::Top);
        let (y10, _) = list_slot_scroll(10, body, scroll);
        assert!(y10 >= body.top);
        assert_eq!(item_at_scroll(POINT { x: body.left + PAD + sc(28), y: y10 + sc(ROW) / 2 }, &sh, body, 40, scroll), Some(10));
        assert_eq!(item_at_scroll(POINT { x: body.left + PAD + sc(28), y: body.top - 1 }, &sh, body, 40, scroll), None);
        assert!(marquee_hits_scroll(&sh, body, POINT { x: body.left + PAD + 2, y: y10 + 2 }, POINT { x: body.left + PAD + sc(80), y: y10 + sc(ROW) - 2 }, scroll).contains(&10));
        assert_eq!(item_drop_index_scroll(&sh, body, POINT { x: body.left + 100, y: y10 + 1 }, 40, scroll), Some(10));
        sh.items.truncate(2);
        assert_eq!(clamp_scroll(999, Some(&sh), w, h, TabPos::Top), 0, "scroll clamps when items disappear");
    }

    #[test]
    fn tabs_scroll_to_keep_the_active_sheet_visible() {
        ui::set_dpi(96);
        let n = 8;
        let h = 300;
        let w = min_fence_width(n);
        let first = title_layout(w, n, 0);
        assert!(first.max_scroll > 0, "8 tabs overflow a minimum-width fence");
        assert!(first.tabs[n - 1].right > first.strip.right);
        let scrolled = ensure_active_visible(w, h, n, n - 1, 0, TabPos::Top);
        let last = fence_layout(w, h, n, scrolled, TabPos::Top);
        assert!(last.tabs[n - 1].left >= last.strip.left && last.tabs[n - 1].right <= last.strip.right, "last active tab scrolls into view");
        let back = ensure_active_visible(w, h, n, 0, scrolled, TabPos::Top);
        let shown = fence_layout(w, h, n, back, TabPos::Top);
        assert!(shown.tabs[0].left >= shown.strip.left && shown.tabs[0].right <= shown.strip.right);
        assert_eq!(tab_at(&shown, POINT { x: shown.tabs[0].left + 2, y: shown.tabs[0].top + 2 }), Some(0));
        let mid = POINT { x: last.tabs[3].left + tab_width(3) / 2, y: last.tabs[3].top + 2 };
        let slot = insert_slot(&last, mid);
        assert!(slot <= n);
        for s in [0, last.max_scroll] {
            let l = title_layout(w, n, s);
            assert_eq!(control_at(&l, POINT { x: l.controls[2].1.left + 1, y: l.controls[2].1.top + 1 }), Some(TitleControl::Plus));
        }
    }

    #[test]
    fn fold_and_motion_helpers_ease_and_clamp() {
        ui::set_dpi(96);
        assert_eq!(fold_target(false, false), 1.0);
        assert_eq!(fold_target(true, false), 0.0);
        assert_eq!(fold_target(true, true), 1.0);
        assert_eq!(step_toward(0.0, 1.0, 90.0, 180.0), 0.5);
        assert_eq!(step_toward(0.5, 0.0, 180.0, 180.0), 0.0);
        assert_eq!(step_toward(0.5, 1.0, 500.0, 180.0), 1.0);
        assert_eq!(step_toward(0.5, 0.5, 16.0, 180.0), 0.5);
        let stored = RECT { left: 100, top: 50, right: 500, bottom: 310 };
        assert_eq!(fold_height(260, 1.0), 260);
        assert_eq!(fold_height(260, 0.0), title_h());
        assert_eq!(fold_height(260, 0.5), title_h() + (((260 - title_h()) as f32) * 0.5).round() as i32);
        let collapsed = display_rect(stored, 0.0);
        assert_eq!((collapsed.left, collapsed.top, collapsed.right, collapsed.bottom), (100, 50, 500, 50 + title_h()));
        let open = display_rect(stored, 1.0);
        assert_eq!((open.left, open.top, open.right, open.bottom), (100, 50, 500, 310));
    }

    #[test]
    fn multi_monitor_placement_keeps_fences_inside_active_monitors() {
        let th = 30;
        let mons = [
            (RECT { left: 0, top: 0, right: 1920, bottom: 1040 }, th),
            (RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, th),
            (RECT { left: 1920, top: 0, right: 3840, bottom: 1040 }, th),
        ];
        assert_eq!(place_in_monitors(-1500, 100, 400, 300, &mons, true), (-1500, 100), "negative left-monitor coordinates stay valid");
        assert_eq!(place_in_monitors(2000, 120, 400, 300, &mons, true), (2000, 120));
        assert_eq!(place_in_monitors(3700, 100, 400, 300, &mons, true), (3440, 100), "clamped into the right monitor");
        assert_eq!(place_in_monitors(2100, 900, 400, 300, &mons, true), (2100, 740), "whole fence clamped above the work-area bottom");
        let two = [mons[0], mons[2]];
        let (nx, ny) = place_in_monitors(-1500, 100, 400, 300, &two, true);
        assert!(nx >= 0 && nx + 400 <= 1920 && ny >= 0 && ny + 300 <= 1040, "off-screen saved fence wraps into an active monitor");
        assert_eq!(place_in_monitors(nx, ny, 400, 300, &two, true), (nx, ny), "placing again is stable");
        let uneven = [(RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, th), (RECT { left: 1920, top: 0, right: 3200, bottom: 800 }, th)];
        let (x, y) = place_in_monitors(2800, 900, 320, 260, &uneven, true);
        assert!(x >= 1920 && x + 320 <= 3200 && y >= 0 && y + 260 <= 800, "clamped to the smaller right monitor: {x},{y}");
        assert_eq!(place_in_monitors(10, 20, 400, 300, &[], true), (10, 20));
    }
