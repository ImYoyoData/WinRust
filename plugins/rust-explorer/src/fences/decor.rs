use super::*;

// ---------- vector title controls and click pulse ----------

/// Draws a small chevron centred in `r`. `collapsed` shows an upward chevron (click to expand), else downward.
pub(crate) fn chevron(surf: &mut Surface, r: RECT, collapsed: bool, colorref: u32, alpha: u8) {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let h = sc(5).max(3);
    let w = sc(10).max(6);
    let t = sc(2).max(1);
    let argb = desk_icons::argb(alpha, colorref);
    for k in 0..h {
        let y = if collapsed { cy + (h - 1) / 2 - k } else { cy - h / 2 + k };
        let xl = cx - w / 2 + k;
        let xr = cx + w / 2 - k;
        surf.fill_round(RECT { left: xl, top: y, right: xl + t, bottom: y + t }, argb, 0);
        surf.fill_round(RECT { left: xr - t, top: y, right: xr, bottom: y + t }, argb, 0);
    }
}

/// Draws a padlock centred in `r`: open or closed shackle, the closed state tinted with the accent colour.
pub(crate) fn lock_icon(surf: &mut Surface, r: RECT, locked: bool, colorref: u32, accent: u32, alpha: u8) {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let bw = sc(9).max(6);
    let bh = sc(7).max(5);
    let t = sc(2).max(1);
    let col = if locked { accent } else { colorref };
    let argb = desk_icons::argb(alpha, col);
    let body = RECT { left: cx - bw / 2, top: cy - bh / 2 + sc(2), right: cx + bw / 2, bottom: cy + bh / 2 + sc(2) };
    let top = (cy - bh / 2 - sc(2)).max(r.top);
    let left_x = cx - bw / 3;
    let right_x = cx + bw / 3 - t;
    surf.fill_round(RECT { left: left_x, top, right: left_x + t, bottom: body.top + 1 }, argb, 0);
    surf.fill_round(RECT { left: left_x, top, right: right_x + t, bottom: top + t }, argb, 0);
    if locked { surf.fill_round(RECT { left: right_x, top, right: right_x + t, bottom: body.top + 1 }, argb, 0); }
    surf.fill_round(body, argb, sc(2).max(1));
}

/// Draws a plus sign centred in `r`.
pub(crate) fn plus_icon(surf: &mut Surface, r: RECT, colorref: u32, alpha: u8) {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let arm = sc(5).max(3);
    let t = sc(2).max(1);
    let argb = desk_icons::argb(alpha, colorref);
    surf.fill_round(RECT { left: cx - arm, top: cy - t / 2, right: cx + arm, bottom: cy - t / 2 + t }, argb, t / 2);
    surf.fill_round(RECT { left: cx - t / 2, top: cy - arm, right: cx - t / 2 + t, bottom: cy + arm }, argb, t / 2);
}

/// Draws an expanding, fading accent outline around a double-clicked item cell (`t` 0..1).
pub(crate) fn pulse_ring(surf: &mut Surface, cell: RECT, t: f32, accent: u32) {
    let p = t.clamp(0.0, 1.0);
    let grow = (ui::ease(p) * sc(5) as f32).round() as i32;
    let alpha = ((1.0 - p) * 220.0).round().clamp(0.0, 255.0) as u8;
    if alpha == 0 { return; }
    let r = RECT { left: cell.left - grow, top: cell.top - grow, right: cell.right + grow, bottom: cell.bottom + grow };
    let edge = sc(2).max(1);
    let argb = desk_icons::argb(alpha, accent);
    surf.fill_round(RECT { left: r.left, top: r.top, right: r.right, bottom: r.top + edge }, argb, 0);
    surf.fill_round(RECT { left: r.left, top: r.bottom - edge, right: r.right, bottom: r.bottom }, argb, 0);
    surf.fill_round(RECT { left: r.left, top: r.top + edge, right: r.left + edge, bottom: r.bottom - edge }, argb, 0);
    surf.fill_round(RECT { left: r.right - edge, top: r.top + edge, right: r.right, bottom: r.bottom - edge }, argb, 0);
}
