//! Desktop fences (收纳格): panels on the desktop that group desktop icons into sheets (pages), can mirror a folder
//! live, and show their items as icons or as a list with an icon-size setting. Sheets of items hide their names from
//! the open desktop (the listing asks `fenced_names`); a folder sheet only shows what the folder holds. Everything
//! lives here; the upstream files keep three hooks: the background menu's "New fence", the listing filter and the
//! startup call that shows the saved fences. State persists in %APPDATA%\WinRust\fences.txt.

use super::*;
use crate::ui::{sc, ui_face};
use std::sync::Mutex;
use winrust_common::{style, t};
use windows_sys::Win32::Graphics::Gdi::*;

/// The title bar height: the label font plus its padding, so the tab text never clips (a fixed 30 DIP cut taller UI fonts).
fn title_h() -> i32 { unsafe { label_px() }.round() as i32 + sc(16) }
const EDGE: i32 = 6; // the resize grip along each edge, DIP
const PAD: i32 = 8; // the gap around the items, DIP
const ROW: i32 = 22; // a list row, DIP
const TITLE_INSET: i32 = 6; // the gap before the first tab and after the last title control, DIP
const TAB_GAP: i32 = 2; // the gap between title controls and tabs, DIP
const RENAME_PAD: i32 = 10; // horizontal text inset in the inline sheet-name box, DIP
const RENAME_RADIUS: i32 = 8; // corner radius of the inline sheet-name box, DIP
const MAX_SHEETS: usize = 32; // a sane cap per fence, like the pins'
const MAX_ITEMS: usize = 512; // per sheet
const FILE: &str = "fences.txt";
const WM_RENAME_TAB: u32 = crate::wm::WM_FENCE_RENAME; // the menu's "Rename this sheet": open the inline name box
const WM_EDIT_KILL: u32 = crate::wm::WM_FENCE_EDIT_KILL; // the name box lost the focus: commit on the next message-loop turn
const PROP_OLD_PROC: &str = "WinRustFenceEditOldProc";
// the inline text box: the EDIT popup, the window procedure it replaced, fence index, and what it edits
static TAB_EDIT: Mutex<(isize, isize, isize, EditKind)> = Mutex::new((0, 0, 0, EditKind::SheetTitle)); // (edit hwnd, old wndproc, fence index, kind)
thread_local! { static EDIT_BRUSH: std::cell::Cell<HBRUSH> = const { std::cell::Cell::new(ptr::null_mut()) }; } // the name box's background, deleted with the box
thread_local! { static EDIT_FONT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) }; } // the name box's HFONT, deleted with the box

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum View { Icons, List }

/// Where the sheet tabs sit: below the fence title row, at the bottom, or a vertical column on either side.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum TabPos { #[default] Top, Bottom, Left, Right }

impl TabPos {
    pub(crate) fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bottom" | "down" => TabPos::Bottom,
            "left" => TabPos::Left,
            "right" => TabPos::Right,
            _ => TabPos::Top,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self { TabPos::Top => "top", TabPos::Bottom => "bottom", TabPos::Left => "left", TabPos::Right => "right" }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            TabPos::Top => t!("Сверху", "Top", ja: "上", pt: "Acima", zh: "顶部", es: "Arriba", de: "Oben", fr: "Haut", tr: "Üst", tw: "上方", ko: "위", uk: "Зверху", pl: "Góra"),
            TabPos::Bottom => t!("Снизу", "Bottom", ja: "下", pt: "Abaixo", zh: "底部", es: "Abajo", de: "Unten", fr: "Bas", tr: "Alt", tw: "下方", ko: "아래", uk: "Знизу", pl: "Dół"),
            TabPos::Left => t!("Слева", "Left", ja: "左", pt: "Esquerda", zh: "左侧", es: "Izquierda", de: "Links", fr: "Gauche", tr: "Sol", tw: "左側", ko: "왼쪽", uk: "Зліва", pl: "Lewa"),
            TabPos::Right => t!("Справа", "Right", ja: "右", pt: "Direita", zh: "右侧", es: "Derecha", de: "Rechts", fr: "Droite", tr: "Sağ", tw: "右側", ko: "오른쪽", uk: "Справа", pl: "Prawa"),
        }
    }
}

/// Whether the frosted-glass blur behind a fence follows the automatic opacity rule, is forced on, or is off.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum GlassMode { #[default] Auto, On, Off }

impl GlassMode {
    pub(crate) fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "on" | "true" => GlassMode::On,
            "2" | "off" | "false" => GlassMode::Off,
            _ => GlassMode::Auto,
        }
    }
    pub(crate) fn name(self) -> &'static str { match self { GlassMode::Auto => "auto", GlassMode::On => "on", GlassMode::Off => "off" } }
    pub(crate) fn label(self) -> &'static str {
        match self {
            GlassMode::Auto => t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动", es: "Auto", de: "Auto", fr: "Auto", tr: "Otomatik", tw: "自動", ko: "자동", uk: "Авто", pl: "Auto"),
            GlassMode::On => t!("Вкл", "On", ja: "オン", pt: "Ativado", zh: "开启", es: "Activado", de: "An", fr: "Activé", tr: "Açık", tw: "開啟", ko: "켜짐", uk: "Увімк.", pl: "Wł."),
            GlassMode::Off => t!("Выкл", "Off", ja: "オフ", pt: "Desativado", zh: "关闭", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉", ko: "꺼짐", uk: "Вимк.", pl: "Wył."),
        }
    }
}

/// An auto-sorting rule for a sheet: matching desktop files move into it when the user runs "Organize".
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Rule {
    /// Lower-case extensions without a leading dot.
    pub(crate) exts: Vec<String>,
    /// Catch-all: everything no earlier rule claimed.
    pub(crate) catch_all: bool,
    /// Folders are left alone unless this is explicitly switched on.
    pub(crate) include_dirs: bool,
}

pub(crate) fn default_fence_title() -> String {
    t!("Группа", "Fence", ja: "収納", pt: "Cerca", zh: "收纳格", es: "Valla", de: "Fence", fr: "Fence", tr: "Çit", tw: "收納格", ko: "펜스", uk: "Група", pl: "Zagroda").to_string()
}

pub(crate) struct Sheet {
    title: String,
    /// A sheet of items: the names of desktop files that the fence holds. A folder sheet lists what the folder holds.
    items: Vec<String>,
    folder: Option<PathBuf>,
    watch: Option<mirror::FolderWatch>,
    view: View,
    scale: u32, // the icon size as a desktop size preset in percent (75/85/100/125): the same steps as the desktop's
    /// Optional auto-organize rule (Dokumente/Medien/Andere or custom suffixes); mirrors ignore it.
    rule: Option<Rule>,
}

impl Sheet {
    fn new(title: &str) -> Sheet { Sheet { title: title.into(), items: vec![], folder: None, watch: None, view: View::Icons, scale: desktop::desktop_scale(), rule: None } }
    fn dir(&self) -> Option<&PathBuf> { self.folder.as_ref() }
    /// The icon size in DIP: the desktop's own icon size for the sheet's preset (a new fence starts at the desktop's).
    fn px(&self) -> i32 { crate::desk_metrics::desktop_metrics(self.scale).0 }
}

/// Multi-selection of the active sheet's items (runtime only). `items` is sorted and unique; `anchor` remembers the
/// item a Shift-click range extends from. Empty means no highlight at all.
#[derive(Default, Debug)]
pub(crate) struct Selection {
    items: Vec<usize>,
    anchor: Option<usize>,
}

impl Selection {
    fn clear(&mut self) { self.items.clear(); self.anchor = None; }
    fn contains(&self, k: usize) -> bool { self.items.contains(&k) }
    fn select_only(&mut self, k: usize) { self.items.clear(); self.items.push(k); self.anchor = Some(k); }
    fn toggle(&mut self, k: usize) {
        if let Some(p) = self.items.iter().position(|&v| v == k) { self.items.remove(p); } else { self.items.push(k); self.items.sort_unstable(); }
        self.anchor = Some(k);
    }
    fn extend_to(&mut self, k: usize) {
        let anchor = self.anchor.unwrap_or(k);
        self.items = (anchor.min(k)..=anchor.max(k)).collect();
        self.anchor = Some(anchor);
    }
    fn select_all(&mut self, n: usize) { self.items = (0..n).collect(); self.anchor = (n > 0).then_some(0); }
    fn retain(&mut self, n: usize) {
        self.items.retain(|&k| k < n);
        if self.anchor.is_some_and(|a| a >= n) { self.anchor = None; }
    }
}

pub(crate) struct Fence {
    sheets: Vec<Sheet>,
    active: usize,
    x: i32, y: i32, w: i32, h: i32, // the place in virtual-screen coordinates (always the expanded geometry)
    hwnd: std::cell::Cell<isize>,
    dpi: std::cell::Cell<u32>, // monitor DPI of the window, to rescale when a drag crosses monitors
    sel: std::cell::RefCell<Selection>, // selected items of the active sheet, runtime only
    opacity: Option<u8>, // this fence's background opacity; None = follow the default/bar
    locked: bool, // lock position and layout: no move/resize/drag/drop
    collapsed: bool, // folded to the title bar; hover expands temporarily
    scroll: std::cell::Cell<i32>, // vertical item scroll of the active sheet
    wheel_rest: std::cell::Cell<i32>, // accumulated partial wheel notches
    tab_scroll: std::cell::Cell<i32>, // scroll of the tab strip (horizontal or vertical according to tab_pos)
    title: String, // main title on the first row
    tab_pos: TabPos, // where the sheet tabs are placed
    border: bool, // draw the outer border
    glass: GlassMode, // frosted-glass blur override (Auto follows the opacity rule)
    hover_switch: bool, // switch sheets when the pointer hovers a sheet tab
    outline: bool, // draw the shadow/outline behind fence icons (and labels)
    anim: std::cell::RefCell<Anim>, // fold/slide/pulse animation state, runtime only
}

impl Fence {
    pub(crate) fn new(sheets: Vec<Sheet>, active: usize, x: i32, y: i32, w: i32, h: i32) -> Fence {
        Fence {
            sheets, active, x, y, w, h,
            hwnd: std::cell::Cell::new(0), dpi: std::cell::Cell::new(0),
            sel: std::cell::RefCell::new(Selection::default()),
            opacity: None, locked: false, collapsed: false,
            scroll: std::cell::Cell::new(0), wheel_rest: std::cell::Cell::new(0),
            tab_scroll: std::cell::Cell::new(0), title: default_fence_title(), tab_pos: TabPos::Top, border: true, glass: GlassMode::Auto,
            hover_switch: true, outline: true,
            anim: std::cell::RefCell::new(Anim::default()),
        }
    }
}

static FENCES: Mutex<Vec<Fence>> = Mutex::new(Vec::new());
static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static IN_MOVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // a fence drag is applying SetWindowPos right now
static ICONS: Mutex<Vec<(String, i32)>> = Mutex::new(Vec::new()); // file path -> system image-list index, kept while the session runs
pub(crate) const WM_PROBE: u32 = crate::wm::WM_FENCE_PROBE; // watchdog -> chrome: "are you still pumping messages?"
pub(crate) static PROBE_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The UI-thread hang watchdog: posts a probe to the chrome every 500 ms; if the chrome does not answer within 1.5 s
/// the UI thread is stuck, and the stall is noted in the trace. The watchdog thread is independent of the UI thread.
pub(super) fn start_hang_watchdog(chrome: isize) {
    std::thread::spawn(move || unsafe {
        let chrome = chrome as *mut std::ffi::c_void;
        let mut noted = 0usize;
        loop {
            windows_sys::Win32::System::Threading::Sleep(500);
            PROBE_DONE.store(false, Relaxed);
            PostMessageW(chrome, WM_PROBE, 0, 0);
            let mut hung = true;
            for _ in 0..6 {
                windows_sys::Win32::System::Threading::Sleep(250);
                if PROBE_DONE.swap(false, Relaxed) { hung = false; break; }
            }
            if !hung { continue; }
            // Only note it. A minidump a process writes about itself suspends the UI thread wherever it is; when that is
            // inside LoadLibrary (icons load at startup) both threads wait on each other and the desktop stays frozen.
            if noted < 3 {
                noted += 1;
                trace(&format!("UI THREAD UNRESPONSIVE >1.5s (probe #{noted})"));
            }
        }
    });
}

/// Crash/diagnosis trace for the fence windows: one line per tracked event into %APPDATA%\WinRust\fence-trace.log.
pub(crate) fn trace(msg: &str) {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let line = format!("{ms} {msg}\n");
    if let Some(dir) = env::var_os("APPDATA") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(PathBuf::from(dir).join(r"WinRust\fence-trace.log")) {
            use std::io::Write as _;
            let _ = f.write_all(line.as_bytes());
        }
    }
}
// a title-bar move or an edge resize in progress: (fence window, mode, start point, start rect)
static TRACK: Mutex<Option<(isize, u8, i32, i32, i32, i32, i32)>> = Mutex::new(None); // mode 0 move, 1 size

/// Where a dragged sheet would land on release: another slot of a fence, or on the bare desktop as its own fence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SheetDrop { Fence { fence: usize, slot: usize }, Detach }

/// A sheet tab pressed on: a click only switches the sheet; once the pointer passes the drag threshold it becomes
/// a drag, with `target` updated on every move for the insertion marker. `grab_x` / `grab_y` are the pointer's
/// offset inside the dragged tab, so a detached fence can be placed with that tab still under the pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetDrag {
    fence: usize,
    from: usize,
    start_x: i32,
    start_y: i32,
    grab_x: i32,
    grab_y: i32,
    dragging: bool,
    target: Option<SheetDrop>,
}
static SHEET_DRAG: Mutex<Option<SheetDrag>> = Mutex::new(None);

/// A left press on a selected item of an items sheet. It stays a click until the pointer passes the drag threshold;
/// then the whole selection can be dragged to another fence or tab, or to the bare desktop to release its membership.
#[derive(Clone, Copy)]
pub(crate) struct ItemDrag {
    fence: usize,
    item: usize,
    start_x: i32,
    start_y: i32,
    dragging: bool,
    collapse_on_up: bool, // plain click on one item of a multi-selection collapses to that item if no drag starts
    target: Option<usize>, // destination cell within the same sheet while dragging; None outside or over the selection
    /// Pointer offset from the anchor item's cell top-left when the drag began, so dragged icons stay under the pointer.
    grab_offset: (i32, i32),
    /// Latest client pointer position, used to draw the dragged selection following the pointer.
    last_pt: POINT,
}
static ITEM_DRAG: Mutex<Option<ItemDrag>> = Mutex::new(None);

/// Rubber-band selection started on a fence's blank client area. `start`/`current` are fence-client pixels; the live
/// selection is recomputed as item cells intersect the rectangle.
#[derive(Clone, Copy)]
pub(crate) struct Marquee { fence: usize, start: POINT, current: POINT }
static MARQUEE: Mutex<Option<Marquee>> = Mutex::new(None);

/// What `move_sheet` changed: the destination's final index, the moved sheet's new active slot there, and the window
/// handle of a source fence that became empty and must be destroyed outside the state lock.
#[derive(Debug, PartialEq)]
pub(crate) struct SheetMove { target: usize, at: usize, removed_hwnd: isize }

mod persist;
mod import;
mod import_cli;
mod deskgo;
mod selection;
mod lifecycle;
mod fence_opacity;
mod layout;
mod tabs;
mod scroll;
mod anim;
mod decor;
mod placement;
mod snap;
mod mirror;
mod surface;
mod painting;
mod text;
mod sheet_menu;
mod merging;
mod rename;
mod commands;
mod drag;
mod item_drag;
mod item_move;
mod window;
mod drop_choice;
mod ole_drop;
mod rules;
#[cfg(test)]
mod tests;
pub(crate) use persist::*;
pub(crate) use import::*;
pub(crate) use import_cli::*;
pub(crate) use deskgo::*;
pub(crate) use selection::*;
pub(crate) use lifecycle::*;
pub(crate) use fence_opacity::*;
pub(crate) use layout::*;
pub(crate) use tabs::*;
pub(crate) use scroll::*;
pub(crate) use anim::*;
pub(crate) use decor::*;
pub(crate) use placement::*;
pub(crate) use snap::*;
pub(crate) use mirror::*;
pub(crate) use surface::*;
pub(crate) use painting::*;
pub(crate) use text::*;
pub(crate) use merging::*;
pub(crate) use rename::*;
pub(crate) use commands::*;
pub(crate) use drag::*;
pub(crate) use item_drag::*;
pub(crate) use item_move::*;
pub(crate) use window::*;
pub(crate) use drop_choice::*;
pub(crate) use ole_drop::*;
pub(crate) use rules::*;
